use super::common::{create_product, migrated_pool};
use crate::{
    error::AppError,
    models::category::{NewCategory, UpdateCategory},
    services::category,
};

#[sqlx::test]
async fn category_create_stores_fields_and_defaults_to_active() {
    let pool = migrated_pool().await;
    let created = category::create(&pool, NewCategory { name: "Makanan".into() })
        .await
        .unwrap();

    assert_eq!(created.name, "Makanan");
    assert!(created.is_active);
    assert!(!created.id.is_empty());
}

#[sqlx::test]
async fn category_create_sets_nonempty_valid_updated_at() {
    let pool = migrated_pool().await;
    let created = category::create(&pool, NewCategory { name: "Minuman".into() })
        .await
        .unwrap();
    let parsed: Option<String> = sqlx::query_scalar(
        "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', ?)",
    )
    .bind(&created.updated_at)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert!(!created.updated_at.is_empty());
    assert_eq!(parsed.as_deref(), Some(created.updated_at.as_str()));
}

#[sqlx::test]
async fn category_create_rejects_blank_and_duplicate_names() {
    let pool = migrated_pool().await;
    let blank = category::create(&pool, NewCategory { name: "   ".into() }).await;
    assert!(matches!(blank, Err(AppError::Validation(_))));

    category::create(&pool, NewCategory { name: "Makanan".into() })
        .await
        .unwrap();
    let duplicate = category::create(&pool, NewCategory { name: "Makanan".into() }).await;
    assert!(duplicate.is_err());
}

#[sqlx::test]
async fn category_detail_returns_existing_and_not_found_for_missing_id() {
    let pool = migrated_pool().await;
    let created = category::create(&pool, NewCategory { name: "Makanan".into() })
        .await
        .unwrap();

    assert_eq!(category::get(&pool, &created.id).await.unwrap().name, "Makanan");
    assert!(matches!(category::get(&pool, "missing").await, Err(AppError::NotFound(_))));
}

#[sqlx::test]
async fn category_update_changes_name_and_updated_at() {
    let pool = migrated_pool().await;
    let created = category::create(&pool, NewCategory { name: "Lama".into() })
        .await
        .unwrap();
    sqlx::query("UPDATE categories SET updated_at='2000-01-01T00:00:00.000Z' WHERE id=?")
        .bind(&created.id)
        .execute(&pool)
        .await
        .unwrap();

    let updated = category::update(
        &pool,
        &created.id,
        UpdateCategory { name: "Baru".into() },
    )
    .await
    .unwrap();

    assert_eq!(updated.name, "Baru");
    assert!(updated.updated_at.as_str() > "2000-01-01T00:00:00.000Z");
}

#[sqlx::test]
async fn category_soft_delete_deactivates_and_hides_from_active_list() {
    let pool = migrated_pool().await;
    let created = category::create(&pool, NewCategory { name: "Lama".into() })
        .await
        .unwrap();
    sqlx::query("UPDATE categories SET updated_at='2000-01-01T00:00:00.000Z' WHERE id=?")
        .bind(&created.id)
        .execute(&pool)
        .await
        .unwrap();

    category::delete(&pool, &created.id).await.unwrap();
    let deleted = category::get(&pool, &created.id).await.unwrap();
    let active = category::list(&pool, false).await.unwrap();

    assert!(!deleted.is_active);
    assert!(deleted.updated_at.as_str() > "2000-01-01T00:00:00.000Z");
    assert!(!active.iter().any(|item| item.id == created.id));
}

#[sqlx::test]
async fn category_delete_rejects_category_used_by_active_product_in_indonesian() {
    let pool = migrated_pool().await;
    super::common::create_category(&pool, "cat-used", "Dipakai").await;
    create_product(&pool, "prod-active", "cat-used", 2).await;

    let result = category::delete(&pool, "cat-used").await;

    match result {
        Err(AppError::Validation(message)) => assert!(message.contains("Kategori masih digunakan")),
        other => panic!("expected Indonesian validation error, got {other:?}"),
    }
}

