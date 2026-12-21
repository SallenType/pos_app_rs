use super::common::{create_category, create_product, migrated_pool};
use crate::{
    error::AppError,
    models::{product::NewProduct, transaction::{NewTransaction, NewTransactionItem}},
    repositories::inventory,
    services,
};

async fn fixture_product(pool: &sqlx::SqlitePool, stock: i64) -> String {
    create_category(pool, "cat-inventory", "Menu").await;
    create_product(pool, "prod-inventory", "cat-inventory", stock).await;
    "prod-inventory".into()
}

async fn record(pool: &sqlx::SqlitePool, id: &str, delta: i64, reason: &str, kind: &str) {
    let mut tx = pool.begin().await.unwrap();
    inventory::record_as(&mut tx, id, delta, reason, kind)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test]
async fn inventory_stock_in_increases_stock_and_writes_correct_ledger_values() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 5).await;

    record(&pool, &id, 4, "barang masuk", "stock_in").await;

    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let movement: (i64, String, i64, i64, String) = sqlx::query_as(
        "SELECT quantity_delta,movement_type,stock_before,stock_after,reason \
         FROM inventory_movements WHERE product_id=?",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(stock, 9);
    assert_eq!(movement, (4, "stock_in".into(), 5, 9, "barang masuk".into()));
}

#[sqlx::test]
async fn inventory_stock_in_rejects_zero_and_negative_delta_without_mutation() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 5).await;
    for (delta, kind) in [(0, "stock_in"), (-6, "stock_in")] {
        let mut tx = pool.begin().await.unwrap();
        assert!(inventory::record_as(&mut tx, &id, delta, "uji", kind)
            .await
            .is_err());
        tx.rollback().await.unwrap();
    }
    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements WHERE product_id=?")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(stock, 5);
    assert_eq!(count, 0);
}

#[sqlx::test]
async fn inventory_stock_in_rejects_missing_inactive_product_and_blank_reason() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 5).await;
    let mut tx = pool.begin().await.unwrap();
    assert!(matches!(
        inventory::record_as(&mut tx, "missing", 1, "uji", "stock_in").await,
        Err(AppError::NotFound(_))
    ));
    tx.rollback().await.unwrap();
    sqlx::query("UPDATE products SET is_active=0 WHERE id=?")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    assert!(matches!(
        inventory::record_as(&mut tx, &id, 1, "uji", "stock_in").await,
        Err(AppError::NotFound(_))
    ));
    tx.rollback().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    assert!(inventory::record_as(&mut tx, &id, 1, "   ", "stock_in")
        .await
        .is_err());
    tx.rollback().await.unwrap();
}

#[sqlx::test]
async fn inventory_stock_out_decreases_stock_and_writes_correct_ledger_values() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 9).await;

    record(&pool, &id, -4, "terjual", "stock_out").await;

    let movement: (i64, String, i64, i64) = sqlx::query_as(
        "SELECT quantity_delta,movement_type,stock_before,stock_after \
         FROM inventory_movements WHERE product_id=?",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(movement, (-4, "stock_out".into(), 9, 5));
}

#[sqlx::test]
async fn inventory_stock_out_rejects_negative_result_without_changes() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 3).await;
    let mut tx = pool.begin().await.unwrap();
    let result = inventory::record_as(&mut tx, &id, -4, "terjual", "stock_out").await;
    assert!(matches!(result, Err(AppError::Validation(_))));
    tx.rollback().await.unwrap();

    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stock, 3);
    assert_eq!(count, 0);
}

#[sqlx::test]
async fn inventory_stock_out_can_reduce_stock_exactly_to_zero() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 6).await;

    record(&pool, &id, -6, "habis", "stock_out").await;

    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stock, 0);
}

