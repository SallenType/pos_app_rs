use super::{
    common::{migrate_to, test_pool},
    invariants::assert_all_invariants,
};
use crate::{
    error::AppError,
    models::{
        dining_table::NewDiningTable,
        discount::{DiscountType, NewDiscount, UpdateDiscount},
        order::{NewOrder, OrderItemStatus, OrderStatus, OrderType},
        payment::{PayOrderInput, ReceiptSnapshot},
        product::NewProduct,
        store_settings::UpdateStoreSettings,
        transaction::TransactionSource,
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

async fn pool_v10() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 10).await;
    pool
}

async fn concurrent_pool() -> (SqlitePool, PathBuf) {
    let path =
        std::env::temp_dir().join(format!("pos-pay-order-{}.sqlite", uuid::Uuid::new_v4()));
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
    migrate_to(&pool, 10).await;
    (pool, path)
}

async fn configure_store(pool: &SqlitePool, service_bps: i64, tax_bps: i64) {
    settings::update_store_settings(
        pool,
        UpdateStoreSettings {
            store_name: "Warung Rasa".into(),
            address: Some("Jl. Asia Afrika 10".into()),
            phone: Some("0811223344".into()),
            tax_rate_bps: tax_bps,
            service_rate_bps: service_bps,
            paper_width_mm: Some(58),
            characters_per_line: Some(32),
            receipt_footer: Some("Selamat menikmati!".into()),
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
    order::add_item(pool, &order_id, product_id, qty, Some("Pedas".into()), T1)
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

async fn make_served_takeaway(pool: &SqlitePool, product_id: &str, qty: i64) -> String {
    let created = order::create(
        pool,
        NewOrder {
            order_type: OrderType::Takeaway,
            dining_table_id: None,
            customer_name: Some("Budi".into()),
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
    order_id
}

async fn snapshot_ledger(pool: &SqlitePool) -> (Vec<(String, i64)>, Vec<MovementRow>) {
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
    (stocks, movements)
}

fn pay_input(order_id: &str, method: &str, paid: i64) -> PayOrderInput {
    PayOrderInput {
        order_id: order_id.into(),
        discount_id: None,
        payment_method: method.into(),
        paid,
        actor_label: Some("  Kasir 1  ".into()),
    }
}

#[sqlx::test]
async fn pay_order_cash_exact_and_overpaid_succeed_underpaid_rejected() {
    let pool = pool_v10().await;
    configure_store(&pool, 0, 0).await;
    let prod = make_product(&pool, "Nasi Goreng", 25_000, 10).await;
    let (ord1, _t1) = make_served_dine_in(&pool, "A1", &prod, 2).await;

    // Underpaid rejected
    assert!(matches!(
        payment::pay_order(&pool, pay_input(&ord1, "cash", 49_999), DATE, T2).await,
        Err(AppError::Validation(_))
    ));

    let before = snapshot_ledger(&pool).await;
    let tx1 = payment::pay_order(&pool, pay_input(&ord1, "cash", 60_000), DATE, T2)
        .await
        .unwrap();
    let after = snapshot_ledger(&pool).await;

    assert_eq!(tx1.source, TransactionSource::Order);
    assert_eq!(tx1.order_id.as_deref(), Some(ord1.as_str()));
    assert_eq!(tx1.total, 50_000);
    assert_eq!(tx1.paid, 60_000);
    assert_eq!(tx1.change_amount, 10_000);
    assert_eq!(tx1.actor_label.as_deref(), Some("Kasir 1"));
    assert_eq!(tx1.receipt_text, None);
    assert!(tx1.receipt_snapshot_json.is_some());
    assert_eq!(tx1.items.len(), 1);
    assert!(tx1.items[0].order_item_id.is_some());
    assert_eq!(before, after);
    assert_all_invariants(&pool).await.unwrap();

    // Cash exact
    let (ord2, _t2) = make_served_dine_in(&pool, "A2", &prod, 1).await;
    let tx2 = payment::pay_order(&pool, pay_input(&ord2, "cash", 25_000), DATE, T2)
        .await
        .unwrap();
    assert_eq!(tx2.change_amount, 0);
}

#[sqlx::test]
async fn pay_order_non_cash_requires_exact_amount_and_supports_takeaway() {
    let pool = pool_v10().await;
    configure_store(&pool, 0, 0).await;
    let prod = make_product(&pool, "Mie Ayam", 15_000, 10).await;

    for (idx, method) in ["qris", "transfer", "card"].into_iter().enumerate() {
        let ord = make_served_takeaway(&pool, &prod, 1).await;
        assert!(matches!(
            payment::pay_order(&pool, pay_input(&ord, method, 16_000), DATE, T2).await,
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            payment::pay_order(&pool, pay_input(&ord, method, 14_999), DATE, T2).await,
            Err(AppError::Validation(_))
        ));
        let tx = payment::pay_order(&pool, pay_input(&ord, method, 15_000), DATE, T2)
            .await
            .unwrap();
        assert_eq!(tx.payment_method, method);
        assert_eq!(tx.change_amount, 0);
        let snap: ReceiptSnapshot =
            serde_json::from_str(tx.receipt_snapshot_json.as_deref().unwrap()).unwrap();
        assert_eq!(snap.table_label, None);
        assert_eq!(snap.customer_name.as_deref(), Some("Budi"));
        assert_eq!(snap.invoice_no, format!("INV-{DAY_COMPACT}-{:04}", idx + 1));
    }
    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn pay_order_rejects_unconfigured_wrong_state_empty_closed_and_duplicate() {
    let pool = pool_v10().await;
    let prod = make_product(&pool, "Soto", 20_000, 20).await;
    let (ord_served, _t) = make_served_dine_in(&pool, "B1", &prod, 1).await;

    // Unconfigured store rejected
    assert!(matches!(
        payment::pay_order(&pool, pay_input(&ord_served, "cash", 20_000), DATE, T2).await,
        Err(AppError::Validation(_))
    ));
    configure_store(&pool, 0, 0).await;

    // Pending / preparing / ready rejected
    let ord_pend = order::create(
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
    order::add_item(&pool, &ord_pend, &prod, 1, None, T1)
        .await
        .unwrap();
    assert!(payment::pay_order(&pool, pay_input(&ord_pend, "cash", 20_000), DATE, T2)
        .await
        .is_err());
    order::transition_status(&pool, &ord_pend, "preparing", T1)
        .await
        .unwrap();
    assert!(payment::pay_order(&pool, pay_input(&ord_pend, "cash", 20_000), DATE, T2)
        .await
        .is_err());
    order::transition_status(&pool, &ord_pend, "ready", T1)
        .await
        .unwrap();
    assert!(payment::pay_order(&pool, pay_input(&ord_pend, "cash", 20_000), DATE, T2)
        .await
        .is_err());

    // Served order with newly added pending item rejected
    let ord_mixed = make_served_takeaway(&pool, &prod, 1).await;
    order::add_item(&pool, &ord_mixed, &prod, 1, None, T1)
        .await
        .unwrap();
    assert!(payment::pay_order(&pool, pay_input(&ord_mixed, "cash", 40_000), DATE, T2)
        .await
        .is_err());

    // Cancelled order rejected
    let ord_cancel = order::create(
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
    order::cancel(&pool, &ord_cancel, Some("batal".into()), T1)
        .await
        .unwrap();
    assert!(payment::pay_order(&pool, pay_input(&ord_cancel, "cash", 0), DATE, T2)
        .await
        .is_err());

    // Closed without payment rejected
    let ord_closed = make_served_takeaway(&pool, &prod, 1).await;
    sqlx::query("UPDATE orders SET closed_at = ? WHERE id = ?")
        .bind(T1)
        .bind(&ord_closed)
        .execute(&pool)
        .await
        .unwrap();
    assert!(payment::pay_order(&pool, pay_input(&ord_closed, "cash", 20_000), DATE, T2)
        .await
        .is_err());

    // Served order with all items cancelled rejected
    let ord_empty = make_served_takeaway(&pool, &prod, 1).await;
    sqlx::query("UPDATE order_items SET status = 'cancelled' WHERE order_id = ?")
        .bind(&ord_empty)
        .execute(&pool)
        .await
        .unwrap();
    assert!(payment::pay_order(&pool, pay_input(&ord_empty, "cash", 0), DATE, T2)
        .await
        .is_err());

    // First payment succeeds; duplicate rejected with no second invoice
    let first = payment::pay_order(&pool, pay_input(&ord_served, "cash", 20_000), DATE, T2)
        .await
        .unwrap();
    assert!(payment::pay_order(&pool, pay_input(&ord_served, "cash", 20_000), DATE, T2)
        .await
        .is_err());
    let tx_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(tx_count, 1);
    assert!(first.invoice_no.ends_with("-0001"));
}

#[sqlx::test]
async fn pay_order_applies_discounts_example_five_and_zero_total() {
    let pool = pool_v10().await;
    configure_store(&pool, 500, 1_100).await;
    let prod = make_product(&pool, "Menu 10001", 10_001, 20).await;
    let ord = make_served_takeaway(&pool, &prod, 1).await;

    let d_pct = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Diskon 2.5%".into(),
            discount_type: DiscountType::Percent,
            value: 250,
            is_active: Some(true),
            valid_from: Some(DATE.into()),
            valid_until: Some(DATE.into()),
        },
    )
    .await
    .unwrap();
    let d_inactive = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Off".into(),
            discount_type: DiscountType::Fixed,
            value: 100,
            is_active: Some(false),
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();
    let d_expired = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Old".into(),
            discount_type: DiscountType::Fixed,
            value: 100,
            is_active: Some(true),
            valid_from: None,
            valid_until: Some("2026-12-21".into()),
        },
    )
    .await
    .unwrap();
    let d_future = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Later".into(),
            discount_type: DiscountType::Fixed,
            value: 100,
            is_active: Some(true),
            valid_from: Some("2026-12-23".into()),
            valid_until: None,
        },
    )
    .await
    .unwrap();
    let d_too_big = settings::create_discount(
        &pool,
        NewDiscount {
            name: "TooBig".into(),
            discount_type: DiscountType::Fixed,
            value: 50_000,
            is_active: Some(true),
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();
    let d_full = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Gratis 100%".into(),
            discount_type: DiscountType::Percent,
            value: 10_000,
            is_active: Some(true),
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();

    for bad in [&d_inactive.id, &d_expired.id, &d_future.id, &d_too_big.id] {
        assert!(payment::pay_order(
            &pool,
            PayOrderInput {
                order_id: ord.clone(),
                discount_id: Some(bad.clone()),
                payment_method: "cash".into(),
                paid: 20_000,
                actor_label: None,
            },
            DATE,
            T2,
        )
        .await
        .is_err());
    }

    // Example 5: 10.001 -> discount 250, service 488, tax 1.126, total 11.365
    let tx = payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord,
            discount_id: Some(d_pct.id),
            payment_method: "qris".into(),
            paid: 11_365,
            actor_label: None,
        },
        DATE,
        T2,
    )
    .await
    .unwrap();
    assert_eq!(
        (tx.subtotal, tx.discount, tx.service_charge, tx.tax_amount, tx.total),
        (10_001, 250, 488, 1_126, 11_365)
    );
    assert_eq!(tx.discount_name_snapshot.as_deref(), Some("Diskon 2.5%"));

    // Total 0 with 100% discount is valid
    let ord_zero = make_served_takeaway(&pool, &prod, 1).await;
    let tx_zero = payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord_zero,
            discount_id: Some(d_full.id),
            payment_method: "cash".into(),
            paid: 0,
            actor_label: None,
        },
        DATE,
        T2,
    )
    .await
    .unwrap();
    assert_eq!(tx_zero.total, 0);
    assert_eq!(tx_zero.change_amount, 0);
}

