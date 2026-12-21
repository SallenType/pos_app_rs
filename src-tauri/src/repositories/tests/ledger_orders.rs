use super::common::{create_category, migrate_to, test_pool};
use sqlx::SqlitePool;

struct LedgerFixture {
    product_id: &'static str,
    order_id: &'static str,
    item_id: &'static str,
}

async fn ledger_pool() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 8).await;
    pool
}

async fn ledger_pool_v9() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 9).await;
    pool
}

async fn fixture(pool: &SqlitePool, stock: i64) -> LedgerFixture {
    create_category(pool, "ledger-cat", "Menu").await;
    sqlx::query(
        "INSERT INTO products (id,category_id,name,price,cost,stock) \
         VALUES ('ledger-product','ledger-cat','Makanan',10000,5000,?)",
    )
    .bind(stock)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO dining_tables (id,label) VALUES ('ledger-table','A1')")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO orders (id,order_code,order_type,dining_table_id) \
         VALUES ('ledger-order','ORD-20261221-001','dine_in','ledger-table')",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO order_items (id,order_id,product_id,product_name,unit_price,qty,line_total) \
         VALUES ('ledger-item','ledger-order','ledger-product','Makanan',10000,1,10000)",
    )
    .execute(pool)
    .await
    .unwrap();

    LedgerFixture {
        product_id: "ledger-product",
        order_id: "ledger-order",
        item_id: "ledger-item",
    }
}

#[sqlx::test]
async fn inventory_order_migration_fresh_database_reaches_version_nine() {
    let pool = ledger_pool_v9().await;
    let version: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
        .fetch_one(&pool).await.unwrap();
    assert_eq!(version, 9);
    let trigger_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='trigger' AND name='inventory_movements_apply_insert'",
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(trigger_count, 1);
}

#[sqlx::test]
async fn inventory_order_upgrade_from_two_to_nine_preserves_all_movements_and_stock() {
    let pool = test_pool().await;
    migrate_to(&pool, 2).await;
    create_category(&pool, "upgrade-cat", "Menu").await;
    sqlx::query("INSERT INTO products(id,category_id,name,price,cost,stock) VALUES('upgrade-product','upgrade-cat','Menu',100,50,20)")
        .execute(&pool).await.unwrap();
    migrate_to(&pool, 7).await;
    sqlx::query("INSERT INTO dining_tables(id,label) VALUES('upgrade-table','A1')").execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO orders(id,order_code,order_type,dining_table_id) VALUES('upgrade-order','ORD-20261221-001','dine_in','upgrade-table')").execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO order_items(id,order_id,product_id,product_name,unit_price,qty,line_total) VALUES('upgrade-item','upgrade-order','upgrade-product','Menu',100,1,100)").execute(&pool).await.unwrap();
    migrate_to(&pool, 8).await;
    let movements = [
        ("v9-opening", "opening_stock", 2_i64, None),
        ("v9-in", "stock_in", 3, None),
        ("v9-out", "stock_out", -1, None),
        ("v9-adjust", "stock_adjustment", 1, None),
        ("v9-sale", "sale", -2, None),
        ("v9-opname", "stock_opname", 0, Some(23_i64)),
        ("v9-order-add", "order_add", -1, None),
        ("v9-order-restore", "order_cancel_restore", 1, None),
    ];
    let mut current = 20_i64;
    for (id, kind, delta, physical) in movements {
        let after = current + delta;
        sqlx::query("INSERT INTO inventory_movements(id,product_id,order_id,order_item_id,quantity_delta,reason,movement_type,stock_before,stock_after,physical_stock) VALUES(?,'upgrade-product',?,?,?,'upgrade',?,?,?,?)")
            .bind(id)
            .bind(if kind.starts_with("order_") { Some("upgrade-order") } else { None })
            .bind(if kind.starts_with("order_") { Some("upgrade-item") } else { None })
            .bind(delta).bind(kind).bind(current).bind(after).bind(physical)
            .execute(&pool).await.unwrap();
        current = after;
    }
    let before: Vec<(String,String,i64,String,String,String,i64,i64,Option<i64>,Option<String>,Option<String>)> = sqlx::query_as("SELECT id,product_id,quantity_delta,reason,created_at,movement_type,stock_before,stock_after,physical_stock,order_id,order_item_id FROM inventory_movements ORDER BY id").fetch_all(&pool).await.unwrap();
    let stock_before: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id='upgrade-product'").fetch_one(&pool).await.unwrap();
    migrate_to(&pool, 9).await;
    let after: Vec<(String,String,i64,String,String,String,i64,i64,Option<i64>,Option<String>,Option<String>)> = sqlx::query_as("SELECT id,product_id,quantity_delta,reason,created_at,movement_type,stock_before,stock_after,physical_stock,order_id,order_item_id FROM inventory_movements ORDER BY id").fetch_all(&pool).await.unwrap();
    assert_eq!(before, after);
    assert_eq!(stock_before, sqlx::query_scalar::<_,i64>("SELECT stock FROM products WHERE id='upgrade-product'").fetch_one(&pool).await.unwrap());
}

