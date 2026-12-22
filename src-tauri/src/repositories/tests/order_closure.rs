use super::{
    common::{migrate_to, test_pool},
    invariants::assert_all_invariants,
};
use crate::{
    error::AppError,
    models::{
        dining_table::NewDiningTable,
        order::{NewOrder, OrderStatus, OrderType},
        payment::PayOrderInput,
        product::NewProduct,
        store_settings::UpdateStoreSettings,
    },
    services::{dining_table, order, payment, product, settings},
};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use std::{path::PathBuf, time::Duration};

const DATE: &str = "2026-12-22";
const DAY_COMPACT: &str = "20261222";
const T0: &str = "2026-12-22T10:00:00.000Z";
const T1: &str = "2026-12-22T10:01:00.000Z";
const T2: &str = "2026-12-22T10:05:00.000Z";

type MovementRow = (String, String, i64, String, i64, i64, Option<String>);

async fn pool_v11() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 11).await;
    pool
}

async fn concurrent_pool() -> (SqlitePool, PathBuf) {
    let path =
        std::env::temp_dir().join(format!("pos-order-closure-{}.sqlite", uuid::Uuid::new_v4()));
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(10));
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await
        .unwrap();
    migrate_to(&pool, 11).await;
    (pool, path)
}

async fn configure_store(pool: &SqlitePool) {
    settings::update_store_settings(
        pool,
        UpdateStoreSettings {
            store_name: "Warung Uji".into(),
            address: None,
            phone: None,
            tax_rate_bps: 0,
            service_rate_bps: 0,
            paper_width_mm: Some(58),
            characters_per_line: Some(32),
            receipt_footer: None,
        },
    )
    .await
    .unwrap();
}

async fn make_product(pool: &SqlitePool, name: &str, price: i64, stock: i64) -> String {
    product::create(
        pool,
        NewProduct {
            name: name.into(),
            sku: None,
            barcode: None,
            price,
            cost: Some(0),
            stock: Some(stock),
            low_stock_threshold: Some(0),
            category_id: None,
        },
    )
    .await
    .unwrap()
    .id
}

async fn make_served_dine_in(
    pool: &SqlitePool,
    table_label: &str,
    product_id: &str,
    qty: i64,
) -> (String, String) {
    let table = dining_table::create(
        pool,
        NewDiningTable {
            label: table_label.into(),
        },
    )
    .await
    .unwrap();
    let created = order::create(
        pool,
        NewOrder {
            order_type: OrderType::DineIn,
            dining_table_id: Some(table.id.clone()),
            customer_name: None,
        },
        DAY_COMPACT,
        T0,
    )
    .await
    .unwrap();
    let order_id = created.order.id;
    order::add_item(pool, &order_id, product_id, qty, None, T1)
        .await
        .unwrap();
    order::transition_status(pool, &order_id, "preparing", T1)
        .await
        .unwrap();
    order::transition_status(pool, &order_id, "ready", T1)
        .await
        .unwrap();
    order::transition_status(pool, &order_id, "served", T1)
        .await
        .unwrap();
    (order_id, table.id)
}