#[sqlx::test]
async fn inventory_adjustment_accepts_positive_and_negative_deltas() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 5).await;
    record(&pool, &id, 3, "koreksi tambah", "stock_adjustment").await;
    record(&pool, &id, -2, "koreksi kurang", "stock_adjustment").await;

    let movements: Vec<(i64, String, i64, i64)> = sqlx::query_as(
        "SELECT quantity_delta,movement_type,stock_before,stock_after \
         FROM inventory_movements ORDER BY rowid",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(movements, vec![(3, "stock_adjustment".into(), 5, 8), (-2, "stock_adjustment".into(), 8, 6)]);
}

#[sqlx::test]
async fn inventory_adjustment_rejects_negative_result_and_blank_reason() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 2).await;
    let mut tx = pool.begin().await.unwrap();
    assert!(matches!(
        inventory::record_as(&mut tx, &id, -3, "koreksi", "stock_adjustment").await,
        Err(AppError::Validation(_))
    ));
    tx.rollback().await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    assert!(inventory::record_as(&mut tx, &id, 1, "   ", "stock_adjustment")
        .await
        .is_err());
    tx.rollback().await.unwrap();
}

#[sqlx::test]
async fn inventory_opening_stock_is_recorded_with_zero_before_and_initial_after() {
    let pool = migrated_pool().await;
    let created = services::product::create(
        &pool,
        NewProduct {
            name: "Menu Awal".into(),
            sku: None,
            barcode: None,
            price: 10000,
            cost: Some(5000),
            stock: Some(11),
            low_stock_threshold: Some(4),
            category_id: None,
        },
    )
    .await
    .unwrap();
    let movement: (i64, String, i64, i64) = sqlx::query_as(
        "SELECT quantity_delta,movement_type,stock_before,stock_after \
         FROM inventory_movements WHERE product_id=?",
    )
    .bind(&created.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(created.stock, 11);
    assert_eq!(movement, (11, "opening_stock".into(), 0, 11));
}

#[sqlx::test]
async fn inventory_stock_opname_positive_delta_returns_and_persists_complete_result() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 5).await;

    let result = services::product::stock_opname(&pool, &id, 9, "hitung fisik")
        .await
        .unwrap();
    let movement: (String, i64, String, i64, i64, Option<i64>, String) = sqlx::query_as(
        "SELECT id,quantity_delta,movement_type,stock_before,stock_after,physical_stock,reason \
         FROM inventory_movements WHERE id=?",
    )
    .bind(&result.movement_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(result.product_id, id);
    assert_eq!(result.system_stock_before, 5);
    assert_eq!(result.physical_stock, 9);
    assert_eq!(result.difference, 4);
    assert_eq!(result.reason, "hitung fisik");
    assert_eq!(result.final_stock, 9);
    assert_eq!(movement, (result.movement_id.clone(), 4, "stock_opname".into(), 5, 9, Some(9), "hitung fisik".into()));
}

#[sqlx::test]
async fn inventory_stock_opname_negative_delta_reconciles_stock_downward() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 8).await;

    let result = services::product::stock_opname(&pool, &id, 3, "hitung ulang")
        .await
        .unwrap();

    assert_eq!(result.system_stock_before, 8);
    assert_eq!(result.physical_stock, 3);
    assert_eq!(result.difference, -5);
    assert_eq!(result.final_stock, 3);
}

#[sqlx::test]
async fn inventory_stock_opname_zero_difference_still_records_audit_movement() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 6).await;

    let result = services::product::stock_opname(&pool, &id, 6, "cocok").await.unwrap();
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_movements WHERE id=? AND quantity_delta=0 \
         AND movement_type='stock_opname' AND physical_stock=6",
    )
    .bind(&result.movement_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(result.difference, 0);
    assert_eq!(result.final_stock, 6);
    assert_eq!(count, 1);
}