#[sqlx::test]
async fn inventory_order_migration_nine_keeps_trigger_and_index_names() {
    let pool = test_pool().await;
    migrate_to(&pool, 8).await;
    let before: Vec<(String,String)> = sqlx::query_as("SELECT type,name FROM sqlite_master WHERE tbl_name='inventory_movements' AND type IN ('index','trigger') AND sql IS NOT NULL ORDER BY type,name").fetch_all(&pool).await.unwrap();
    migrate_to(&pool, 9).await;
    let after: Vec<(String,String)> = sqlx::query_as("SELECT type,name FROM sqlite_master WHERE tbl_name='inventory_movements' AND type IN ('index','trigger') AND sql IS NOT NULL ORDER BY type,name").fetch_all(&pool).await.unwrap();
    assert_eq!(before, after);
}

#[sqlx::test]
async fn inventory_order_cancel_restore_applies_to_inactive_product() {
    let pool = ledger_pool_v9().await;
    let fixture = fixture(&pool, 3).await;
    sqlx::query("UPDATE products SET is_active=0 WHERE id=?").bind(fixture.product_id).execute(&pool).await.unwrap();
    insert_order_movement(&pool, "inactive-restore", &fixture, "order_cancel_restore", 2, 3, 5).await.unwrap();
    let ledger: (i64,i64,i64) = sqlx::query_as("SELECT quantity_delta,stock_before,stock_after FROM inventory_movements WHERE id='inactive-restore'").fetch_one(&pool).await.unwrap();
    assert_eq!(ledger, (2,3,5));
    assert_eq!(product_stock(&pool, fixture.product_id).await, 5);
}

#[sqlx::test]
async fn inventory_other_movements_and_order_add_remain_rejected_for_inactive_product() {
    let pool = ledger_pool_v9().await;
    let fixture = fixture(&pool, 10).await;
    sqlx::query("UPDATE products SET is_active=0 WHERE id=?").bind(fixture.product_id).execute(&pool).await.unwrap();
    let cases = [
        ("opening_stock", 1_i64, None), ("stock_in", 1, None), ("stock_out", -1, None),
        ("stock_adjustment", 1, None), ("stock_opname", 0, Some(10_i64)), ("sale", -1, None),
        ("order_add", -1, None),
    ];
    for (index, (kind, delta, physical)) in cases.into_iter().enumerate() {
        let result = sqlx::query("INSERT INTO inventory_movements(id,product_id,order_id,order_item_id,quantity_delta,reason,movement_type,stock_before,stock_after,physical_stock) VALUES(?,?,?,?,?,? ,?,?,?,?)")
            .bind(format!("inactive-{index}" )).bind(fixture.product_id)
            .bind(if kind == "order_add" { Some(fixture.order_id) } else { None })
            .bind(if kind == "order_add" { Some(fixture.item_id) } else { None })
            .bind(delta).bind("inactive product test").bind(kind).bind(10_i64).bind(10+delta).bind(physical)
            .execute(&pool).await;
        assert!(result.is_err(), "{kind} must stay blocked for inactive products");
    }
    assert_eq!(movement_count(&pool).await, 0);
    assert_eq!(product_stock(&pool, fixture.product_id).await, 10);
}

#[sqlx::test]
async fn inventory_order_migration_nine_keeps_foreign_key_check_clean() {
    let pool = ledger_pool_v9().await;
    let violations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .fetch_one(&pool).await.unwrap();
    assert_eq!(violations, 0);
}