async fn snapshot_ledger(pool: &SqlitePool) -> (Vec<(String, i64)>, Vec<MovementRow>, i64) {
    let stocks = sqlx::query_as("SELECT id, stock FROM products ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap();
    let movements = sqlx::query_as(
        "SELECT id, product_id, quantity_delta, movement_type, stock_before, stock_after, transaction_id \
         FROM inventory_movements ORDER BY rowid",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let tx_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
        .fetch_one(pool)
        .await
        .unwrap();
    (stocks, movements, tx_count)
}

#[sqlx::test]
async fn close_order_unpaid_succeeds_keeps_served_frees_table_and_preserves_ledger() {
    let pool = pool_v11().await;
    configure_store(&pool).await;
    let prod = make_product(&pool, "Sate", 25_000, 10).await;
    let (ord, table_id) = make_served_dine_in(&pool, "M1", &prod, 2).await;

    let before = snapshot_ledger(&pool).await;
    let closure = payment::close_order_unpaid(
        &pool,
        &ord,
        "  Pelanggan pergi tanpa bayar  ",
        Some("  Manajer  ".into()),
        T2,
    )
    .await
    .unwrap();
    let after = snapshot_ledger(&pool).await;

    assert_eq!(closure.order_id, ord);
    assert_eq!(closure.closure_type, "unpaid_void");
    assert_eq!(closure.reason, "Pelanggan pergi tanpa bayar");
    assert_eq!(closure.actor_label.as_deref(), Some("Manajer"));
    assert_eq!(closure.closed_at, T2);
    // Stok, seluruh inventory_movements, dan jumlah transaksi IDENTIK sebelum-sesudah
    assert_eq!(before, after);

    let ord_row: (String, Option<String>, Option<String>) =
        sqlx::query_as("SELECT status, closed_at, close_reason FROM orders WHERE id = ?")
            .bind(&ord)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ord_row.0, "served");
    assert_eq!(ord_row.1.as_deref(), Some(T2));
    assert_eq!(ord_row.2.as_deref(), Some("Pelanggan pergi tanpa bayar"));

    // Subsequent close, pay, and cancel are all rejected
    assert!(payment::close_order_unpaid(&pool, &ord, "ulang", None, T2)
        .await
        .is_err());
    assert!(payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord.clone(),
            discount_id: None,
            payment_method: "cash".into(),
            paid: 50_000,
            actor_label: None,
        },
        DATE,
        T2,
    )
    .await
    .is_err());
    assert!(order::cancel(&pool, &ord, Some("batal".into()), T2)
        .await
        .is_err());

    // Table is freed: new dine-in order on the same table succeeds
    let new_ord = order::create(
        &pool,
        NewOrder {
            order_type: OrderType::DineIn,
            dining_table_id: Some(table_id),
            customer_name: None,
        },
        DAY_COMPACT,
        T2,
    )
    .await
    .unwrap();
    assert_eq!(new_ord.order.status, OrderStatus::Pending);
    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn close_order_unpaid_validates_reason_length_and_actor_label() {
    let pool = pool_v11().await;
    let prod = make_product(&pool, "Soto", 15_000, 10).await;
    let (ord, _) = make_served_dine_in(&pool, "R1", &prod, 1).await;

    for bad_reason in ["", "   ", &"x".repeat(201)] {
        assert!(matches!(
            payment::close_order_unpaid(&pool, &ord, bad_reason, None, T2).await,
            Err(AppError::Validation(_))
        ));
    }
    assert!(matches!(
        payment::close_order_unpaid(&pool, &ord, "alasan", Some("a".repeat(51)), T2).await,
        Err(AppError::Validation(_))
    ));

    // Exactly 200 chars succeeds; blank actor_label normalizes to None
    let exact_200 = "b".repeat(200);
    let closure = payment::close_order_unpaid(&pool, &ord, &exact_200, Some("   ".into()), T2)
        .await
        .unwrap();
    assert_eq!(closure.reason.chars().count(), 200);
    assert_eq!(closure.actor_label, None);
}