#[sqlx::test]
async fn inventory_stock_opname_rejects_blank_reason_negative_physical_and_missing_or_inactive_product() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 4).await;
    for reason in ["", "   "] {
        assert!(matches!(
            services::product::stock_opname(&pool, &id, 4, reason).await,
            Err(AppError::Validation(_))
        ));
    }
    assert!(matches!(
        services::product::stock_opname(&pool, &id, -1, "cek").await,
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        services::product::stock_opname(&pool, "missing", 4, "cek").await,
        Err(AppError::NotFound(_))
    ));
    sqlx::query("UPDATE products SET is_active=0 WHERE id=?")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        services::product::stock_opname(&pool, &id, 4, "cek").await,
        Err(AppError::NotFound(_))
    ));
}

#[sqlx::test]
async fn inventory_history_is_newest_first_paginated_and_includes_opname_fields() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 5).await;
    record(&pool, &id, 2, "masuk", "stock_in").await;
    services::product::stock_opname(&pool, &id, 10, "hitung").await.unwrap();
    record(&pool, &id, -1, "keluar", "stock_out").await;

    let newest = inventory::history(&pool, &id, 1, 0).await.unwrap();
    let second_page = inventory::history(&pool, &id, 1, 1).await.unwrap();
    let rest = inventory::history(&pool, &id, 10, 0).await.unwrap();

    assert_eq!(newest[0].movement_type, "stock_out");
    assert_eq!(second_page[0].movement_type, "stock_opname");
    assert_eq!(second_page[0].physical_stock, Some(10));
    assert_eq!(second_page[0].quantity_delta, 3);
    assert_eq!(rest.len(), 3);
}

#[sqlx::test]
async fn inventory_ledger_remains_contiguous_after_mixed_movements() {
    let pool = migrated_pool().await;
    let created = services::product::create(
        &pool,
        NewProduct {
            name: "Menu Campuran".into(),
            sku: None,
            barcode: None,
            price: 15000,
            cost: Some(7000),
            stock: Some(10),
            low_stock_threshold: Some(3),
            category_id: None,
        },
    )
    .await
    .unwrap();
    record(&pool, &created.id, 4, "masuk", "stock_in").await;
    record(&pool, &created.id, -3, "keluar", "stock_out").await;
    record(&pool, &created.id, 2, "koreksi", "stock_adjustment").await;
    services::product::stock_opname(&pool, &created.id, 14, "cek akhir")
        .await
        .unwrap();

    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT stock_before,stock_after FROM inventory_movements \
         WHERE product_id=? ORDER BY rowid",
    )
    .bind(&created.id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let current: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(&created.id)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(rows.first().unwrap().0, 0);
    for pair in rows.windows(2) {
        assert_eq!(pair[1].0, pair[0].1);
    }
    assert_eq!(rows.last().unwrap().1, current);
    assert_eq!(current, 14);
}

#[sqlx::test]
async fn inventory_movements_reject_direct_update_and_delete() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 1).await;
    record(&pool, &id, 1, "masuk", "stock_in").await;

    assert!(sqlx::query("UPDATE inventory_movements SET reason='ubah' WHERE product_id=?")
        .bind(&id)
        .execute(&pool)
        .await
        .is_err());
    assert!(sqlx::query("DELETE FROM inventory_movements WHERE product_id=?")
        .bind(&id)
        .execute(&pool)
        .await
        .is_err());
}

async fn reject_movement_type(pool: &sqlx::SqlitePool, movement_type: &str) {
    let sql = format!(
        "CREATE TRIGGER force_failure_{movement_type} BEFORE INSERT ON inventory_movements \
         WHEN NEW.movement_type='{movement_type}' \
         BEGIN SELECT RAISE(ABORT,'forced test failure'); END"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test]
async fn inventory_stock_in_failure_rolls_back_stock_and_ledger() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 5).await;
    reject_movement_type(&pool, "stock_in").await;
    let mut tx = pool.begin().await.unwrap();
    assert!(inventory::record_as(&mut tx, &id, 3, "paksa gagal", "stock_in")
        .await
        .is_err());
    tx.rollback().await.unwrap();

    assert_stock_and_ledger(&pool, &id, 5, 0).await;
}

