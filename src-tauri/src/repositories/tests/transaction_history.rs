use super::common::{create_category, create_product, migrate_to, test_pool};
use crate::{
    error::AppError,
    models::{
        dining_table::NewDiningTable,
        discount::{DiscountType, NewDiscount, UpdateDiscount},
        order::{NewOrder, OrderType},
        payment::PayOrderInput,
        product::NewProduct,
        store_settings::UpdateStoreSettings,
        transaction::{NewTransaction, NewTransactionItem, TransactionListFilter, TransactionSource},
    },
    services::{dining_table, order, payment, product, settings, transaction},
};
use sqlx::SqlitePool;

const DATE: &str = "2026-12-22";
const DAY_COMPACT: &str = "20261222";
const T0: &str = "2026-12-22T10:00:00.000Z";
const T1: &str = "2026-12-22T10:01:00.000Z";
const T2: &str = "2026-12-22T10:05:00.000Z";

async fn pool_v11() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 11).await;
    pool
}

async fn configure_store(pool: &SqlitePool, service_bps: i64, tax_bps: i64) {
    settings::update_store_settings(
        pool,
        UpdateStoreSettings {
            store_name: "Warung Riwayat".into(),
            address: Some("Jl. Braga 1".into()),
            phone: Some("0812345678".into()),
            tax_rate_bps: tax_bps,
            service_rate_bps: service_bps,
            paper_width_mm: Some(58),
            characters_per_line: Some(32),
            receipt_footer: Some("Terima kasih".into()),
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
) -> (String, String, String) {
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
    let order_code = created.order.order_code;
    order::add_item(pool, &order_id, product_id, qty, Some("Tanpa es".into()), T1)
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
    (order_id, order_code, table.id)
}

#[sqlx::test]
async fn history_get_transaction_reads_legacy_standalone_row() {
    let pool = test_pool().await;
    migrate_to(&pool, 9).await;
    create_category(&pool, "leg-cat", "Menu").await;
    create_product(&pool, "leg-prod", "leg-cat", 10).await;
    sqlx::query(
        "INSERT INTO transactions (id, invoice_no, subtotal, discount, total, paid, change_amount, payment_method, created_at) \
         VALUES ('leg-tx', 'INV-20261220-0001', 25000, 0, 25000, 30000, 5000, 'cash', '2026-12-20T05:00:00.000Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO transaction_items (id, transaction_id, product_id, product_name, price, qty, line_total) \
         VALUES ('leg-item', 'leg-tx', 'leg-prod', 'Nasi Goreng', 25000, 1, 25000)",
    )
    .execute(&pool)
    .await
    .unwrap();
    migrate_to(&pool, 11).await;

    let detail = transaction::get(&pool, "leg-tx").await.unwrap();
    assert_eq!(detail.source, TransactionSource::Standalone);
    assert_eq!(detail.order_id, None);
    assert_eq!(detail.order_code, None);
    assert_eq!(detail.order_type, None);
    assert_eq!(detail.table_label, None);
    assert_eq!(detail.service_rate_bps, 0);
    assert_eq!(detail.service_charge, 0);
    assert_eq!(detail.tax_rate_bps, 0);
    assert_eq!(detail.tax_amount, 0);
    assert_eq!(detail.discount_name_snapshot, None);
    assert_eq!(detail.receipt_snapshot_json, None);
    assert_eq!(detail.items.len(), 1);
    assert_eq!(detail.items[0].order_item_id, None);
}

#[sqlx::test]
async fn history_get_transaction_reads_order_payment_with_items_and_snapshots() {
    let pool = pool_v11().await;
    configure_store(&pool, 500, 1_100).await;
    let prod = make_product(&pool, "Menu 10001", 10_001, 10).await;
    let (ord_id, ord_code, _) = make_served_dine_in(&pool, "A1", &prod, 1).await;
    let disc = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Promo 2.5%".into(),
            discount_type: DiscountType::Percent,
            value: 250,
            is_active: Some(true),
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();
    let paid = payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord_id.clone(),
            discount_id: Some(disc.id.clone()),
            payment_method: "qris".into(),
            paid: 11_365,
            actor_label: Some("Kasir Rani".into()),
        },
        DATE,
        T2,
    )
    .await
    .unwrap();

    let detail = transaction::get(&pool, &paid.id).await.unwrap();
    assert_eq!(detail.source, TransactionSource::Order);
    assert_eq!(detail.order_id.as_deref(), Some(ord_id.as_str()));
    assert_eq!(detail.order_code.as_deref(), Some(ord_code.as_str()));
    assert_eq!(detail.order_type.as_deref(), Some("dine_in"));
    assert_eq!(detail.table_label.as_deref(), Some("A1"));
    assert_eq!(detail.discount_id.as_deref(), Some(disc.id.as_str()));
    assert_eq!(detail.discount_name_snapshot.as_deref(), Some("Promo 2.5%"));
    assert_eq!(detail.discount_type_snapshot, Some(DiscountType::Percent));
    assert_eq!(detail.discount_value_snapshot, Some(250));
    assert_eq!(
        (detail.subtotal, detail.discount, detail.service_rate_bps, detail.service_charge, detail.tax_rate_bps, detail.tax_amount, detail.total),
        (10_001, 250, 500, 488, 1_100, 1_126, 11_365)
    );
    assert_eq!(detail.actor_label.as_deref(), Some("Kasir Rani"));
    assert!(detail.receipt_snapshot_json.is_some());
    assert_eq!(detail.items.len(), 1);
    assert!(detail.items[0].order_item_id.is_some());

    // Lookup by invoice_no also returns the same record
    let by_invoice = transaction::get(&pool, &paid.invoice_no).await.unwrap();
    assert_eq!(by_invoice.id, paid.id);
}

