use super::common::{create_category, create_product, migrate_to, test_pool};
use crate::{
    models::{
        product::NewProduct,
        store_settings::StoreSettings,
        transaction::{NewTransaction, NewTransactionItem},
    },
    services::{product, transaction},
};
use sqlx::SqlitePool;

async fn v10_pool() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 10).await;
    pool
}

async fn seed_order_fixture(pool: &SqlitePool) -> (&'static str, &'static str, &'static str) {
    create_category(pool, "p4-cat", "Makanan").await;
    create_product(pool, "p4-prod", "p4-cat", 20).await;
    sqlx::query("INSERT INTO dining_tables (id, label) VALUES ('p4-table', 'M1')")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO orders (id, order_code, order_type, dining_table_id, status, subtotal) \
         VALUES ('p4-order', 'ORD-20261222-001', 'dine_in', 'p4-table', 'served', 25000)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO order_items (id, order_id, product_id, product_name, unit_price, qty, line_total, status) \
         VALUES ('p4-item', 'p4-order', 'p4-prod', 'Nasi Goreng', 25000, 1, 25000, 'served')",
    )
    .execute(pool)
    .await
    .unwrap();
    ("p4-prod", "p4-order", "p4-item")
}

#[sqlx::test]
async fn phase4_fresh_schema_reaches_v10_and_omits_later_subphase_tables() {
    let pool = v10_pool().await;

    let version: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(version, 10);

    for table in ["store_settings", "discounts"] {
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?")
                .bind(table)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(count, 1, "missing table {table}");
    }

    for deferred in [
        "order_closure_history",
        "kitchen_ticket_batches",
        "kitchen_ticket_batch_items",
        "document_print_logs",
    ] {
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?")
                .bind(deferred)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(count, 0, "table {deferred} must not exist in 4.1");
    }

    let settings: StoreSettings = sqlx::query_as("SELECT * FROM store_settings WHERE id = 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(settings.id, 1);
    assert_eq!(settings.store_name, "");
    assert_eq!(settings.tax_rate_bps, 0);
    assert_eq!(settings.service_rate_bps, 0);
    assert_eq!(settings.paper_width_mm, None);
    assert_eq!(settings.characters_per_line, None);
    assert!(!settings.is_configured);

    let indexes: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type='index' AND name IN (\
         'idx_discounts_active_period_name',\
         'idx_transactions_order_id',\
         'idx_transactions_created_invoice',\
         'idx_transaction_items_order_item_id',\
         'idx_inventory_movements_transaction_id'\
         ) ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(indexes.len(), 5);

    let fk_violations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(fk_violations, 0);
}

#[sqlx::test]
async fn phase4_upgrade_from_v9_preserves_legacy_transactions_items_and_sale_movements() {
    let pool = test_pool().await;
    migrate_to(&pool, 9).await;
    create_category(&pool, "leg-cat", "Menu").await;
    create_product(&pool, "leg-prod", "leg-cat", 10).await;

    sqlx::query(
        "INSERT INTO transactions (id, invoice_no, subtotal, discount, total, paid, change_amount, payment_method, created_at) \
         VALUES ('leg-tx', 'INV-20261220-0001', 50000, 5000, 45000, 50000, 5000, 'cash', '2026-12-20T10:00:00.000Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO transaction_items (id, transaction_id, product_id, product_name, price, qty, line_total) \
         VALUES ('leg-item', 'leg-tx', 'leg-prod', 'Nasi Goreng', 25000, 2, 50000)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO inventory_movements (id, product_id, quantity_delta, reason, movement_type, stock_before, stock_after) \
         VALUES ('leg-sale', 'leg-prod', -2, 'Penjualan lama', 'sale', 10, 8)",
    )
    .execute(&pool)
    .await
    .unwrap();

    migrate_to(&pool, 10).await;

    let tx_core: (String, String, Option<String>, i64, i64, i64, i64, String) = sqlx::query_as(
        "SELECT invoice_no, source, order_id, subtotal, discount, total, paid, payment_method \
         FROM transactions WHERE id='leg-tx'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        tx_core,
        (
            "INV-20261220-0001".into(),
            "standalone".into(),
            None,
            50000,
            5000,
            45000,
            50000,
            "cash".into(),
        )
    );
    #[derive(Debug, PartialEq, sqlx::FromRow)]
    struct TxExt {
        change_amount: i64,
        service_rate_bps: i64,
        service_charge: i64,
        tax_rate_bps: i64,
        tax_amount: i64,
        receipt_snapshot_json: Option<String>,
        receipt_text: Option<String>,
        actor_label: Option<String>,
    }

    let tx_ext: TxExt = sqlx::query_as(
        "SELECT change_amount, service_rate_bps, service_charge, tax_rate_bps, tax_amount, \
         receipt_snapshot_json, receipt_text, actor_label \
         FROM transactions WHERE id='leg-tx'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        tx_ext,
        TxExt {
            change_amount: 5000,
            service_rate_bps: 0,
            service_charge: 0,
            tax_rate_bps: 0,
            tax_amount: 0,
            receipt_snapshot_json: None,
            receipt_text: None,
            actor_label: None,
        }
    );

    let item_row: (String, i64, i64, i64, Option<String>) = sqlx::query_as(
        "SELECT product_name, price, qty, line_total, order_item_id \
         FROM transaction_items WHERE id='leg-item'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(item_row, ("Nasi Goreng".into(), 25000, 2, 50000, None));

    let movement_row: (String, i64, i64, i64, Option<String>) = sqlx::query_as(
        "SELECT movement_type, quantity_delta, stock_before, stock_after, transaction_id \
         FROM inventory_movements WHERE id='leg-sale'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(movement_row, ("sale".into(), -2, 10, 8, None));

    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id='leg-prod'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stock, 8);

    let fk_violations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(fk_violations, 0);
}

#[sqlx::test]
async fn phase4_store_settings_enforces_singleton_and_bounds() {
    let pool = v10_pool().await;

    assert!(
        sqlx::query("INSERT INTO store_settings (id) VALUES (2)")
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE store_settings SET tax_rate_bps = 10001 WHERE id = 1")
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE store_settings SET service_rate_bps = -1 WHERE id = 1")
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE store_settings SET paper_width_mm = 72 WHERE id = 1")
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE store_settings SET characters_per_line = 15 WHERE id = 1")
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE store_settings SET is_configured = 2 WHERE id = 1")
            .execute(&pool)
            .await
            .is_err()
    );

    sqlx::query(
        "UPDATE store_settings SET store_name='Warung Kita', tax_rate_bps=1100, service_rate_bps=500, \
         paper_width_mm=58, characters_per_line=32, is_configured=1 WHERE id = 1",
    )
    .execute(&pool)
    .await
    .unwrap();
}

#[sqlx::test]
async fn phase4_discounts_enforce_constraints_and_block_delete() {
    let pool = v10_pool().await;

    sqlx::query(
        "INSERT INTO discounts (id, name, discount_type, value, is_active, valid_from, valid_until) \
         VALUES ('d-fixed', 'Potongan 5K', 'fixed', 5000, 1, '2026-12-01', '2026-12-31')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO discounts (id, name, discount_type, value, is_active) \
         VALUES ('d-pct', 'Promo 10%', 'percent', 1000, 1)",
    )
    .execute(&pool)
    .await
    .unwrap();

    // Invalid name, percent > 10000, negative fixed, reversed validity dates
    assert!(sqlx::query(
        "INSERT INTO discounts (id, name, discount_type, value) VALUES ('bad-1', '   ', 'fixed', 100)"
    )
    .execute(&pool)
    .await
    .is_err());
    assert!(sqlx::query(
        "INSERT INTO discounts (id, name, discount_type, value) VALUES ('bad-2', 'Over', 'percent', 10001)"
    )
    .execute(&pool)
    .await
    .is_err());
    assert!(sqlx::query(
        "INSERT INTO discounts (id, name, discount_type, value) VALUES ('bad-3', 'Neg', 'fixed', -1)"
    )
    .execute(&pool)
    .await
    .is_err());
    assert!(
        sqlx::query(
            "INSERT INTO discounts (id, name, discount_type, value, valid_from, valid_until) \
         VALUES ('bad-4', 'Dates', 'fixed', 100, '2026-12-31', '2026-12-01')"
        )
        .execute(&pool)
        .await
        .is_err()
    );

    // Physical DELETE must be blocked by trigger
    assert!(
        sqlx::query("DELETE FROM discounts WHERE id = 'd-fixed'")
            .execute(&pool)
            .await
            .is_err()
    );
    let still_exists: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM discounts WHERE id = 'd-fixed'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(still_exists, 1);
}

#[sqlx::test]
async fn phase4_transaction_source_order_id_uniqueness_and_total_triggers() {
    let pool = v10_pool().await;
    let (_prod, order_id, item_id) = seed_order_fixture(&pool).await;

    // Valid standalone transactions may both have order_id NULL
    for (id, inv) in [("s-1", "INV-S-1"), ("s-2", "INV-S-2")] {
        sqlx::query(
            "INSERT INTO transactions (id, invoice_no, source, order_id, subtotal, total, paid, change_amount, payment_method) \
             VALUES (?, ?, 'standalone', NULL, 10000, 10000, 10000, 0, 'cash')",
        )
        .bind(id)
        .bind(inv)
        .execute(&pool)
        .await
        .unwrap();
    }

    // Inconsistent source / order_id rejected
    assert!(sqlx::query(
        "INSERT INTO transactions (id, invoice_no, source, order_id, subtotal, total, paid, change_amount, payment_method) \
         VALUES ('bad-s', 'INV-BS', 'standalone', ?, 10000, 10000, 10000, 0, 'cash')",
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .is_err());
    assert!(sqlx::query(
        "INSERT INTO transactions (id, invoice_no, source, order_id, subtotal, total, paid, change_amount, payment_method) \
         VALUES ('bad-o', 'INV-BO', 'order', NULL, 10000, 10000, 10000, 0, 'cash')",
    )
    .execute(&pool)
    .await
    .is_err());

    // Valid order transaction with discount + service_charge + tax_amount
    // subtotal=10001, discount=250, discounted=9751, service=488, tax=1126, total=11365
    sqlx::query(
        "INSERT INTO transactions (\
         id, invoice_no, source, order_id, discount_type_snapshot, discount_value_snapshot, \
         subtotal, discount, service_rate_bps, service_charge, tax_rate_bps, tax_amount, \
         total, paid, change_amount, payment_method\
         ) VALUES (\
         'o-1', 'INV-O-1', 'order', ?, 'percent', 250, \
         10001, 250, 500, 488, 1100, 1126, \
         11365, 11365, 0, 'qris'\
         )",
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();

    // Duplicate order payment rejected by unique partial index
    assert!(sqlx::query(
        "INSERT INTO transactions (id, invoice_no, source, order_id, subtotal, total, paid, change_amount, payment_method) \
         VALUES ('o-2', 'INV-O-2', 'order', ?, 10000, 10000, 10000, 0, 'cash')",
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .is_err());

    // transaction_items.order_item_id unique partial index
    sqlx::query(
        "INSERT INTO transaction_items (id, transaction_id, product_id, product_name, price, qty, line_total, order_item_id) \
         VALUES ('ti-1', 'o-1', 'p4-prod', 'Nasi Goreng', 25000, 1, 25000, ?)",
    )
    .bind(item_id)
    .execute(&pool)
    .await
    .unwrap();
    assert!(sqlx::query(
        "INSERT INTO transaction_items (id, transaction_id, product_id, product_name, price, qty, line_total, order_item_id) \
         VALUES ('ti-2', 'o-1', 'p4-prod', 'Nasi Goreng', 25000, 1, 25000, ?)",
    )
    .bind(item_id)
    .execute(&pool)
    .await
    .is_err());

    // Wrong total formula rejected
    assert!(sqlx::query(
        "INSERT INTO transactions (id, invoice_no, source, subtotal, discount, service_charge, tax_amount, total, paid, change_amount, payment_method) \
         VALUES ('bad-tot', 'INV-BT', 'standalone', 10000, 1000, 500, 1000, 9000, 9000, 0, 'cash')",
    )
    .execute(&pool)
    .await
    .is_err());

    // Invalid UPDATE rejected (breaks total formula and source/order_id)
    assert!(
        sqlx::query("UPDATE transactions SET total = 9999 WHERE id = 'o-1'")
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE transactions SET order_id = NULL WHERE id = 'o-1'")
            .execute(&pool)
            .await
            .is_err()
    );

    // Non-cash order payment with overpayment rejected
    sqlx::query(
        "INSERT INTO orders (id, order_code, order_type, dining_table_id, status, subtotal) \
         VALUES ('p4-order-2', 'ORD-20261222-002', 'takeaway', NULL, 'served', 10000)",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(sqlx::query(
        "INSERT INTO transactions (id, invoice_no, source, order_id, subtotal, total, paid, change_amount, payment_method) \
         VALUES ('bad-nc', 'INV-NC', 'order', 'p4-order-2', 10000, 10000, 12000, 2000, 'qris')",
    )
    .execute(&pool)
    .await
    .is_err());

    // Out-of-bounds money / bps rejected
    assert!(sqlx::query(
        "INSERT INTO transactions (id, invoice_no, source, subtotal, total, paid, change_amount, payment_method) \
         VALUES ('bad-max', 'INV-MAX', 'standalone', 9000000000000001, 9000000000000001, 9000000000000001, 0, 'cash')",
    )
    .execute(&pool)
    .await
    .is_err());

    // Discount snapshot mismatch rejected
    assert!(sqlx::query(
        "INSERT INTO transactions (id, invoice_no, source, discount_type_snapshot, discount_value_snapshot, subtotal, total, paid, change_amount, payment_method) \
         VALUES ('bad-snap', 'INV-SNAP', 'standalone', 'percent', 10001, 10000, 10000, 10000, 0, 'cash')",
    )
    .execute(&pool)
    .await
    .is_err());
    assert!(sqlx::query(
        "INSERT INTO transactions (id, invoice_no, source, discount_type_snapshot, discount_value_snapshot, subtotal, total, paid, change_amount, payment_method) \
         VALUES ('bad-snap2', 'INV-SNAP2', 'standalone', NULL, 500, 10000, 10000, 10000, 0, 'cash')",
    )
    .execute(&pool)
    .await
    .is_err());

    let fk_violations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(fk_violations, 0);
}

#[sqlx::test]
async fn phase4_sale_movement_requires_standalone_transaction_id() {
    let pool = v10_pool().await;
    let (prod_id, order_id, _item_id) = seed_order_fixture(&pool).await;

    sqlx::query(
        "INSERT INTO transactions (id, invoice_no, source, order_id, subtotal, total, paid, change_amount, payment_method) \
         VALUES ('tx-order', 'INV-ORD-1', 'order', ?, 25000, 25000, 25000, 0, 'cash')",
    )
    .bind(order_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO transactions (id, invoice_no, source, order_id, subtotal, total, paid, change_amount, payment_method) \
         VALUES ('tx-standalone', 'INV-STD-1', 'standalone', NULL, 25000, 25000, 25000, 0, 'cash')",
    )
    .execute(&pool)
    .await
    .unwrap();

    // Sale without transaction_id rejected
    assert!(sqlx::query(
        "INSERT INTO inventory_movements (id, product_id, quantity_delta, reason, movement_type, stock_before, stock_after) \
         VALUES ('mv-null', ?, -1, 'tanpa tx', 'sale', 20, 19)",
    )
    .bind(prod_id)
    .execute(&pool)
    .await
    .is_err());

    // Sale pointing to source='order' rejected
    assert!(sqlx::query(
        "INSERT INTO inventory_movements (id, product_id, quantity_delta, reason, movement_type, stock_before, stock_after, transaction_id) \
         VALUES ('mv-order', ?, -1, 'ke order', 'sale', 20, 19, 'tx-order')",
    )
    .bind(prod_id)
    .execute(&pool)
    .await
    .is_err());

    // Sale pointing to missing transaction rejected
    assert!(sqlx::query(
        "INSERT INTO inventory_movements (id, product_id, quantity_delta, reason, movement_type, stock_before, stock_after, transaction_id) \
         VALUES ('mv-missing', ?, -1, 'missing', 'sale', 20, 19, 'tx-nope')",
    )
    .bind(prod_id)
    .execute(&pool)
    .await
    .is_err());

    // Non-sale movement with transaction_id rejected
    assert!(sqlx::query(
        "INSERT INTO inventory_movements (id, product_id, quantity_delta, reason, movement_type, stock_before, stock_after, transaction_id) \
         VALUES ('mv-in-tx', ?, 1, 'salah', 'stock_in', 20, 21, 'tx-standalone')",
    )
    .bind(prod_id)
    .execute(&pool)
    .await
    .is_err());

    // Valid sale pointing to source='standalone' succeeds
    sqlx::query(
        "INSERT INTO inventory_movements (id, product_id, quantity_delta, reason, movement_type, stock_before, stock_after, transaction_id) \
         VALUES ('mv-ok', ?, -2, 'valid sale', 'sale', 20, 18, 'tx-standalone')",
    )
    .bind(prod_id)
    .execute(&pool)
    .await
    .unwrap();

    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(prod_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stock, 18);

    // Legacy service::transaction::create binds transaction_id on sale movement
    let created_prod = product::create(
        &pool,
        NewProduct {
            name: "Es Teh".into(),
            sku: None,
            barcode: None,
            price: 5000,
            cost: Some(1000),
            stock: Some(10),
            low_stock_threshold: Some(2),
            category_id: None,
        },
    )
    .await
    .unwrap();
    let created_tx = transaction::create(
        &pool,
        NewTransaction {
            items: vec![NewTransactionItem {
                product_id: created_prod.id.clone(),
                qty: 3,
            }],
            discount: 0,
            paid: 15000,
            payment_method: "cash".into(),
        },
    )
    .await
    .unwrap();
    let linked_tx_id: Option<String> = sqlx::query_scalar(
        "SELECT transaction_id FROM inventory_movements WHERE product_id=? AND movement_type='sale'",
    )
    .bind(&created_prod.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(linked_tx_id.as_deref(), Some(created_tx.id.as_str()));

    let fk_violations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(fk_violations, 0);
}