#[sqlx::test]
async fn inventory_stock_out_failure_rolls_back_stock_and_ledger() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 5).await;
    reject_movement_type(&pool, "stock_out").await;
    let mut tx = pool.begin().await.unwrap();
    assert!(inventory::record_as(&mut tx, &id, -2, "paksa gagal", "stock_out")
        .await
        .is_err());
    tx.rollback().await.unwrap();

    assert_stock_and_ledger(&pool, &id, 5, 0).await;
}

#[sqlx::test]
async fn inventory_adjustment_failure_rolls_back_stock_and_ledger() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 5).await;
    reject_movement_type(&pool, "stock_adjustment").await;
    let mut tx = pool.begin().await.unwrap();
    assert!(inventory::record_as(&mut tx, &id, 2, "paksa gagal", "stock_adjustment")
        .await
        .is_err());
    tx.rollback().await.unwrap();

    assert_stock_and_ledger(&pool, &id, 5, 0).await;
}

#[sqlx::test]
async fn inventory_opname_failure_rolls_back_stock_and_ledger() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 5).await;
    reject_movement_type(&pool, "stock_opname").await;

    assert!(services::product::stock_opname(&pool, &id, 9, "paksa gagal")
        .await
        .is_err());

    assert_stock_and_ledger(&pool, &id, 5, 0).await;
}

#[sqlx::test]
async fn product_create_opening_stock_failure_rolls_back_product_and_ledger() {
    let pool = migrated_pool().await;
    reject_movement_type(&pool, "opening_stock").await;
    let result = services::product::create(
        &pool,
        NewProduct {
            name: "Gagal atomik".into(),
            sku: Some("ROLLBACK-OPEN".into()),
            barcode: None,
            price: 10000,
            cost: Some(5000),
            stock: Some(7),
            low_stock_threshold: Some(2),
            category_id: None,
        },
    )
    .await;

    assert!(result.is_err());
    let products: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM products WHERE sku='ROLLBACK-OPEN'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let movements: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(products, 0);
    assert_eq!(movements, 0);
}

async fn assert_stock_and_ledger(
    pool: &sqlx::SqlitePool,
    id: &str,
    expected_stock: i64,
    expected_count: i64,
) {
    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements WHERE product_id=?")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(stock, expected_stock);
    assert_eq!(count, expected_count);
}

#[sqlx::test]
async fn inventory_low_stock_includes_threshold_and_below_excludes_above_and_inactive_with_category_paging() {
    let pool = migrated_pool().await;
    create_category(&pool, "cat-low-a", "Kategori A").await;
    create_category(&pool, "cat-low-b", "Kategori B").await;
    for (id, category_id, name, stock, threshold, active) in [
        ("low-below", "cat-low-a", "Di bawah", 2, 3, 1),
        ("low-equal", "cat-low-a", "Sama", 3, 3, 1),
        ("low-above", "cat-low-a", "Di atas", 4, 3, 1),
        ("low-inactive", "cat-low-a", "Nonaktif", 1, 3, 0),
        ("low-other", "cat-low-b", "Kategori lain", 0, 5, 1),
    ] {
        sqlx::query(
            "INSERT INTO products(id,category_id,name,sku,price,cost,stock,low_stock_threshold,is_active) \
             VALUES(?,?,?, ?,1000,500,?,?,?)",
        )
        .bind(id)
        .bind(category_id)
        .bind(name)
        .bind(format!("SKU-{id}"))
        .bind(stock)
        .bind(threshold)
        .bind(active)
        .execute(&pool)
        .await
        .unwrap();
    }

    let first = services::product::page(
        &pool,
        None,
        Some("cat-low-a".into()),
        Some(true),
        1,
        1,
        "stock".into(),
        true,
        true,
    )
    .await
    .unwrap();
    let second = services::product::page(
        &pool,
        None,
        Some("cat-low-a".into()),
        Some(true),
        2,
        1,
        "stock".into(),
        true,
        true,
    )
    .await
    .unwrap();
    let low_stock = inventory::low_stock(&pool, 20, 0).await.unwrap();

    assert_eq!(first.total, 2);
    assert_eq!(first.items[0].id, "low-below");
    assert_eq!(second.items[0].id, "low-equal");
    assert!(!low_stock.iter().any(|item| item.id == "low-above"));
    assert!(!low_stock.iter().any(|item| item.id == "low-inactive"));
    assert!(low_stock.iter().any(|item| item.id == "low-equal"));
}

