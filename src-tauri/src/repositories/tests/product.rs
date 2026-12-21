use super::common::{create_category, migrated_pool};
use crate::{
    error::AppError,
    models::product::{NewProduct, UpdateProduct},
    repositories::{inventory, product},
    services,
};

fn new_product(name: &str) -> NewProduct {
    NewProduct {
        name: name.into(),
        sku: None,
        barcode: None,
        price: 25000,
        cost: Some(12000),
        stock: Some(0),
        low_stock_threshold: Some(5),
        category_id: None,
    }
}

#[sqlx::test]
async fn product_create_stores_all_fields_and_records_opening_stock() {
    let pool = migrated_pool().await;
    create_category(&pool, "cat-1", "Makanan").await;
    let mut input = new_product("Nasi Goreng");
    input.sku = Some("NASI-01".into());
    input.barcode = Some("8990001".into());
    input.stock = Some(8);
    input.category_id = Some("cat-1".into());
    input.low_stock_threshold = Some(3);

    let created = services::product::create(&pool, input).await.unwrap();
    let movement: (i64, String, i64, i64) = sqlx::query_as(
        "SELECT quantity_delta, movement_type, stock_before, stock_after \
         FROM inventory_movements WHERE product_id=?",
    )
    .bind(&created.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(created.name, "Nasi Goreng");
    assert_eq!(created.sku.as_deref(), Some("NASI-01"));
    assert_eq!(created.barcode.as_deref(), Some("8990001"));
    assert_eq!(created.price, 25000);
    assert_eq!(created.cost, 12000);
    assert_eq!(created.stock, 8);
    assert_eq!(created.low_stock_threshold, 3);
    assert!(created.is_active);
    assert_eq!(movement, (8, "opening_stock".into(), 0, 8));
}

#[sqlx::test]
async fn product_detail_returns_existing_and_not_found_for_missing_id() {
    let pool = migrated_pool().await;
    let created = services::product::create(&pool, new_product("Roti Bakar"))
        .await
        .unwrap();
    let found = product::get(&pool, &created.id).await.unwrap().unwrap();
    let missing = product::get(&pool, "missing").await.unwrap();

    assert_eq!(found.id, created.id);
    assert!(missing.is_none());
}

#[sqlx::test]
async fn product_update_changes_fields_and_updated_at() {
    let pool = migrated_pool().await;
    let created = services::product::create(&pool, new_product("Lama"))
        .await
        .unwrap();
    sqlx::query("UPDATE products SET updated_at='2000-01-01T00:00:00.000Z' WHERE id=?")
        .bind(&created.id)
        .execute(&pool)
        .await
        .unwrap();
    let input = UpdateProduct {
        name: "Baru".into(),
        sku: Some("BARU-1".into()),
        barcode: Some("12345".into()),
        price: 30000,
        cost: 15000,
        category_id: None,
        low_stock_threshold: 7,
    };

    let updated = services::product::update(&pool, &created.id, input)
        .await
        .unwrap();

    assert_eq!(updated.name, "Baru");
    assert_eq!(updated.sku.as_deref(), Some("BARU-1"));
    assert_eq!(updated.price, 30000);
    assert!(updated.updated_at.as_str() > "2000-01-01T00:00:00.000Z");
}

#[sqlx::test]
async fn product_soft_delete_hides_product_and_preserves_movement_history() {
    let pool = migrated_pool().await;
    let mut input = new_product("Paket");
    input.stock = Some(4);
    let created = services::product::create(&pool, input).await.unwrap();

    let mut tx = pool.begin().await.unwrap();
    assert!(product::soft_delete(&mut tx, &created.id).await.unwrap());
    tx.commit().await.unwrap();
    let active = services::product::page(
        &pool,
        None,
        None,
        Some(true),
        1,
        20,
        "name".into(),
        true,
        false,
    )
    .await
    .unwrap();
    let movements = inventory::history(&pool, &created.id, 20, 0).await.unwrap();

    assert!(!active.items.iter().any(|item| item.id == created.id));
    assert_eq!(movements.len(), 1);
    assert_eq!(movements[0].movement_type, "opening_stock");
}

#[sqlx::test]
async fn product_create_rejects_duplicate_sku() {
    let pool = migrated_pool().await;
    let mut first = new_product("Satu");
    first.sku = Some("SAMA".into());
    services::product::create(&pool, first).await.unwrap();
    let mut duplicate = new_product("Dua");
    duplicate.sku = Some("SAMA".into());

    assert!(services::product::create(&pool, duplicate).await.is_err());
}

#[sqlx::test]
async fn product_create_rejects_duplicate_barcode() {
    let pool = migrated_pool().await;
    let mut first = new_product("Satu");
    first.barcode = Some("899001".into());
    services::product::create(&pool, first).await.unwrap();
    let mut duplicate = new_product("Dua");
    duplicate.barcode = Some("899001".into());

    assert!(services::product::create(&pool, duplicate).await.is_err());
}

#[sqlx::test]
async fn product_create_allows_multiple_null_skus_and_barcodes() {
    let pool = migrated_pool().await;

    services::product::create(&pool, new_product("Satu"))
        .await
        .unwrap();
    services::product::create(&pool, new_product("Dua"))
        .await
        .unwrap();

    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM products WHERE sku IS NULL AND barcode IS NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 2);
}