#[sqlx::test]
async fn category_delete_also_rejects_category_used_by_inactive_product() {
    let pool = migrated_pool().await;
    super::common::create_category(&pool, "cat-used", "Dipakai").await;
    create_product(&pool, "prod-inactive", "cat-used", 2).await;
    sqlx::query("UPDATE products SET is_active=0 WHERE id='prod-inactive'")
        .execute(&pool)
        .await
        .unwrap();

    assert!(matches!(category::delete(&pool, "cat-used").await, Err(AppError::Validation(_))));
}

#[sqlx::test]
async fn category_filter_returns_active_inactive_and_all() {
    let pool = migrated_pool().await;
    super::common::create_category(&pool, "cat-active", "Aktif").await;
    super::common::create_category(&pool, "cat-inactive", "Nonaktif").await;
    sqlx::query("UPDATE categories SET is_active=0 WHERE id='cat-inactive'")
        .execute(&pool)
        .await
        .unwrap();

    let active = category::page(&pool, None, Some(true), 1, 20, "name".into(), true).await.unwrap();
    let inactive = category::page(&pool, None, Some(false), 1, 20, "name".into(), true).await.unwrap();
    let all = category::page(&pool, None, None, 1, 20, "name".into(), true).await.unwrap();

    assert_eq!(active.total, 1);
    assert_eq!(inactive.total, 1);
    assert_eq!(all.total, 2);
}

#[sqlx::test]
async fn category_search_matches_partial_names_without_case_sensitivity() {
    let pool = migrated_pool().await;
    super::common::create_category(&pool, "cat-search", "Cafe Nusantara").await;

    let result = category::page(&pool, Some("CAFE nus".into()), None, 1, 20, "name".into(), true)
        .await
        .unwrap();

    assert_eq!(result.total, 1);
    assert_eq!(result.items[0].name, "Cafe Nusantara");
}

#[sqlx::test]
async fn category_sort_allows_name_and_created_at_and_safely_ignores_other_columns() {
    let pool = migrated_pool().await;
    super::common::create_category(&pool, "cat-a", "Alpha").await;
    super::common::create_category(&pool, "cat-z", "Zulu").await;

    let asc = category::page(&pool, None, None, 1, 20, "name".into(), true).await.unwrap();
    let desc = category::page(&pool, None, None, 1, 20, "name".into(), false).await.unwrap();
    category::page(&pool, None, None, 1, 20, "created_at".into(), true)
        .await
        .unwrap();
    let unsafe_sort = category::page(
        &pool,
        None,
        None,
        1,
        20,
        "name; DROP TABLE categories".into(),
        true,
    )
    .await
    .unwrap();
    let table_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='categories'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(asc.items[0].name, "Alpha");
    assert_eq!(desc.items[0].name, "Zulu");
    assert_eq!(unsafe_sort.items[0].name, "Alpha");
    assert_eq!(table_count, 1);
}

#[sqlx::test]
async fn category_pagination_handles_edges_and_rejects_invalid_limits() {
    let pool = migrated_pool().await;
    for (id, name) in [("cat-1", "Alpha"), ("cat-2", "Bravo"), ("cat-3", "Charlie")] {
        super::common::create_category(&pool, id, name).await;
    }

    let first = category::page(&pool, None, None, 1, 2, "name".into(), true).await.unwrap();
    let last = category::page(&pool, None, None, 2, 2, "name".into(), true).await.unwrap();
    let beyond = category::page(&pool, None, None, 3, 2, "name".into(), true).await.unwrap();

    assert_eq!(first.items.len(), 2);
    assert_eq!(last.items[0].name, "Charlie");
    assert!(beyond.items.is_empty());
    for invalid_limit in [0, -1, 201, i64::MAX] {
        assert!(matches!(
            category::page(&pool, None, None, 1, invalid_limit, "name".into(), true).await,
            Err(AppError::Validation(_))
        ));
    }
}
