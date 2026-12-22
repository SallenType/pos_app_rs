use sqlx::{SqlitePool, sqlite::SqlitePoolOptions};

pub async fn test_pool() -> SqlitePool {
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("in-memory SQLite pool should open")
}

pub async fn migrate_to(pool: &SqlitePool, version: i64) {
    sqlx::migrate!("./migrations")
        .run_to(version, pool)
        .await
        .expect("SQLite migrations should apply through requested version");
}

pub async fn migrated_pool() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 11).await;
    pool
}

pub async fn create_category(pool: &SqlitePool, id: &str, name: &str) {
    sqlx::query("INSERT INTO categories (id, name) VALUES (?, ?)")
        .bind(id)
        .bind(name)
        .execute(pool)
        .await
        .expect("category fixture should insert");
}

pub async fn create_product(pool: &SqlitePool, id: &str, category_id: &str, stock: i64) {
    sqlx::query(
        "INSERT INTO products (id, category_id, name, sku, price, cost, stock) \
         VALUES (?, ?, 'Nasi Goreng', ?, 25000, 12000, ?)",
    )
    .bind(id)
    .bind(category_id)
    .bind(format!("SKU-{id}"))
    .bind(stock)
    .execute(pool)
    .await
    .expect("product fixture should insert");
}