#[sqlx::test]
async fn history_get_transaction_returns_not_found_for_missing_id() {
    let pool = pool_v11().await;
    assert!(matches!(
        transaction::get(&pool, "tidak-ada").await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        transaction::get(&pool, "   ").await,
        Err(AppError::Validation(_))
    ));
}

#[sqlx::test]
async fn history_get_order_payment_handles_paid_unpaid_closed_and_missing_order() {
    let pool = pool_v11().await;
    configure_store(&pool, 0, 0).await;
    let prod = make_product(&pool, "Soto", 20_000, 10).await;
    let (ord_paid, _, _) = make_served_dine_in(&pool, "M1", &prod, 1).await;
    let (ord_void, _, _) = make_served_dine_in(&pool, "M2", &prod, 1).await;
    let (ord_open, _, _) = make_served_dine_in(&pool, "M3", &prod, 1).await;

    payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord_paid.clone(),
            discount_id: None,
            payment_method: "cash".into(),
            paid: 20_000,
            actor_label: None,
        },
        DATE,
        T2,
    )
    .await
    .unwrap();
    payment::close_order_unpaid(&pool, &ord_void, "tidak bayar", None, T2)
        .await
        .unwrap();

    // Missing order -> NotFound
    assert!(matches!(
        transaction::get_order_payment(&pool, "missing-order").await,
        Err(AppError::NotFound(_))
    ));
    // Open order without payment -> None
    assert!(transaction::get_order_payment(&pool, &ord_open)
        .await
        .unwrap()
        .is_none());
    // Closed unpaid order -> None
    assert!(transaction::get_order_payment(&pool, &ord_void)
        .await
        .unwrap()
        .is_none());
    // Paid order -> Some(detail) identical to get_transaction
    let by_order = transaction::get_order_payment(&pool, &ord_paid)
        .await
        .unwrap()
        .unwrap();
    let by_tx = transaction::get(&pool, &by_order.id).await.unwrap();
    assert_eq!(by_order.id, by_tx.id);
    assert_eq!(by_order.invoice_no, by_tx.invoice_no);
    assert_eq!(by_order.items.len(), by_tx.items.len());
}