async fn movement_count(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn product_stock(pool: &SqlitePool, product_id: &str) -> i64 {
    sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(product_id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn insert_order_movement(
    pool: &SqlitePool,
    id: &str,
    fixture: &LedgerFixture,
    movement_type: &str,
    delta: i64,
    before: i64,
    after: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO inventory_movements \
         (id,product_id,order_id,order_item_id,quantity_delta,reason,movement_type,stock_before,stock_after) \
         VALUES (?,?,?,?,?,?,?, ?,?)",
    )
    .bind(id)
    .bind(fixture.product_id)
    .bind(fixture.order_id)
    .bind(fixture.item_id)
    .bind(delta)
    .bind("Order test")
    .bind(movement_type)
    .bind(before)
    .bind(after)
    .execute(pool)
    .await?;
    Ok(())
}

#[sqlx::test]
async fn inventory_order_migration_fresh_database_reaches_version_eight() {
    let pool = ledger_pool().await;
    let version: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    let columns: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('inventory_movements') \
         WHERE name IN ('order_id','order_item_id')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(version, 8);
    assert_eq!(columns, 2);
}

#[sqlx::test]
async fn inventory_order_upgrade_from_two_preserves_all_old_movement_columns_and_stock() {
    let pool = test_pool().await;
    migrate_to(&pool, 2).await;
    create_category(&pool, "legacy-cat", "Legacy").await;
    sqlx::query(
        "INSERT INTO products (id,category_id,name,price,cost,stock) \
         VALUES ('legacy-product','legacy-cat','Produk',10000,5000,10)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO stock_movements (id,product_id,quantity_delta,reason) \
         VALUES ('legacy-v2','legacy-product',1,'disimpan di v2')",
    )
    .execute(&pool)
    .await
    .unwrap();
    migrate_to(&pool, 7).await;

    let old_types = [
        ("old-opening", "opening_stock", 5_i64),
        ("old-in", "stock_in", 2),
        ("old-out", "stock_out", -1),
        ("old-adjust", "stock_adjustment", -2),
        ("old-sale", "sale", -3),
        ("old-opname", "stock_opname", 1),
    ];
    let mut current = product_stock(&pool, "legacy-product").await;
    for (id, movement_type, delta) in old_types {
        let next = current + delta;
        sqlx::query(
            "INSERT INTO inventory_movements \
             (id,product_id,quantity_delta,reason,movement_type,stock_before,stock_after,physical_stock) \
             VALUES (?,?,?,?,?,?,?,?)",
        )
        .bind(id)
        .bind("legacy-product")
        .bind(delta)
        .bind("movement lama")
        .bind(movement_type)
        .bind(current)
        .bind(next)
        .bind(if movement_type == "stock_opname" { Some(next) } else { None })
        .execute(&pool)
        .await
        .unwrap();
        current = next;
    }

    let old_rows: Vec<(String, String, i64, String, String, String, i64, i64, Option<i64>)> =
        sqlx::query_as(
            "SELECT id,product_id,quantity_delta,reason,created_at,movement_type, \
             stock_before,stock_after,physical_stock FROM inventory_movements ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
    let stock_before_rebuild = product_stock(&pool, "legacy-product").await;

    migrate_to(&pool, 8).await;
    let migrated_rows: Vec<(String, String, i64, String, String, String, i64, i64, Option<i64>)> =
        sqlx::query_as(
            "SELECT id,product_id,quantity_delta,reason,created_at,movement_type, \
             stock_before,stock_after,physical_stock FROM inventory_movements ORDER BY id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
    let new_columns_null: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_movements WHERE order_id IS NULL AND order_item_id IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(migrated_rows, old_rows);
    assert_eq!(new_columns_null, old_rows.len() as i64);
    assert_eq!(product_stock(&pool, "legacy-product").await, stock_before_rebuild);
}

#[sqlx::test]
async fn inventory_order_rebuild_preserves_old_indexes_and_triggers_and_adds_order_indexes() {
    let pool = test_pool().await;
    migrate_to(&pool, 7).await;
    let old_names: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE tbl_name='inventory_movements' \
         AND type IN ('index','trigger') AND sql IS NOT NULL ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    migrate_to(&pool, 8).await;
    let new_names = [
        "idx_inventory_movements_order_id",
        "idx_inventory_movements_order_item_id",
        "idx_inventory_movements_order_cancel_restore_once",
    ];
    let after_names: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE tbl_name='inventory_movements' \
         AND type IN ('index','trigger') AND sql IS NOT NULL ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for name in &old_names {
        assert!(after_names.contains(name), "old SQLite object disappeared: {name}");
    }
    for name in new_names {
        assert!(after_names.iter().any(|existing| existing == name), "missing SQLite object {name}");
    }
}

#[sqlx::test]
async fn inventory_order_add_decreases_stock_through_the_ledger_trigger() {
    let pool = ledger_pool().await;
    let fixture = fixture(&pool, 10).await;
    insert_order_movement(&pool, "order-add", &fixture, "order_add", -3, 10, 7)
        .await
        .unwrap();
    let ledger: (i64, i64) = sqlx::query_as(
        "SELECT stock_before,stock_after FROM inventory_movements WHERE id='order-add'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(ledger, (10, 7));
    assert_eq!(product_stock(&pool, fixture.product_id).await, 7);
}

#[sqlx::test]
async fn inventory_order_cancel_restore_increases_stock_and_allows_only_one_restore_per_item() {
    let pool = ledger_pool().await;
    let fixture = fixture(&pool, 7).await;
    insert_order_movement(&pool, "restore-1", &fixture, "order_cancel_restore", 3, 7, 10)
        .await
        .unwrap();
    let duplicate_restore = insert_order_movement(
        &pool,
        "restore-2",
        &fixture,
        "order_cancel_restore",
        1,
        10,
        11,
    )
    .await
    .is_err();

    assert!(duplicate_restore);
    assert_eq!(product_stock(&pool, fixture.product_id).await, 10);
    assert_eq!(movement_count(&pool).await, 1);
}

#[sqlx::test]
async fn inventory_order_movement_requires_both_order_foreign_keys_and_legacy_types_reject_them() {
    let pool = ledger_pool().await;
    let fixture = fixture(&pool, 10).await;
    let missing_order = sqlx::query(
        "INSERT INTO inventory_movements (id,product_id,order_item_id,quantity_delta,reason,movement_type,stock_before,stock_after) \
         VALUES ('missing-order',?,?,-1,'test','order_add',10,9)",
    )
    .bind(fixture.product_id)
    .bind(fixture.item_id)
    .execute(&pool)
    .await
    .is_err();
    let missing_item = sqlx::query(
        "INSERT INTO inventory_movements (id,product_id,order_id,quantity_delta,reason,movement_type,stock_before,stock_after) \
         VALUES ('missing-item',?,?,-1,'test','order_add',10,9)",
    )
    .bind(fixture.product_id)
    .bind(fixture.order_id)
    .execute(&pool)
    .await
    .is_err();
    let restore_without_order = sqlx::query(
        "INSERT INTO inventory_movements (id,product_id,order_item_id,quantity_delta,reason,movement_type,stock_before,stock_after) \
         VALUES ('restore-no-order',?, ?,1,'test','order_cancel_restore',10,11)",
    )
    .bind(fixture.product_id)
    .bind(fixture.item_id)
    .execute(&pool)
    .await
    .is_err();
    let restore_without_item = sqlx::query(
        "INSERT INTO inventory_movements (id,product_id,order_id,quantity_delta,reason,movement_type,stock_before,stock_after) \
         VALUES ('restore-no-item',?, ?,1,'test','order_cancel_restore',10,11)",
    )
    .bind(fixture.product_id)
    .bind(fixture.order_id)
    .execute(&pool)
    .await
    .is_err();
    let legacy_with_order = sqlx::query(
        "INSERT INTO inventory_movements (id,product_id,order_id,quantity_delta,reason,movement_type,stock_before,stock_after) \
         VALUES ('legacy-with-order',?, ?,1,'test','stock_in',10,11)",
    )
    .bind(fixture.product_id)
    .bind(fixture.order_id)
    .execute(&pool)
    .await
    .is_err();

    assert!(missing_order && missing_item && restore_without_order && restore_without_item && legacy_with_order);
    assert_eq!(movement_count(&pool).await, 0);
}

#[sqlx::test]
async fn inventory_order_movement_rejects_delta_with_wrong_sign() {
    let pool = ledger_pool().await;
    let fixture = fixture(&pool, 10).await;
    let positive_add = insert_order_movement(&pool, "positive-add", &fixture, "order_add", 1, 10, 11)
        .await
        .is_err();
    let negative_restore = insert_order_movement(
        &pool,
        "negative-restore",
        &fixture,
        "order_cancel_restore",
        -1,
        10,
        9,
    )
    .await
    .is_err();

    assert!(positive_add && negative_restore);
    assert_eq!(product_stock(&pool, fixture.product_id).await, 10);
    assert_eq!(movement_count(&pool).await, 0);
}

#[sqlx::test]
async fn inventory_order_add_cannot_make_stock_negative_or_write_a_partial_movement() {
    let pool = ledger_pool().await;
    let fixture = fixture(&pool, 2).await;
    let rejected = insert_order_movement(&pool, "negative-stock", &fixture, "order_add", -3, 2, -1)
        .await
        .is_err();

    assert!(rejected);
    assert_eq!(product_stock(&pool, fixture.product_id).await, 2);
    assert_eq!(movement_count(&pool).await, 0);
}

#[sqlx::test]
async fn inventory_order_foreign_keys_are_valid_and_restrict_parent_deletion() {
    let pool = ledger_pool().await;
    let fixture = fixture(&pool, 10).await;
    let invalid_order = sqlx::query(
        "INSERT INTO inventory_movements (id,product_id,order_id,order_item_id,quantity_delta,reason,movement_type,stock_before,stock_after) \
         VALUES ('bad-order',?,'missing-order',?,-1,'test','order_add',10,9)",
    )
    .bind(fixture.product_id)
    .bind(fixture.item_id)
    .execute(&pool)
    .await
    .is_err();
    let invalid_item = sqlx::query(
        "INSERT INTO inventory_movements (id,product_id,order_id,order_item_id,quantity_delta,reason,movement_type,stock_before,stock_after) \
         VALUES ('bad-item',?,?, 'missing-item',-1,'test','order_add',10,9)",
    )
    .bind(fixture.product_id)
    .bind(fixture.order_id)
    .execute(&pool)
    .await
    .is_err();
    insert_order_movement(&pool, "valid-order-add", &fixture, "order_add", -1, 10, 9)
        .await
        .unwrap();
    let order_delete = sqlx::query("DELETE FROM orders WHERE id=?")
        .bind(fixture.order_id)
        .execute(&pool)
        .await
        .is_err();
    let item_delete = sqlx::query("DELETE FROM order_items WHERE id=?")
        .bind(fixture.item_id)
        .execute(&pool)
        .await
        .is_err();

    assert!(invalid_order && invalid_item);
    assert!(order_delete && item_delete);
    assert_eq!(product_stock(&pool, fixture.product_id).await, 9);
    assert_eq!(movement_count(&pool).await, 1);
}

#[sqlx::test]
async fn inventory_order_movements_reject_direct_update_and_delete() {
    let pool = ledger_pool().await;
    let fixture = fixture(&pool, 10).await;
    insert_order_movement(&pool, "order-add", &fixture, "order_add", -1, 10, 9)
        .await
        .unwrap();
    insert_order_movement(
        &pool,
        "order-restore",
        &fixture,
        "order_cancel_restore",
        1,
        9,
        10,
    )
    .await
    .unwrap();
    for id in ["order-add", "order-restore"] {
        assert!(sqlx::query("UPDATE inventory_movements SET reason='changed' WHERE id=?")
            .bind(id)
            .execute(&pool)
            .await
            .is_err());
        assert!(sqlx::query("DELETE FROM inventory_movements WHERE id=?")
            .bind(id)
            .execute(&pool)
            .await
            .is_err());
    }
}

#[sqlx::test]
async fn inventory_order_migration_leaves_foreign_key_check_clean() {
    let pool = ledger_pool().await;
    let violations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(violations, 0);
}

#[sqlx::test]
async fn inventory_order_mixed_movements_keep_ledger_chain_contiguous() {
    let pool = ledger_pool().await;
    let fixture = fixture(&pool, 5).await;
    let operations = [
        ("old-in", "stock_in", 3_i64, 5_i64, 8_i64),
        ("order-add", "order_add", -2, 8, 6),
        ("old-adjust", "stock_adjustment", 1, 6, 7),
        ("old-out", "stock_out", -1, 7, 6),
        ("restore", "order_cancel_restore", 2, 6, 8),
        ("old-sale", "sale", -1, 8, 7),
    ];
    for (id, movement_type, delta, before, after) in operations {
        if movement_type == "order_add" || movement_type == "order_cancel_restore" {
            insert_order_movement(&pool, id, &fixture, movement_type, delta, before, after)
                .await
                .unwrap();
        } else {
            sqlx::query(
                "INSERT INTO inventory_movements \
                 (id,product_id,quantity_delta,reason,movement_type,stock_before,stock_after) \
                 VALUES (?,?,?,'campuran',?,?,?)",
            )
            .bind(id)
            .bind(fixture.product_id)
            .bind(delta)
            .bind(movement_type)
            .bind(before)
            .bind(after)
            .execute(&pool)
            .await
            .unwrap();
        }
    }
    let movements: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT stock_before,stock_after FROM inventory_movements \
         WHERE product_id=? ORDER BY rowid",
    )
    .bind(fixture.product_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let contiguous = movements.windows(2).all(|pair| pair[1].0 == pair[0].1);

    assert!(contiguous);
    assert_eq!(product_stock(&pool, fixture.product_id).await, 7);
    assert_eq!(movements.last().unwrap().1, 7);
}