#[sqlx::test]
async fn close_order_unpaid_rejects_non_served_cancelled_closed_and_paid_orders() {
    let pool = pool_v11().await;
    configure_store(&pool).await;
    let prod = make_product(&pool, "Bakso", 15_000, 20).await;

    // Pending / preparing / ready rejected
    let ord_p = order::create(
        &pool,
        NewOrder {
            order_type: OrderType::Takeaway,
            dining_table_id: None,
            customer_name: None,
        },
        DAY_COMPACT,
        T0,
    )
    .await
    .unwrap()
    .order
    .id;
    order::add_item(&pool, &ord_p, &prod, 1, None, T1)
        .await
        .unwrap();
    for step in [None, Some("preparing"), Some("ready")] {
        if let Some(status) = step {
            order::transition_status(&pool, &ord_p, status, T1)
                .await
                .unwrap();
        }
        assert!(payment::close_order_unpaid(&pool, &ord_p, "belum served", None, T2)
            .await
            .is_err());
    }

    // Cancelled rejected
    let ord_c = order::create(
        &pool,
        NewOrder {
            order_type: OrderType::Takeaway,
            dining_table_id: None,
            customer_name: None,
        },
        DAY_COMPACT,
        T0,
    )
    .await
    .unwrap()
    .order
    .id;
    order::cancel(&pool, &ord_c, Some("batal".into()), T1)
        .await
        .unwrap();
    assert!(payment::close_order_unpaid(&pool, &ord_c, "batal", None, T2)
        .await
        .is_err());

    // Already closed rejected
    let (ord_closed, _) = make_served_dine_in(&pool, "C1", &prod, 1).await;
    sqlx::query("UPDATE orders SET closed_at = ? WHERE id = ?")
        .bind(T1)
        .bind(&ord_closed)
        .execute(&pool)
        .await
        .unwrap();
    assert!(payment::close_order_unpaid(&pool, &ord_closed, "sudah tutup", None, T2)
        .await
        .is_err());

    // Already paid rejected
    let (ord_paid, _) = make_served_dine_in(&pool, "P1", &prod, 1).await;
    payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord_paid.clone(),
            discount_id: None,
            payment_method: "cash".into(),
            paid: 15_000,
            actor_label: None,
        },
        DATE,
        T2,
    )
    .await
    .unwrap();
    assert!(payment::close_order_unpaid(&pool, &ord_paid, "sudah bayar", None, T2)
        .await
        .is_err());
}