#[sqlx::test]
async fn product_create_rejects_inactive_category() {
    let pool = migrated_pool().await;
    create_category(&pool, "cat-off", "Tutup").await;
    sqlx::query("UPDATE categories SET is_active=0 WHERE id='cat-off'")
        .execute(&pool)
        .await
        .unwrap();
    let mut input = new_product("Menu Baru");
    input.category_id = Some("cat-off".into());

    assert!(matches!(
        services::product::create(&pool, input).await,
        Err(AppError::Validation(_))
    ));
}

#[sqlx::test]
async fn product_update_rejects_inactive_category() {
    let pool = migrated_pool().await;
    create_category(&pool, "cat-on", "Aktif").await;
    create_category(&pool, "cat-off", "Tutup").await;
    let mut initial = new_product("Menu");
    initial.category_id = Some("cat-on".into());
    let created = services::product::create(&pool, initial).await.unwrap();
    sqlx::query("UPDATE categories SET is_active=0 WHERE id='cat-off'")
        .execute(&pool)
        .await
        .unwrap();
    let input = UpdateProduct {
        name: "Menu".into(),
        sku: None,
        barcode: None,
        price: 25000,
        cost: 12000,
        category_id: Some("cat-off".into()),
        low_stock_threshold: 5,
    };

    assert!(matches!(
        services::product::update(&pool, &created.id, input).await,
        Err(AppError::Db(_))
    ));
}

#[sqlx::test]
async fn product_page_filters_category_and_active_status() {
    let pool = migrated_pool().await;
    create_category(&pool, "cat-a", "A").await;
    create_category(&pool, "cat-b", "B").await;
    let mut a = new_product("Alpha");
    a.category_id = Some("cat-a".into());
    let product_a = services::product::create(&pool, a).await.unwrap();
    let mut b = new_product("Bravo");
    b.category_id = Some("cat-b".into());
    services::product::create(&pool, b).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    product::soft_delete(&mut tx, &product_a.id).await.unwrap();
    tx.commit().await.unwrap();

    let category_b = services::product::page(
        &pool,
        None,
        Some("cat-b".into()),
        None,
        1,
        20,
        "name".into(),
        true,
        false,
    )
    .await
    .unwrap();
    let active = services::product::page(
        &pool,
        None,
        None,
        Some(true),
        1,
        20,
        "name".into(),
        true,
        false,
    )
    .await
    .unwrap();
    let inactive = services::product::page(
        &pool,
        None,
        None,
        Some(false),
        1,
        20,
        "name".into(),
        true,
        false,
    )
    .await
    .unwrap();

    assert_eq!(category_b.total, 1);
    assert_eq!(active.total, 1);
    assert_eq!(inactive.total, 1);
}

