use super::common::{create_category, migrate_to, test_pool};
use sqlx::SqlitePool;

async fn orders_pool() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 7).await;
    pool
}

async fn insert_table(pool: &SqlitePool, id: &str, label: &str) {
    sqlx::query("INSERT INTO dining_tables (id, label) VALUES (?, ?)")
        .bind(id)
        .bind(label)
        .execute(pool)
        .await
        .unwrap();
}

async fn insert_order(
    pool: &SqlitePool,
    id: &str,
    code: &str,
    order_type: &str,
    table_id: Option<&str>,
    status: &str,
    closed_at: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO orders (id, order_code, order_type, dining_table_id, status, closed_at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(code)
    .bind(order_type)
    .bind(table_id)
    .bind(status)
    .bind(closed_at)
    .execute(pool)
    .await
    .unwrap();
}

async fn allocate_sequence(pool: &SqlitePool, date: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO order_sequences (business_date,last_number) VALUES (?,1) \
         ON CONFLICT(business_date) DO UPDATE SET last_number=last_number+1 \
         RETURNING last_number",
    )
    .bind(date)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test]
async fn orders_fresh_migration_creates_schema_through_version_seven() {
    let pool = orders_pool().await;
    let version: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    let tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN \
         ('dining_tables','orders','order_items','order_status_history','order_item_status_history','order_sequences')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(version, 7);
    assert_eq!(tables, 6);
}

