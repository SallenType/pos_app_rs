use super::common::{create_category, create_product, migrate_to, migrated_pool, test_pool};

#[sqlx::test]
async fn fresh_database_migrates_through_version_seven() {
    let pool = test_pool().await;
    migrate_to(&pool, 7).await;
    let version: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    let table_exists: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='inventory_movements'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(version, 7);
    assert_eq!(table_exists, 1);
}

#[sqlx::test]
async fn sequential_upgrade_preserves_real_rows_and_product_stock() {
    let pool = test_pool().await;
    migrate_to(&pool, 2).await;
    create_category(&pool, "cat-1", "Makanan").await;
    create_product(&pool, "prod-1", "cat-1", 10).await;
    sqlx::query("INSERT INTO transactions (id, invoice_no, subtotal, total, paid) VALUES ('tx-1','INV-1',25000,25000,25000)")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO stock_movements (id, product_id, quantity_delta, reason) VALUES ('mv-2','prod-1',2,'stok lama')")
        .execute(&pool).await.unwrap();
    sqlx::query("UPDATE products SET stock=12 WHERE id='prod-1'")
        .execute(&pool).await.unwrap();
    assert_eq!(stock(&pool).await, 12);

    migrate_to(&pool, 3).await;
    sqlx::query("INSERT INTO inventory_movements (id, product_id, quantity_delta, reason) VALUES ('mv-3','prod-1',3,'setelah 0003')")
        .execute(&pool).await.unwrap();
    assert_eq!(stock(&pool).await, 15);

    migrate_to(&pool, 4).await;
    sqlx::query("INSERT INTO inventory_movements (id, product_id, quantity_delta, reason, movement_type, stock_before, stock_after) VALUES ('mv-4','prod-1',1,'setelah 0004','stock_in',15,16)")
        .execute(&pool).await.unwrap();
    assert_eq!(stock(&pool).await, 16);

    migrate_to(&pool, 5).await;
    sqlx::query("INSERT INTO inventory_movements (id, product_id, quantity_delta, reason, movement_type, stock_before, stock_after) VALUES ('mv-5','prod-1',1,'setelah 0005','stock_in',16,17)")
        .execute(&pool).await.unwrap();
    assert_eq!(stock(&pool).await, 17);

    migrate_to(&pool, 6).await;
    sqlx::query("INSERT INTO inventory_movements (id, product_id, quantity_delta, reason, movement_type, stock_before, stock_after, physical_stock) VALUES ('mv-6','prod-1',0,'hitung ulang','stock_opname',17,17,17)")
        .execute(&pool).await.unwrap();

    let category_values: (String, String, String) = sqlx::query_as(
        "SELECT name, created_at, updated_at FROM categories WHERE id='cat-1'",
    )
        .fetch_one(&pool).await.unwrap();
    let product_values: (String, i64, i64, i64) = sqlx::query_as(
        "SELECT name, price, cost, stock FROM products WHERE id='prod-1'",
    ).fetch_one(&pool).await.unwrap();
    let transaction_values: (String, i64, i64) = sqlx::query_as(
        "SELECT invoice_no, subtotal, paid FROM transactions WHERE id='tx-1'",
    ).fetch_one(&pool).await.unwrap();
    let legacy_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements WHERE id IN ('mv-2','mv-3','mv-4','mv-5')")
        .fetch_one(&pool).await.unwrap();

    assert_eq!(category_values.0, "Makanan");
    assert_eq!(category_values.1, category_values.2);
    assert_eq!(product_values, ("Nasi Goreng".into(), 25000, 12000, 17));
    assert_eq!(transaction_values, ("INV-1".into(), 25000, 25000));
    assert_eq!(legacy_rows, 4);
    assert_eq!(stock(&pool).await, 17);
}

#[sqlx::test]
async fn constraints_foreign_keys_and_indexes_are_installed() {
    let pool = migrated_pool().await;
    create_category(&pool, "cat-1", "Makanan").await;
    create_product(&pool, "prod-1", "cat-1", 0).await;

    let fk_count: i64 = sqlx::query_scalar(r#"SELECT COUNT(*) FROM pragma_foreign_key_list('inventory_movements') WHERE "table"='products'"#)
        .fetch_one(&pool).await.unwrap();
    let index_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_inventory_movements_product_created'")
        .fetch_one(&pool).await.unwrap();
    let rejected_negative_stock = sqlx::query("INSERT INTO inventory_movements (id,product_id,quantity_delta,reason,movement_type,stock_before,stock_after) VALUES ('bad','prod-1',-1,'minus','stock_out',0,-1)")
        .execute(&pool).await.is_err();
    let rejected_duplicate_sku = sqlx::query("INSERT INTO products (id,name,sku,price) VALUES ('prod-2','Duplikat','SKU-prod-1',1000)")
        .execute(&pool).await.is_err();

    assert_eq!(fk_count, 1);
    assert_eq!(index_count, 1);
    assert!(rejected_negative_stock);
    assert!(rejected_duplicate_sku);
}

#[sqlx::test]
async fn foreign_key_check_is_clean_after_all_migrations() {
    let pool = migrated_pool().await;
    let violations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .fetch_one(&pool).await.unwrap();

    assert_eq!(violations, 0);
}

#[sqlx::test]
async fn rebuilt_inventory_movements_rejects_direct_update_and_delete() {
    let pool = migrated_pool().await;
    create_category(&pool, "cat-1", "Makanan").await;
    create_product(&pool, "prod-1", "cat-1", 0).await;
    sqlx::query("INSERT INTO inventory_movements (id,product_id,quantity_delta,reason,movement_type,stock_before,stock_after) VALUES ('mv-1','prod-1',1,'masuk','stock_in',0,1)")
        .execute(&pool).await.unwrap();

    let update_rejected = sqlx::query("UPDATE inventory_movements SET reason='ubah' WHERE id='mv-1'")
        .execute(&pool).await.is_err();
    let delete_rejected = sqlx::query("DELETE FROM inventory_movements WHERE id='mv-1'")
        .execute(&pool).await.is_err();

    assert!(update_rejected);
    assert!(delete_rejected);
}

#[sqlx::test]
async fn rebuilt_inventory_movements_trigger_applies_stock_delta() {
    let pool = migrated_pool().await;
    create_category(&pool, "cat-1", "Makanan").await;
    create_product(&pool, "prod-1", "cat-1", 4).await;
    sqlx::query("INSERT INTO inventory_movements (id,product_id,quantity_delta,reason,movement_type,stock_before,stock_after) VALUES ('mv-1','prod-1',3,'stok masuk','stock_in',4,7)")
        .execute(&pool).await.unwrap();

    assert_eq!(stock(&pool).await, 7);
}

async fn stock(pool: &sqlx::SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT stock FROM products WHERE id='prod-1'")
        .fetch_one(pool)
        .await
        .unwrap()
}