#[sqlx::test]
async fn product_search_matches_name_sku_and_barcode() {
    let pool = migrated_pool().await;
    let mut input = new_product("Spesial Ayam");
    input.sku = Some("AYAM-77".into());
    input.barcode = Some("899777".into());
    services::product::create(&pool, input).await.unwrap();

    for query in ["spesial", "AYAM-77", "899777"] {
        let result = services::product::page(
            &pool,
            Some(query.into()),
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
        assert_eq!(result.total, 1, "search query: {query}");
    }
}

#[sqlx::test]
async fn product_sort_and_pagination_handle_allowed_unsafe_and_boundary_inputs() {
    let pool = migrated_pool().await;
    for name in ["Alpha", "Bravo", "Charlie"] {
        services::product::create(&pool, new_product(name))
            .await
            .unwrap();
    }
    sqlx::query("UPDATE products SET price=100 WHERE name='Alpha'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE products SET price=200 WHERE name='Bravo'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE products SET price=300 WHERE name='Charlie'")
        .execute(&pool)
        .await
        .unwrap();
    let asc = services::product::page(
        &pool,
        None,
        None,
        None,
        1,
        2,
        "name".into(),
        true,
        false,
    )
    .await
    .unwrap();
    let desc = services::product::page(
        &pool,
        None,
        None,
        None,
        1,
        2,
        "price".into(),
        false,
        false,
    )
    .await
    .unwrap();
    let safe_fallback = services::product::page(
        &pool,
        None,
        None,
        None,
        1,
        2,
        "name; DROP TABLE products".into(),
        true,
        false,
    )
    .await
    .unwrap();
    let last = services::product::page(
        &pool,
        None,
        None,
        None,
        2,
        2,
        "name".into(),
        true,
        false,
    )
    .await
    .unwrap();
    let beyond = services::product::page(
        &pool,
        None,
        None,
        None,
        3,
        2,
        "name".into(),
        true,
        false,
    )
    .await
    .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM products")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(asc.items[0].name, "Alpha");
    assert_eq!(desc.items[0].price, 300);
    assert_eq!(safe_fallback.items[0].name, "Alpha");
    assert_eq!(last.items[0].name, "Charlie");
    assert!(beyond.items.is_empty());
    assert_eq!(count, 3);
    for invalid_limit in [0, -1, 201, i64::MAX] {
        assert!(matches!(
            services::product::page(
                &pool,
                None,
                None,
                None,
                1,
                invalid_limit,
                "name".into(),
                true,
                false,
            )
            .await,
            Err(AppError::Validation(_))
        ));
    }
}

#[sqlx::test]
async fn product_create_rejects_blank_name() {
    let pool = migrated_pool().await;
    assert!(matches!(
        services::product::create(&pool, new_product("   ")).await,
        Err(AppError::Validation(_))
    ));
}

#[sqlx::test]
async fn product_create_rejects_negative_price() {
    let pool = migrated_pool().await;
    let mut input = new_product("Menu");
    input.price = -1;
    assert!(matches!(
        services::product::create(&pool, input).await,
        Err(AppError::Validation(_))
    ));
}

#[sqlx::test]
async fn product_create_rejects_negative_cost() {
    let pool = migrated_pool().await;
    let mut input = new_product("Menu");
    input.cost = Some(-1);
    assert!(matches!(
        services::product::create(&pool, input).await,
        Err(AppError::Validation(_))
    ));
}

#[sqlx::test]
async fn product_create_rejects_negative_stock() {
    let pool = migrated_pool().await;
    let mut input = new_product("Menu");
    input.stock = Some(-1);
    assert!(matches!(
        services::product::create(&pool, input).await,
        Err(AppError::Validation(_))
    ));
}

#[sqlx::test]
async fn product_create_rejects_negative_low_stock_threshold() {
    let pool = migrated_pool().await;
    let mut input = new_product("Menu");
    input.low_stock_threshold = Some(-1);
    assert!(matches!(
        services::product::create(&pool, input).await,
        Err(AppError::Validation(_))
    ));
}