#[sqlx::test]
async fn inventory_low_stock_query_without_status_excludes_inactive_products() {
    let pool = migrated_pool().await;
    create_category(&pool, "cat-low", "Kategori").await;
    sqlx::query(
        "INSERT INTO products(id,category_id,name,sku,price,cost,stock,low_stock_threshold,is_active) \
         VALUES('low-inactive','cat-low','Nonaktif','SKU-low-inactive',1000,500,1,3,0)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let result = services::product::page(
        &pool,
        None,
        None,
        None,
        1,
        20,
        "stock".into(),
        true,
        true,
    )
    .await
    .unwrap();

    assert_eq!(result.total, 0);
}

#[sqlx::test]
async fn inventory_low_stock_query_explicit_inactive_status_returns_inactive_products() {
    let pool = migrated_pool().await;
    create_category(&pool, "cat-low", "Kategori").await;
    sqlx::query(
        "INSERT INTO products(id,category_id,name,sku,price,cost,stock,low_stock_threshold,is_active) \
         VALUES('low-inactive','cat-low','Nonaktif','SKU-low-inactive',1000,500,1,3,0)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let result = services::product::page(
        &pool,
        None,
        None,
        Some(false),
        1,
        20,
        "stock".into(),
        true,
        true,
    )
    .await
    .unwrap();

    assert_eq!(result.total, 1);
    assert_eq!(result.items[0].id, "low-inactive");
}

#[sqlx::test]
async fn inventory_non_low_stock_query_without_status_still_returns_active_and_inactive() {
    let pool = migrated_pool().await;
    create_category(&pool, "cat-status", "Kategori").await;
    for (id, name, active) in [
        ("status-active", "Aktif", 1),
        ("status-inactive", "Nonaktif", 0),
    ] {
        sqlx::query(
            "INSERT INTO products(id,category_id,name,sku,price,cost,stock,low_stock_threshold,is_active) \
             VALUES(?,?,?, ?,1000,500,1,3,?)",
        )
        .bind(id)
        .bind("cat-status")
        .bind(name)
        .bind(format!("SKU-{id}"))
        .bind(active)
        .execute(&pool)
        .await
        .unwrap();
    }

    let result = services::product::page(
        &pool,
        None,
        None,
        None,
        1,
        20,
        "name".into(),
        true,
        false,
    )
    .await
    .unwrap();

    assert_eq!(result.total, 2);
}

#[sqlx::test]
async fn inventory_get_product_stock_returns_current_stock_and_threshold() {
    let pool = migrated_pool().await;
    let id = fixture_product(&pool, 7).await;
    sqlx::query("UPDATE products SET low_stock_threshold=4 WHERE id=?")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();

    let (stock, threshold) = services::product::stock(&pool, &id).await.unwrap();

    assert_eq!((stock, threshold), (7, 4));
}

async fn concurrent_stock_product(pool: &sqlx::SqlitePool) -> String {
    services::product::create(
        pool,
        NewProduct {
            name: "Menu konkurensi".into(),
            sku: None,
            barcode: None,
            price: 1000,
            cost: Some(500),
            stock: Some(100),
            low_stock_threshold: Some(5),
            category_id: None,
        },
    )
    .await
    .unwrap()
    .id
}

async fn assert_concurrent_ledger_chain(pool: &sqlx::SqlitePool, product_id: &str) {
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT stock_before,stock_after FROM inventory_movements \
         WHERE product_id=? ORDER BY rowid",
    )
    .bind(product_id)
    .fetch_all(pool)
    .await
    .unwrap();
    let current: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(product_id)
        .fetch_one(pool)
        .await
        .unwrap();
    for pair in rows.windows(2) {
        assert_eq!(pair[1].0, pair[0].1);
        assert!(pair[1].0 >= 0 && pair[1].1 >= 0);
    }
    assert_eq!(rows.last().unwrap().1, current);
}