#[sqlx::test]
async fn order_closure_history_is_append_only_and_upgrades_cleanly_from_v10() {
    let pool = test_pool().await;
    migrate_to(&pool, 10).await;
    configure_store(&pool).await;
    let prod = make_product(&pool, "Nasi Uduk", 12_000, 10).await;
    let (ord_paid, _) = make_served_dine_in(&pool, "U1", &prod, 1).await;
    payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord_paid,
            discount_id: None,
            payment_method: "cash".into(),
            paid: 12_000,
            actor_label: None,
        },
        DATE,
        T2,
    )
    .await
    .unwrap();

    // Upgrade v10 -> v11 preserving existing paid transaction data
    migrate_to(&pool, 11).await;
    let fk_violations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(fk_violations, 0);
    let tx_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tx_count, 1);

    let (ord_void, _) = make_served_dine_in(&pool, "U2", &prod, 1).await;
    let closure = payment::close_order_unpaid(&pool, &ord_void, "tidak bayar", None, T2)
        .await
        .unwrap();

    // Append-only triggers block UPDATE and DELETE
    assert!(
        sqlx::query("UPDATE order_closure_history SET reason = 'diubah' WHERE id = ?")
            .bind(&closure.id)
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(sqlx::query("DELETE FROM order_closure_history WHERE id = ?")
        .bind(&closure.id)
        .execute(&pool)
        .await
        .is_err());

    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn close_order_unpaid_rolls_back_atomically_on_forced_trigger_failure() {
    for trigger_sql in [
        "CREATE TRIGGER abort_closure_insert BEFORE INSERT ON order_closure_history BEGIN SELECT RAISE(ABORT,'fail_closure'); END;",
        "CREATE TRIGGER abort_order_update BEFORE UPDATE ON orders BEGIN SELECT RAISE(ABORT,'fail_order'); END;",
    ] {
        let pool = pool_v11().await;
        let prod = make_product(&pool, "Mie", 10_000, 10).await;
        let (ord, _) = make_served_dine_in(&pool, "RB1", &prod, 1).await;

        sqlx::query(trigger_sql).execute(&pool).await.unwrap();
        assert!(payment::close_order_unpaid(&pool, &ord, "rollback", None, T2)
            .await
            .is_err());

        let closure_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM order_closure_history")
                .fetch_one(&pool)
                .await
                .unwrap();
        let state: (Option<String>, Option<String>) =
            sqlx::query_as("SELECT closed_at, close_reason FROM orders WHERE id = ?")
                .bind(&ord)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((closure_count, state.0, state.1), (0, None, None));
    }
}

#[sqlx::test]
async fn close_order_unpaid_concurrency_races_for_twenty_rounds() {
    let (pool, path) = concurrent_pool().await;
    configure_store(&pool).await;
    let prod = make_product(&pool, "Race Menu", 10_000, 500).await;

    for round in 0..20 {
        // close vs close: exactly one wins
        let (ord_cc, _) = make_served_dine_in(&pool, &format!("CC{round}"), &prod, 1).await;
        let p1 = pool.clone();
        let p2 = pool.clone();
        let o1 = ord_cc.clone();
        let o2 = ord_cc.clone();
        let h1 = sqlx::__rt::spawn(async move {
            payment::close_order_unpaid(&p1, &o1, "close 1", None, T2).await
        });
        let h2 = sqlx::__rt::spawn(async move {
            payment::close_order_unpaid(&p2, &o2, "close 2", None, T2).await
        });
        assert_eq!(usize::from(h1.await.is_ok()) + usize::from(h2.await.is_ok()), 1);

        // close vs pay: exactly one wins
        let (ord_cp, _) = make_served_dine_in(&pool, &format!("CP{round}"), &prod, 1).await;
        let p1 = pool.clone();
        let p2 = pool.clone();
        let o1 = ord_cp.clone();
        let o2 = ord_cp.clone();
        let h_close = sqlx::__rt::spawn(async move {
            payment::close_order_unpaid(&p1, &o1, "void", None, T2).await
        });
        let h_pay = sqlx::__rt::spawn(async move {
            payment::pay_order(
                &p2,
                PayOrderInput {
                    order_id: o2,
                    discount_id: None,
                    payment_method: "cash".into(),
                    paid: 10_000,
                    actor_label: None,
                },
                DATE,
                T2,
            )
            .await
        });
        assert_eq!(
            usize::from(h_close.await.is_ok()) + usize::from(h_pay.await.is_ok()),
            1
        );

        // close vs cancel: cancel from served is always rejected; close wins
        let (ord_cx, _) = make_served_dine_in(&pool, &format!("CX{round}"), &prod, 1).await;
        let p1 = pool.clone();
        let p2 = pool.clone();
        let o1 = ord_cx.clone();
        let o2 = ord_cx.clone();
        let h_close_x = sqlx::__rt::spawn(async move {
            payment::close_order_unpaid(&p1, &o1, "void", None, T2).await
        });
        let h_cancel_x = sqlx::__rt::spawn(async move {
            order::cancel(&p2, &o2, Some("cancel".into()), T2).await
        });
        assert!(h_close_x.await.is_ok());
        assert!(h_cancel_x.await.is_err());

        // close vs add_item: exactly one wins
        let (ord_ca, _) = make_served_dine_in(&pool, &format!("CA{round}"), &prod, 1).await;
        let p1 = pool.clone();
        let p2 = pool.clone();
        let o1 = ord_ca.clone();
        let o2 = ord_ca.clone();
        let pr = prod.clone();
        let h_close_a = sqlx::__rt::spawn(async move {
            payment::close_order_unpaid(&p1, &o1, "void", None, T2).await
        });
        let h_add_a = sqlx::__rt::spawn(async move {
            order::add_item(&p2, &o2, &pr, 1, None, T2).await
        });
        let (close_ok, add_ok) = (h_close_a.await.is_ok(), h_add_a.await.is_ok());
        // add dulu -> item pending membuat close ditolak; close dulu -> closed_at membuat add ditolak
        assert_ne!(close_ok, add_ok, "round {round}: exactly one of close/add_item must succeed");
    }

    assert_all_invariants(&pool).await.unwrap();
    pool.close().await;
    let _ = std::fs::remove_file(path);
}

async fn add_extra_item(pool: &SqlitePool, order_id: &str, product_id: &str) -> String {
    let detail = order::add_item(pool, order_id, product_id, 1, Some("tambahan".into()), T1)
        .await
        .unwrap();
    detail
        .items
        .into_iter()
        .find(|i| i.status == crate::models::order::OrderItemStatus::Pending)
        .unwrap()
        .id
}

#[sqlx::test]
async fn close_order_unpaid_rejects_active_pending_item_then_succeeds_after_cancel_with_restore() {
    let pool = pool_v11().await;
    let prod = make_product(&pool, "Nasi Campur", 20_000, 10).await;
    let (ord, _) = make_served_dine_in(&pool, "IP1", &prod, 1).await;
    let extra_id = add_extra_item(&pool, &ord, &prod).await;
    let stock_with_extra: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id = ?")
        .bind(&prod)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stock_with_extra, 8);

    let err = payment::close_order_unpaid(&pool, &ord, "tutup", None, T2)
        .await
        .unwrap_err();
    assert!(matches!(err, AppError::Validation(_)));
    assert!(err.to_string().contains("belum disajikan"));

    order::cancel_item(&pool, &extra_id, Some("batal tambahan".into()), T2)
        .await
        .unwrap();
    let stock_after_cancel: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id = ?")
        .bind(&prod)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stock_after_cancel, 9);

    payment::close_order_unpaid(&pool, &ord, "tutup setelah batal", None, T2)
        .await
        .unwrap();
    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn close_order_unpaid_rejects_active_preparing_item_then_succeeds_after_cancel() {
    let pool = pool_v11().await;
    let prod = make_product(&pool, "Ayam Bakar", 25_000, 10).await;
    let (ord, _) = make_served_dine_in(&pool, "IP2", &prod, 1).await;
    let extra_id = add_extra_item(&pool, &ord, &prod).await;
    order::transition_item_status(&pool, &extra_id, "preparing", T1)
        .await
        .unwrap();

    let err = payment::close_order_unpaid(&pool, &ord, "tutup", None, T2)
        .await
        .unwrap_err();
    assert!(matches!(err, AppError::Validation(_)));
    assert!(err.to_string().contains("belum disajikan"));

    order::cancel_item(&pool, &extra_id, Some("batal preparing".into()), T2)
        .await
        .unwrap();
    payment::close_order_unpaid(&pool, &ord, "tutup setelah batal", None, T2)
        .await
        .unwrap();
    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn close_order_unpaid_rejects_active_ready_item_then_succeeds_after_cancel() {
    let pool = pool_v11().await;
    let prod = make_product(&pool, "Ikan Goreng", 30_000, 10).await;
    let (ord, _) = make_served_dine_in(&pool, "IP3", &prod, 1).await;
    let extra_id = add_extra_item(&pool, &ord, &prod).await;
    order::transition_item_status(&pool, &extra_id, "preparing", T1)
        .await
        .unwrap();
    order::transition_item_status(&pool, &extra_id, "ready", T1)
        .await
        .unwrap();

    let err = payment::close_order_unpaid(&pool, &ord, "tutup", None, T2)
        .await
        .unwrap_err();
    assert!(matches!(err, AppError::Validation(_)));
    assert!(err.to_string().contains("belum disajikan"));

    order::cancel_item(&pool, &extra_id, Some("batal ready".into()), T2)
        .await
        .unwrap();
    payment::close_order_unpaid(&pool, &ord, "tutup setelah batal", None, T2)
        .await
        .unwrap();
    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn list_kitchen_queue_excludes_orders_closed_without_payment() {
    let pool = pool_v11().await;
    let prod = make_product(&pool, "Rawon", 22_000, 10).await;
    let (ord, _) = make_served_dine_in(&pool, "KQ1", &prod, 1).await;

    let before = order::kitchen_queue(
        &pool,
        Some(vec![crate::models::order::OrderItemStatus::Served]),
        None,
        None,
        1,
        50,
        Some("created_at".into()),
        Some(true),
    )
    .await
    .unwrap();
    assert!(before.items.iter().any(|i| i.order_id == ord));

    payment::close_order_unpaid(&pool, &ord, "tutup tanpa bayar", None, T2)
        .await
        .unwrap();

    let after = order::kitchen_queue(
        &pool,
        Some(vec![crate::models::order::OrderItemStatus::Served]),
        None,
        None,
        1,
        50,
        Some("created_at".into()),
        Some(true),
    )
    .await
    .unwrap();
    assert!(after.items.iter().all(|i| i.order_id != ord));
}