#[sqlx::test]
async fn pay_order_preserves_snapshots_and_works_for_inactive_product() {
    let pool = pool_v10().await;
    configure_store(&pool, 500, 1_100).await;
    let prod = make_product(&pool, "Bakso Asli", 20_000, 10).await;
    let (ord, _table) = make_served_dine_in(&pool, "C1", &prod, 1).await;
    let disc = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Promo Lama".into(),
            discount_type: DiscountType::Fixed,
            value: 2_000,
            is_active: Some(true),
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();

    // Deactivate product BEFORE paying -> must still succeed!
    sqlx::query("UPDATE products SET is_active = 0 WHERE id = ?")
        .bind(&prod)
        .execute(&pool)
        .await
        .unwrap();

    let tx = payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord,
            discount_id: Some(disc.id.clone()),
            payment_method: "cash".into(),
            paid: 25_000,
            actor_label: Some("Kasir A".into()),
        },
        DATE,
        T2,
    )
    .await
    .unwrap();

    // Mutate store_settings and discount master AFTER payment
    settings::update_store_settings(
        &pool,
        UpdateStoreSettings {
            store_name: "Toko Baru".into(),
            address: None,
            phone: None,
            tax_rate_bps: 0,
            service_rate_bps: 0,
            paper_width_mm: Some(80),
            characters_per_line: Some(48),
            receipt_footer: Some("Footer Baru".into()),
        },
    )
    .await
    .unwrap();
    settings::update_discount(
        &pool,
        &disc.id,
        UpdateDiscount {
            name: "Promo Baru".into(),
            discount_type: DiscountType::Percent,
            value: 5_000,
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();

    let persisted: (String, i64, i64, String) = sqlx::query_as(
        "SELECT discount_name_snapshot, service_rate_bps, tax_rate_bps, receipt_snapshot_json \
         FROM transactions WHERE id = ?",
    )
    .bind(&tx.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(persisted.0, "Promo Lama");
    assert_eq!(persisted.1, 500);
    assert_eq!(persisted.2, 1_100);
    let snap: ReceiptSnapshot = serde_json::from_str(&persisted.3).unwrap();
    assert_eq!(snap.store_name, "Warung Rasa");
    assert_eq!(snap.discount_name.as_deref(), Some("Promo Lama"));
    assert_eq!(snap.receipt_footer.as_deref(), Some("Selamat menikmati!"));
}

#[sqlx::test]
async fn pay_order_frees_table_keeps_served_status_and_uses_local_business_date() {
    let pool = pool_v10().await;
    configure_store(&pool, 0, 0).await;
    let prod = make_product(&pool, "Teh Tarik", 10_000, 10).await;
    let (ord, table_id) = make_served_dine_in(&pool, "M1", &prod, 1).await;

    // Midnight boundary date test: business_date is next local day while UTC timestamp is still prev day
    let tx = payment::pay_order(
        &pool,
        pay_input(&ord, "cash", 10_000),
        "2026-12-23",
        "2026-12-22T23:59:59.000Z",
    )
    .await
    .unwrap();
    assert_eq!(tx.invoice_no, "INV-20261223-0001");

    let ord_state: (String, Option<String>) =
        sqlx::query_as("SELECT status, closed_at FROM orders WHERE id = ?")
            .bind(&ord)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ord_state.0, "served");
    assert_eq!(ord_state.1.as_deref(), Some("2026-12-22T23:59:59.000Z"));

    // Table is now free: a new dine-in order on the same table must succeed
    let new_ord = order::create(
        &pool,
        NewOrder {
            order_type: OrderType::DineIn,
            dining_table_id: Some(table_id),
            customer_name: None,
        },
        "20261223",
        "2026-12-22T23:59:59.500Z",
    )
    .await
    .unwrap();
    assert_eq!(new_ord.order.status, OrderStatus::Pending);
    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn pay_order_rolls_back_atomically_on_forced_trigger_failures() {
    for (trigger_name, trigger_sql) in [
        (
            "abort_tx_insert",
            "CREATE TRIGGER abort_tx_insert BEFORE INSERT ON transactions BEGIN SELECT RAISE(ABORT,'fail_tx'); END;",
        ),
        (
            "abort_ti_insert",
            "CREATE TRIGGER abort_ti_insert BEFORE INSERT ON transaction_items BEGIN SELECT RAISE(ABORT,'fail_ti'); END;",
        ),
        (
            "abort_order_close",
            "CREATE TRIGGER abort_order_close BEFORE UPDATE ON orders BEGIN SELECT RAISE(ABORT,'fail_close'); END;",
        ),
    ] {
        let pool = pool_v10().await;
        configure_store(&pool, 0, 0).await;
        let prod = make_product(&pool, "Kopi", 12_000, 10).await;
        let ord = make_served_takeaway(&pool, &prod, 1).await;

        sqlx::query(trigger_sql).execute(&pool).await.unwrap();
        let res = payment::pay_order(&pool, pay_input(&ord, "cash", 12_000), DATE, T2).await;
        assert!(res.is_err(), "{trigger_name} must fail");

        let tx_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
            .fetch_one(&pool)
            .await
            .unwrap();
        let ti_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transaction_items")
            .fetch_one(&pool)
            .await
            .unwrap();
        let seq_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM invoice_sequences")
            .fetch_one(&pool)
            .await
            .unwrap();
        let closed_at: Option<String> =
            sqlx::query_scalar("SELECT closed_at FROM orders WHERE id = ?")
                .bind(&ord)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((tx_count, ti_count, seq_count, closed_at), (0, 0, 0, None));
    }
}

#[sqlx::test]
async fn pay_order_concurrent_pay_vs_pay_has_one_winner_for_twenty_rounds() {
    let (pool, path) = concurrent_pool().await;
    configure_store(&pool, 0, 0).await;
    let prod = make_product(&pool, "Race Menu", 10_000, 100).await;

    for round in 0..20 {
        let (ord, _t) = make_served_dine_in(&pool, &format!("R{round}"), &prod, 1).await;
        let p1 = pool.clone();
        let p2 = pool.clone();
        let o1 = ord.clone();
        let o2 = ord.clone();
        let h1 = sqlx::__rt::spawn(async move {
            payment::pay_order(&p1, pay_input(&o1, "cash", 10_000), DATE, T2).await
        });
        let h2 = sqlx::__rt::spawn(async move {
            payment::pay_order(&p2, pay_input(&o2, "cash", 10_000), DATE, T2).await
        });
        let r1 = h1.await;
        let r2 = h2.await;
        assert_eq!(usize::from(r1.is_ok()) + usize::from(r2.is_ok()), 1);

        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE order_id = ?")
                .bind(&ord)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(count, 1);
    }
    assert_all_invariants(&pool).await.unwrap();
    pool.close().await;
    let _ = std::fs::remove_file(path);
}

#[sqlx::test]
async fn pay_order_concurrent_vs_cancel_add_item_transition_settings_and_discount() {
    let (pool, path) = concurrent_pool().await;
    configure_store(&pool, 500, 1_100).await;
    let prod = make_product(&pool, "Race Mix", 10_000, 500).await;
    let disc = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Race Disc".into(),
            discount_type: DiscountType::Percent,
            value: 1_000,
            is_active: Some(true),
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();

    for round in 0..20 {
        // pay vs cancel (cancel from served is always rejected; pay wins cleanly)
        let (ord_c, _) = make_served_dine_in(&pool, &format!("RC{round}"), &prod, 1).await;
        let pc1 = pool.clone();
        let pc2 = pool.clone();
        let oc1 = ord_c.clone();
        let oc2 = ord_c.clone();
        let h_pay = sqlx::__rt::spawn(async move {
            payment::pay_order(&pc1, pay_input(&oc1, "cash", 20_000), DATE, T2).await
        });
        let h_cancel = sqlx::__rt::spawn(async move {
            order::cancel(&pc2, &oc2, Some("race".into()), T2).await
        });
        assert!(h_pay.await.is_ok());
        assert!(h_cancel.await.is_err());

        // pay vs add_item
        let (ord_a, _) = make_served_dine_in(&pool, &format!("RA{round}"), &prod, 1).await;
        let pa1 = pool.clone();
        let pa2 = pool.clone();
        let oa1 = ord_a.clone();
        let oa2 = ord_a.clone();
        let pr_a = prod.clone();
        let h_pay_a = sqlx::__rt::spawn(async move {
            payment::pay_order(&pa1, pay_input(&oa1, "cash", 50_000), DATE, T2).await
        });
        let h_add = sqlx::__rt::spawn(async move {
            order::add_item(&pa2, &oa2, &pr_a, 1, None, T2).await
        });
        let (pay_res, add_res) = (h_pay_a.await, h_add.await);
        assert_ne!(pay_res.is_ok(), add_res.is_ok());

        // pay vs transition_item_status (on a ready item of served order)
        let (ord_t, _) = make_served_dine_in(&pool, &format!("RT{round}"), &prod, 1).await;
        let added = order::add_item(&pool, &ord_t, &prod, 1, None, T1)
            .await
            .unwrap();
        let item_id = added
            .items
            .iter()
            .find(|i| i.status == OrderItemStatus::Pending)
            .unwrap()
            .id
            .clone();
        order::transition_item_status(&pool, &item_id, "preparing", T1)
            .await
            .unwrap();
        order::transition_item_status(&pool, &item_id, "ready", T1)
            .await
            .unwrap();
        let pt1 = pool.clone();
        let pt2 = pool.clone();
        let ot1 = ord_t.clone();
        let h_pay_t = sqlx::__rt::spawn(async move {
            payment::pay_order(&pt1, pay_input(&ot1, "cash", 50_000), DATE, T2).await
        });
        let h_trans = sqlx::__rt::spawn(async move {
            order::transition_item_status(&pt2, &item_id, "served", T2).await
        });
        let _ = h_pay_t.await;
        let _ = h_trans.await;

        // pay vs update_store_settings (snapshot rates must be coherent, never torn)
        let (ord_s, _) = make_served_dine_in(&pool, &format!("RS{round}"), &prod, 1).await;
        let ps1 = pool.clone();
        let ps2 = pool.clone();
        let os1 = ord_s.clone();
        let target_tax = if round % 2 == 0 { 0 } else { 1_100 };
        let target_svc = if round % 2 == 0 { 0 } else { 500 };
        let h_pay_s = sqlx::__rt::spawn(async move {
            payment::pay_order(&ps1, pay_input(&os1, "cash", 50_000), DATE, T2).await
        });
        let h_set = sqlx::__rt::spawn(async move {
            settings::update_store_settings(
                &ps2,
                UpdateStoreSettings {
                    store_name: "Toko Race".into(),
                    address: None,
                    phone: None,
                    tax_rate_bps: target_tax,
                    service_rate_bps: target_svc,
                    paper_width_mm: Some(58),
                    characters_per_line: Some(32),
                    receipt_footer: None,
                },
            )
            .await
        });
        let tx_s = h_pay_s.await.unwrap();
        h_set.await.unwrap();
        assert!(
            (tx_s.service_rate_bps == 0 && tx_s.tax_rate_bps == 0)
                || (tx_s.service_rate_bps == 500 && tx_s.tax_rate_bps == 1_100)
        );

        // pay vs update_discount (snapshot type/value must match either before or after)
        let (ord_d, _) = make_served_dine_in(&pool, &format!("RD{round}"), &prod, 1).await;
        let pd1 = pool.clone();
        let pd2 = pool.clone();
        let disc_id = disc.id.clone();
        let disc_id_2 = disc.id.clone();
        let next_val = if round % 2 == 0 { 2_000 } else { 1_000 };
        let h_pay_d = sqlx::__rt::spawn(async move {
            payment::pay_order(
                &pd1,
                PayOrderInput {
                    order_id: ord_d,
                    discount_id: Some(disc_id),
                    payment_method: "cash".into(),
                    paid: 50_000,
                    actor_label: None,
                },
                DATE,
                T2,
            )
            .await
        });
        let h_disc = sqlx::__rt::spawn(async move {
            settings::update_discount(
                &pd2,
                &disc_id_2,
                UpdateDiscount {
                    name: format!("Disc {next_val}"),
                    discount_type: DiscountType::Percent,
                    value: next_val,
                    valid_from: None,
                    valid_until: None,
                },
            )
            .await
        });
        let tx_d = h_pay_d.await.unwrap();
        h_disc.await.unwrap();
        let val = tx_d.discount_value_snapshot.unwrap();
        assert!(val == 1_000 || val == 2_000);
        assert_eq!(tx_d.discount_type_snapshot, Some(DiscountType::Percent));
    }

    assert_all_invariants(&pool).await.unwrap();
    pool.close().await;
    let _ = std::fs::remove_file(path);
}