#[sqlx::test]
async fn history_list_filters_by_source_payment_method_and_escaped_invoice_search() {
    let pool = pool_v11().await;
    configure_store(&pool, 0, 0).await;
    let prod = make_product(&pool, "Mie", 10_000, 20).await;

    // Standalone cash
    let std_tx = transaction::create(
        &pool,
        NewTransaction {
            items: vec![NewTransactionItem {
                product_id: prod.clone(),
                qty: 1,
            }],
            discount: 0,
            paid: 10_000,
            payment_method: "cash".into(),
        },
    )
    .await
    .unwrap();

    // Order qris
    let (ord_id, ord_code, _) = make_served_dine_in(&pool, "F1", &prod, 1).await;
    let ord_tx = payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord_id,
            discount_id: None,
            payment_method: "qris".into(),
            paid: 10_000,
            actor_label: None,
        },
        DATE,
        T2,
    )
    .await
    .unwrap();

    let only_order = transaction::list_history(
        &pool,
        TransactionListFilter {
            source: Some("order".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(only_order.total_count, 1);
    assert_eq!(only_order.items[0].id, ord_tx.id);
    assert_eq!(only_order.items[0].order_code.as_deref(), Some(ord_code.as_str()));

    let only_cash = transaction::list_history(
        &pool,
        TransactionListFilter {
            payment_method: Some("cash".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(only_cash.total_count, 1);
    assert_eq!(only_cash.items[0].id, std_tx.id);

    // Escaped LIKE: '%' must NOT match everything
    let pct_search = transaction::list_history(
        &pool,
        TransactionListFilter {
            invoice_search: Some("%".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(pct_search.total_count, 0);

    let inv_match = transaction::list_history(
        &pool,
        TransactionListFilter {
            invoice_search: Some(ord_tx.invoice_no.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(inv_match.total_count, 1);
    assert_eq!(inv_match.items[0].id, ord_tx.id);

    // Invalid filter values rejected
    assert!(matches!(
        transaction::list_history(
            &pool,
            TransactionListFilter {
                source: Some("unknown".into()),
                ..Default::default()
            },
        )
        .await,
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        transaction::list_history(
            &pool,
            TransactionListFilter {
                payment_method: Some("crypto".into()),
                ..Default::default()
            },
        )
        .await,
        Err(AppError::Validation(_))
    ));
}

#[sqlx::test]
async fn history_list_date_filter_handles_local_midnight_boundary_timezone_independently() {
    let pool = pool_v11().await;
    configure_store(&pool, 0, 0).await;
    let prod = make_product(&pool, "Kopi", 10_000, 20).await;
    let (ord_before, _, _) = make_served_dine_in(&pool, "TZ1", &prod, 1).await;
    let (ord_in, _, _) = make_served_dine_in(&pool, "TZ2", &prod, 1).await;
    let (ord_after, _, _) = make_served_dine_in(&pool, "TZ3", &prod, 1).await;

    // Simulate UTC+7 local date 2026-12-22:
    // UTC window is [2026-12-21T17:00:00.000Z, 2026-12-22T17:00:00.000Z).
    payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord_before,
            discount_id: None,
            payment_method: "cash".into(),
            paid: 10_000,
            actor_label: None,
        },
        "2026-12-21",
        "2026-12-21T16:59:59.999Z",
    )
    .await
    .unwrap();
    let tx_in = payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord_in,
            discount_id: None,
            payment_method: "cash".into(),
            paid: 10_000,
            actor_label: None,
        },
        "2026-12-22",
        "2026-12-21T17:30:00.000Z", // 2026-12-22 00:30 local in UTC+7
    )
    .await
    .unwrap();
    payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord_after,
            discount_id: None,
            payment_method: "cash".into(),
            paid: 10_000,
            actor_label: None,
        },
        "2026-12-23",
        "2026-12-22T17:00:00.000Z", // exclusive upper bound
    )
    .await
    .unwrap();

    // Direct UTC bounds make the test deterministic on ANY machine timezone
    let page = transaction::list_history_with_utc_bounds(
        &pool,
        TransactionListFilter::default(),
        Some("2026-12-21T17:00:00.000Z".into()),
        Some("2026-12-22T17:00:00.000Z".into()),
    )
    .await
    .unwrap();
    assert_eq!(page.total_count, 1);
    assert_eq!(page.items[0].id, tx_in.id);

    // Invalid calendar date and reversed range rejected by list_history
    assert!(matches!(
        transaction::list_history(
            &pool,
            TransactionListFilter {
                from_date: Some("2025-02-30".into()),
                ..Default::default()
            },
        )
        .await,
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        transaction::list_history(
            &pool,
            TransactionListFilter {
                from_date: Some("2026-12-23".into()),
                to_date: Some("2026-12-22".into()),
                ..Default::default()
            },
        )
        .await,
        Err(AppError::Validation(_))
    ));
}

#[sqlx::test]
async fn history_list_orders_stably_and_paginates_bounds_with_total_count() {
    let pool = pool_v11().await;
    configure_store(&pool, 0, 0).await;
    let prod = make_product(&pool, "Teh", 5_000, 20).await;
    let mut ids = Vec::new();
    for idx in 0..3 {
        let (ord_id, _, _) = make_served_dine_in(&pool, &format!("P{idx}"), &prod, 1).await;
        let tx = payment::pay_order(
            &pool,
            PayOrderInput {
                order_id: ord_id,
                discount_id: None,
                payment_method: "cash".into(),
                paid: 5_000,
                actor_label: None,
            },
            DATE,
            T2, // identical created_at for all 3
        )
        .await
        .unwrap();
        ids.push(tx.id);
    }
    ids.sort();
    ids.reverse(); // created_at equal -> ORDER BY id DESC

    let p1 = transaction::list_history(
        &pool,
        TransactionListFilter {
            limit: Some(2),
            offset: Some(0),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let p2 = transaction::list_history(
        &pool,
        TransactionListFilter {
            limit: Some(2),
            offset: Some(2),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let past_end = transaction::list_history(
        &pool,
        TransactionListFilter {
            limit: Some(2),
            offset: Some(10),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    assert_eq!(p1.total_count, 3);
    assert_eq!(p2.total_count, 3);
    assert_eq!(past_end.total_count, 3);
    assert_eq!(p1.items.len(), 2);
    assert_eq!(p2.items.len(), 1);
    assert!(past_end.items.is_empty());
    let combined: Vec<String> = p1
        .items
        .into_iter()
        .chain(p2.items)
        .map(|x| x.id)
        .collect();
    assert_eq!(combined, ids);

    // Invalid limit (0, 201) and negative offset rejected
    for (limit, offset) in [(Some(0), Some(0)), (Some(201), Some(0)), (Some(10), Some(-1))] {
        assert!(matches!(
            transaction::list_history(
                &pool,
                TransactionListFilter {
                    limit,
                    offset,
                    ..Default::default()
                },
            )
            .await,
            Err(AppError::Validation(_))
        ));
    }
}

#[sqlx::test]
async fn history_snapshots_survive_product_discount_and_settings_mutations() {
    let pool = pool_v11().await;
    configure_store(&pool, 500, 1_100).await;
    let prod = make_product(&pool, "Bakso Asli", 20_000, 10).await;
    let (ord_id, _, _) = make_served_dine_in(&pool, "S1", &prod, 1).await;
    let disc = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Diskon Lama".into(),
            discount_type: DiscountType::Fixed,
            value: 2_000,
            is_active: Some(true),
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();
    let paid = payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord_id,
            discount_id: Some(disc.id.clone()),
            payment_method: "cash".into(),
            paid: 25_000,
            actor_label: Some("Kasir".into()),
        },
        DATE,
        T2,
    )
    .await
    .unwrap();
    let snap_before = paid.receipt_snapshot_json.clone();

    // Mutate product, discount, and store_settings after payment
    sqlx::query("UPDATE products SET name = 'Bakso Baru', price = 99999, is_active = 0 WHERE id = ?")
        .bind(&prod)
        .execute(&pool)
        .await
        .unwrap();
    settings::update_discount(
        &pool,
        &disc.id,
        UpdateDiscount {
            name: "Diskon Baru".into(),
            discount_type: DiscountType::Percent,
            value: 5_000,
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();
    configure_store(&pool, 0, 0).await;

    let loaded = transaction::get(&pool, &paid.id).await.unwrap();
    assert_eq!(loaded.items[0].product_name, "Bakso Asli");
    assert_eq!(loaded.items[0].price, 20_000);
    assert_eq!(loaded.discount_name_snapshot.as_deref(), Some("Diskon Lama"));
    assert_eq!(loaded.discount_type_snapshot, Some(DiscountType::Fixed));
    assert_eq!(loaded.discount_value_snapshot, Some(2_000));
    assert_eq!(loaded.service_rate_bps, 500);
    assert_eq!(loaded.tax_rate_bps, 1_100);
    assert_eq!(loaded.receipt_snapshot_json, snap_before);
}

#[sqlx::test]
async fn history_queries_are_read_only_and_never_duplicate_order_transactions() {
    let pool = pool_v11().await;
    configure_store(&pool, 500, 1_100).await;
    let prod = make_product(&pool, "Menu RO", 10_000, 10).await;
    let (ord_id, _, _) = make_served_dine_in(&pool, "RO1", &prod, 2).await;
    let paid = payment::pay_order(
        &pool,
        PayOrderInput {
            order_id: ord_id.clone(),
            discount_id: None,
            payment_method: "cash".into(),
            paid: 30_000,
            actor_label: Some("Kasir RO".into()),
        },
        DATE,
        T2,
    )
    .await
    .unwrap();

    async fn snapshot(pool: &SqlitePool) -> (i64, i64, i64, i64, i64) {
        let txs = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
            .fetch_one(pool)
            .await
            .unwrap();
        let items = sqlx::query_scalar("SELECT COUNT(*) FROM transaction_items")
            .fetch_one(pool)
            .await
            .unwrap();
        let mvs = sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements")
            .fetch_one(pool)
            .await
            .unwrap();
        let orders = sqlx::query_scalar("SELECT COUNT(*) FROM orders")
            .fetch_one(pool)
            .await
            .unwrap();
        let lock_val = sqlx::query_scalar("SELECT value FROM transaction_sequence_lock WHERE id = 1")
            .fetch_one(pool)
            .await
            .unwrap();
        (txs, items, mvs, orders, lock_val)
    }

    let before = snapshot(&pool).await;
    let _ = transaction::get(&pool, &paid.id).await.unwrap();
    let _ = transaction::get_order_payment(&pool, &ord_id).await.unwrap();
    let page = transaction::list_history(&pool, TransactionListFilter::default())
        .await
        .unwrap();
    let after = snapshot(&pool).await;

    assert_eq!(before, after);
    assert_eq!(page.total_count, 1);
    assert_eq!(page.items.len(), 1);
    // Print one raw receipt_snapshot_json so it can be inspected in test output if needed
    assert!(paid.receipt_snapshot_json.as_deref().unwrap().contains("\"invoiceNo\""));
}