#[sqlx::test]
async fn stock_out_and_checkout_race_is_serialized_for_twenty_rounds() {
    let (pool, path) = super::transaction::concurrent_pool().await;
    let product_id = concurrent_stock_product(&pool).await;
    for _round in 0..20 {
        let stock_pool = pool.clone();
        let stock_id = product_id.clone();
        let sale_pool = pool.clone();
        let sale_id = product_id.clone();
        let stock_out = sqlx::__rt::spawn(async move {
            crate::commands::products::adjust_stock_inner(
                &stock_pool,
                &stock_id,
                -1,
                "keluar bersamaan".into(),
                "stock_out",
            )
            .await
        });
        let checkout = sqlx::__rt::spawn(async move {
            services::transaction::create(
                &sale_pool,
                NewTransaction {
                    items: vec![NewTransactionItem {
                        product_id: sale_id,
                        qty: 1,
                    }],
                    discount: 0,
                    paid: 1000,
                    payment_method: "cash".into(),
                },
            )
            .await
        });
        stock_out.await.unwrap();
        checkout.await.unwrap();
    }

    assert_concurrent_ledger_chain(&pool, &product_id).await;
    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(&product_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stock, 60);
    super::transaction::remove_database(pool, &path).await;
}

#[sqlx::test]
async fn stock_in_and_opname_race_is_serialized_for_twenty_rounds() {
    let (pool, path) = super::transaction::concurrent_pool().await;
    let product_id = concurrent_stock_product(&pool).await;
    for _round in 0..20 {
        let physical_stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
            .bind(&product_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        let stock_pool = pool.clone();
        let stock_id = product_id.clone();
        let count_pool = pool.clone();
        let count_id = product_id.clone();
        let stock_in = sqlx::__rt::spawn(async move {
            crate::commands::products::adjust_stock_inner(
                &stock_pool,
                &stock_id,
                1,
                "masuk bersamaan".into(),
                "stock_in",
            )
            .await
        });
        let opname = sqlx::__rt::spawn(async move {
            services::product::stock_opname(
                &count_pool,
                &count_id,
                physical_stock,
                "opname bersamaan",
            )
            .await
        });
        stock_in.await.unwrap();
        opname.await.unwrap();
    }

    assert_concurrent_ledger_chain(&pool, &product_id).await;
    super::transaction::remove_database(pool, &path).await;
}

#[sqlx::test]
async fn adjustment_and_checkout_race_is_serialized_for_twenty_rounds() {
    let (pool, path) = super::transaction::concurrent_pool().await;
    let product_id = concurrent_stock_product(&pool).await;
    for _round in 0..20 {
        let adjustment_pool = pool.clone();
        let adjustment_id = product_id.clone();
        let sale_pool = pool.clone();
        let sale_id = product_id.clone();
        let adjustment = sqlx::__rt::spawn(async move {
            crate::commands::products::adjust_stock_inner(
                &adjustment_pool,
                &adjustment_id,
                1,
                "koreksi bersamaan".into(),
                "stock_adjustment",
            )
            .await
        });
        let checkout = sqlx::__rt::spawn(async move {
            services::transaction::create(
                &sale_pool,
                NewTransaction {
                    items: vec![NewTransactionItem {
                        product_id: sale_id,
                        qty: 1,
                    }],
                    discount: 0,
                    paid: 1000,
                    payment_method: "cash".into(),
                },
            )
            .await
        });
        adjustment.await.unwrap();
        checkout.await.unwrap();
    }

    assert_concurrent_ledger_chain(&pool, &product_id).await;
    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(&product_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stock, 100);
    super::transaction::remove_database(pool, &path).await;
}