#[sqlx::test]
async fn orders_upgrade_from_two_preserves_legacy_rows_and_inventory_schema_and_data() {
    let pool = test_pool().await;
    migrate_to(&pool, 2).await;
    create_category(&pool, "legacy-category", "Makanan lama").await;
    sqlx::query(
        "INSERT INTO products (id, category_id, name, sku, price, cost, stock) \
         VALUES ('legacy-product','legacy-category','Menu lama','LEGACY-1',12000,7000,5)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO transactions (id, invoice_no, subtotal, total, paid, change_amount) \
         VALUES ('legacy-tx','INV-OLD-1',12000,12000,15000,3000)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO transaction_items (id, transaction_id, product_id, product_name, price, qty, line_total) \
         VALUES ('legacy-ti','legacy-tx','legacy-product','Menu snapshot lama',12000,1,12000)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO stock_movements (id, product_id, quantity_delta, reason) \
         VALUES ('legacy-mv','legacy-product',2,'movement lama')",
    )
    .execute(&pool)
    .await
    .unwrap();

    migrate_to(&pool, 6).await;
    let movement_schema_before: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT type, name, sql FROM sqlite_master WHERE tbl_name='inventory_movements' \
         AND sql IS NOT NULL ORDER BY type, name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let movement_before: (String, i64, String, i64, i64, Option<i64>) = sqlx::query_as(
        "SELECT product_id, quantity_delta, reason, stock_before, stock_after, physical_stock \
         FROM inventory_movements WHERE id='legacy-mv'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    migrate_to(&pool, 7).await;
    let movement_schema_after: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT type, name, sql FROM sqlite_master WHERE tbl_name='inventory_movements' \
         AND sql IS NOT NULL ORDER BY type, name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let movement_after: (String, i64, String, i64, i64, Option<i64>) = sqlx::query_as(
        "SELECT product_id, quantity_delta, reason, stock_before, stock_after, physical_stock \
         FROM inventory_movements WHERE id='legacy-mv'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let old_data: (String, String, i64, i64, i64, String) = sqlx::query_as(
        "SELECT p.name, ti.product_name, t.subtotal, t.paid, p.stock, c.name \
         FROM products p JOIN categories c ON c.id=p.category_id \
         JOIN transaction_items ti ON ti.product_id=p.id \
         JOIN transactions t ON t.id=ti.transaction_id WHERE p.id='legacy-product'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let fk_violations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(movement_schema_after, movement_schema_before);
    assert_eq!(movement_after, movement_before);
    assert_eq!(old_data, ("Menu lama".into(), "Menu snapshot lama".into(), 12000, 15000, 5, "Makanan lama".into()));
    assert_eq!(fk_violations, 0);
}

#[sqlx::test]
async fn dining_table_label_is_trimmed_for_case_insensitive_uniqueness_and_bounds() {
    let pool = orders_pool().await;
    insert_table(&pool, "table-1", "  Meja A  ").await;
    let duplicate = sqlx::query("INSERT INTO dining_tables (id, label) VALUES ('table-2','meja a')")
        .execute(&pool)
        .await
        .is_err();
    let blank = sqlx::query("INSERT INTO dining_tables (id, label) VALUES ('table-3','   ')")
        .execute(&pool)
        .await
        .is_err();
    let too_long = sqlx::query("INSERT INTO dining_tables (id, label) VALUES ('table-4',?)")
        .bind("x".repeat(81))
        .execute(&pool)
        .await
        .is_err();

    assert!(duplicate);
    assert!(blank);
    assert!(too_long);
}

#[sqlx::test]
async fn orders_enforce_code_type_table_and_status_constraints() {
    let pool = orders_pool().await;
    insert_table(&pool, "table-1", "A1").await;
    insert_order(&pool, "order-1", "ORD-20261221-001", "dine_in", Some("table-1"), "pending", None).await;

    let duplicate_code = sqlx::query(
        "INSERT INTO orders (id,order_code,order_type,dining_table_id) VALUES ('order-2','ORD-20261221-001','takeaway',NULL)",
    ).execute(&pool).await.is_err();
    let dine_in_without_table = sqlx::query(
        "INSERT INTO orders (id,order_code,order_type) VALUES ('order-3','ORD-20261221-002','dine_in')",
    ).execute(&pool).await.is_err();
    let takeaway_with_table = sqlx::query(
        "INSERT INTO orders (id,order_code,order_type,dining_table_id) VALUES ('order-4','ORD-20261221-003','takeaway','table-1')",
    ).execute(&pool).await.is_err();
    let invalid_type = sqlx::query(
        "INSERT INTO orders (id,order_code,order_type) VALUES ('order-5','ORD-20261221-004','delivery')",
    ).execute(&pool).await.is_err();
    let invalid_status = sqlx::query(
        "INSERT INTO orders (id,order_code,order_type,status) VALUES ('order-6','ORD-20261221-005','takeaway','unknown')",
    ).execute(&pool).await.is_err();

    assert!(duplicate_code);
    assert!(dine_in_without_table);
    assert!(takeaway_with_table);
    assert!(invalid_type);
    assert!(invalid_status);
}

#[sqlx::test]
async fn one_open_dine_in_order_per_table_releases_on_cancel_or_close() {
    let pool = orders_pool().await;
    insert_table(&pool, "table-1", "A1").await;
    insert_order(&pool, "order-1", "ORD-20261221-001", "dine_in", Some("table-1"), "pending", None).await;
    let duplicate_open = sqlx::query(
        "INSERT INTO orders (id,order_code,order_type,dining_table_id) VALUES ('order-2','ORD-20261221-002','dine_in','table-1')",
    ).execute(&pool).await.is_err();
    assert!(duplicate_open);

    sqlx::query("UPDATE orders SET status='cancelled' WHERE id='order-1'")
        .execute(&pool).await.unwrap();
    insert_order(&pool, "order-2", "ORD-20261221-002", "dine_in", Some("table-1"), "pending", None).await;
    sqlx::query("UPDATE orders SET closed_at='2026-12-21T10:00:00Z' WHERE id='order-2'")
        .execute(&pool).await.unwrap();
    insert_order(&pool, "order-3", "ORD-20261221-003", "dine_in", Some("table-1"), "served", None).await;
    insert_order(&pool, "order-4", "ORD-20261221-004", "takeaway", None, "pending", None).await;
    insert_order(&pool, "order-5", "ORD-20261221-005", "takeaway", None, "pending", None).await;
}

#[sqlx::test]
async fn order_items_enforce_quantity_totals_foreign_keys_and_restrict_deletes() {
    let pool = orders_pool().await;
    create_category(&pool, "cat-1", "Makanan").await;
    sqlx::query("INSERT INTO products (id,category_id,name,price,cost,stock) VALUES ('prod-1','cat-1','Menu',1000,0,5)")
        .execute(&pool).await.unwrap();
    insert_order(&pool, "order-1", "ORD-20261221-001", "takeaway", None, "pending", None).await;

    let qty_zero = sqlx::query("INSERT INTO order_items (id,order_id,product_id,product_name,unit_price,qty,line_total) VALUES ('i0','order-1','prod-1','Menu',1000,0,0)")
        .execute(&pool).await.is_err();
    let qty_high = sqlx::query("INSERT INTO order_items (id,order_id,product_id,product_name,unit_price,qty,line_total) VALUES ('i1000','order-1','prod-1','Menu',1000,1000,1000000)")
        .execute(&pool).await.is_err();
    let bad_total = sqlx::query("INSERT INTO order_items (id,order_id,product_id,product_name,unit_price,qty,line_total) VALUES ('ibad','order-1','prod-1','Menu',1000,2,1000)")
        .execute(&pool).await.is_err();
    let missing_order = sqlx::query("INSERT INTO order_items (id,order_id,product_id,product_name,unit_price,qty,line_total) VALUES ('im-order','missing','prod-1','Menu',1000,1,1000)")
        .execute(&pool).await.is_err();
    let missing_product = sqlx::query("INSERT INTO order_items (id,order_id,product_id,product_name,unit_price,qty,line_total) VALUES ('im-prod','order-1','missing','Menu',1000,1,1000)")
        .execute(&pool).await.is_err();
    sqlx::query("INSERT INTO order_items (id,order_id,product_id,product_name,unit_price,qty,line_total) VALUES ('valid','order-1','prod-1','Menu',1000,2,2000)")
        .execute(&pool).await.unwrap();
    let delete_order_rejected = sqlx::query("DELETE FROM orders WHERE id='order-1'")
        .execute(&pool).await.is_err();
    let delete_product_rejected = sqlx::query("DELETE FROM products WHERE id='prod-1'")
        .execute(&pool).await.is_err();

    assert!(qty_zero && qty_high && bad_total && missing_order && missing_product);
    assert!(delete_order_rejected && delete_product_rejected);
}

#[sqlx::test]
async fn both_order_history_tables_reject_direct_update_and_delete() {
    let pool = orders_pool().await;
    create_category(&pool, "cat-1", "Makanan").await;
    sqlx::query("INSERT INTO products (id,category_id,name,price,cost,stock) VALUES ('prod-1','cat-1','Menu',1000,0,5)")
        .execute(&pool).await.unwrap();
    insert_order(&pool, "order-1", "ORD-20261221-001", "takeaway", None, "pending", None).await;
    sqlx::query("INSERT INTO order_items (id,order_id,product_id,product_name,unit_price,qty,line_total) VALUES ('item-1','order-1','prod-1','Menu',1000,1,1000)")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO order_status_history (id,order_id,to_status) VALUES ('oh-1','order-1','pending')")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO order_item_status_history (id,order_item_id,to_status) VALUES ('oih-1','item-1','pending')")
        .execute(&pool).await.unwrap();

    let order_update = sqlx::query("UPDATE order_status_history SET reason='edit' WHERE id='oh-1'")
        .execute(&pool).await.is_err();
    let order_delete = sqlx::query("DELETE FROM order_status_history WHERE id='oh-1'")
        .execute(&pool).await.is_err();
    let item_update = sqlx::query("UPDATE order_item_status_history SET reason='edit' WHERE id='oih-1'")
        .execute(&pool).await.is_err();
    let item_delete = sqlx::query("DELETE FROM order_item_status_history WHERE id='oih-1'")
        .execute(&pool).await.is_err();

    assert!(order_update && order_delete && item_update && item_delete);
}

#[sqlx::test]
async fn order_sequences_require_positive_numbers_and_return_daily_sequence() {
    let pool = orders_pool().await;
    let zero_rejected = sqlx::query("INSERT INTO order_sequences (business_date,last_number) VALUES ('20261221',0)")
        .execute(&pool).await.is_err();
    let first = allocate_sequence(&pool, "20261221").await;
    let second = allocate_sequence(&pool, "20261221").await;
    let third = allocate_sequence(&pool, "20261221").await;
    let next_day = allocate_sequence(&pool, "20261222").await;

    assert!(zero_rejected);
    assert_eq!((first, second, third, next_day), (1, 2, 3, 1));
}
