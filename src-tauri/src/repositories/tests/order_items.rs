use super::common::{migrate_to, test_pool};
use crate::{
    error::AppError,
    models::{order::{NewOrder, OrderType}, transaction::{NewTransaction, NewTransactionItem}},
    services::{order, transaction},
};
use sqlx::{SqlitePool, sqlite::{SqliteConnectOptions, SqlitePoolOptions}};
use std::{path::PathBuf, time::Duration};

const DAY: &str = "20261221";
const T0: &str = "2026-12-21T10:00:00.000Z";
const T1: &str = "2026-12-21T10:01:00.000Z";

async fn pool() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 8).await;
    pool
}

async fn order_id(pool: &SqlitePool, status: &str, closed_at: Option<&str>) -> String {
    let created = order::create(pool, NewOrder {
        order_type: OrderType::Takeaway, dining_table_id: None, customer_name: None,
    }, DAY, T0).await.unwrap();
    sqlx::query("UPDATE orders SET status=?,closed_at=? WHERE id=?")
        .bind(status).bind(closed_at).bind(&created.order.id).execute(pool).await.unwrap();
    created.order.id
}

async fn product(pool: &SqlitePool, id: &str, stock: i64, price: i64) {
    sqlx::query("INSERT INTO categories(id,name) VALUES('cat','Food')").execute(pool).await.unwrap();
    sqlx::query("INSERT INTO products(id,category_id,name,sku,price,cost,stock) VALUES(?, 'cat','Nasi Goreng',?, ?,0,?)")
        .bind(id).bind(format!("SKU-{id}")).bind(price).bind(stock).execute(pool).await.unwrap();
}

async fn add(pool: &SqlitePool, order_id: &str, product_id: &str, qty: i64, notes: Option<&str>, time: &str) -> Result<crate::models::order::OrderDetail, AppError> {
    order::add_item(pool, order_id, product_id, qty, notes.map(str::to_owned), time).await
}

async fn concurrent_pool() -> (SqlitePool, PathBuf) {
    let path = std::env::temp_dir().join(format!("pos-order-items-{}.sqlite", uuid::Uuid::new_v4()));
    let options = SqliteConnectOptions::new().filename(&path).create_if_missing(true)
        .foreign_keys(true).busy_timeout(Duration::from_secs(10));
    let pool = SqlitePoolOptions::new().max_connections(12).connect_with(options).await.unwrap();
    migrate_to(&pool, 11).await;
    (pool, path)
}

async fn assert_ledger(pool: &SqlitePool, id: &str) {
    let rows: Vec<(i64, i64)> = sqlx::query_as("SELECT stock_before,stock_after FROM inventory_movements WHERE product_id=? ORDER BY rowid")
        .bind(id).fetch_all(pool).await.unwrap();
    for pair in rows.windows(2) { assert_eq!(pair[1].0, pair[0].1); }
    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?").bind(id).fetch_one(pool).await.unwrap();
    if let Some(last) = rows.last() { assert_eq!(stock, last.1); }
    assert!(rows.iter().all(|(before, after)| *before >= 0 && *after >= 0));
}

async fn remove(pool: SqlitePool, path: PathBuf) {
    pool.close().await;
    let _ = std::fs::remove_file(path);
}

#[sqlx::test]
async fn order_item_add_snapshots_product_writes_pending_history_and_updates_subtotal() {
    let pool = pool().await;
    product(&pool, "p1", 5, 25000).await;
    let oid = order_id(&pool, "pending", None).await;
    let before: String = sqlx::query_scalar("SELECT updated_at FROM orders WHERE id=?").bind(&oid).fetch_one(&pool).await.unwrap();
    let detail = add(&pool, &oid, "p1", 2, Some("  tanpa bawang  "), T1).await.unwrap();
    let item = detail.items.first().unwrap();
    assert_eq!((&*item.product_name, item.unit_price, item.qty, item.line_total), ("Nasi Goreng", 25000, 2, 50000));
    assert_eq!(item.notes.as_deref(), Some("tanpa bawang"));
    assert_eq!(item.status.as_str(), "pending");
    assert_eq!(detail.order.subtotal, 50000);
    assert!(detail.order.updated_at > before);
    let history: (Option<String>, String) = sqlx::query_as("SELECT from_status,to_status FROM order_item_status_history WHERE order_item_id=?").bind(&item.id).fetch_one(&pool).await.unwrap();
    assert_eq!(history, (None, "pending".into()));
}

#[sqlx::test]
async fn order_item_add_ledger_reduces_stock_with_correct_order_links() {
    let pool = pool().await;
    product(&pool, "p1", 5, 1200).await;
    let oid = order_id(&pool, "pending", None).await;
    let detail = add(&pool, &oid, "p1", 3, None, T1).await.unwrap();
    let movement: (i64, i64, i64, String, String) = sqlx::query_as("SELECT quantity_delta,stock_before,stock_after,order_id,order_item_id FROM inventory_movements WHERE movement_type='order_add'").fetch_one(&pool).await.unwrap();
    assert_eq!(movement, (-3, 5, 2, oid, detail.items[0].id.clone()));
    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id='p1'").fetch_one(&pool).await.unwrap();
    assert_eq!(stock, 2);
}

#[sqlx::test]
async fn order_item_snapshot_survives_later_product_edits() {
    let pool = pool().await;
    product(&pool, "p1", 5, 1200).await;
    let oid = order_id(&pool, "pending", None).await;
    add(&pool, &oid, "p1", 2, None, T1).await.unwrap();
    sqlx::query("UPDATE products SET name='Changed',price=9999 WHERE id='p1'").execute(&pool).await.unwrap();
    let detail = order::get(&pool, &oid).await.unwrap();
    assert_eq!(detail.items[0].product_name, "Nasi Goreng");
    assert_eq!(detail.items[0].unit_price, 1200);
}

#[sqlx::test]
async fn order_item_add_is_allowed_for_running_orders_without_changing_order_status() {
    let pool = pool().await;
    product(&pool, "p1", 20, 100).await;
    for (index, status) in ["preparing", "ready", "served"].into_iter().enumerate() {
        let oid = order_id(&pool, status, None).await;
        let detail = add(&pool, &oid, "p1", 1, None, T1).await.unwrap();
        assert_eq!(detail.order.status.as_str(), status, "{index}");
        assert_eq!(detail.items[0].status.as_str(), "pending");
    }
}

#[sqlx::test]
async fn order_item_add_rejects_missing_cancelled_or_closed_orders_and_bad_products() {
    let pool = pool().await;
    product(&pool, "p1", 10, 100).await;
    let cancelled = order_id(&pool, "cancelled", None).await;
    let closed = order_id(&pool, "served", Some(T1)).await;
    assert!(matches!(add(&pool, "missing", "p1", 1, None, T1).await, Err(AppError::NotFound(_))));
    assert!(matches!(add(&pool, &cancelled, "p1", 1, None, T1).await, Err(AppError::Validation(_))));
    assert!(matches!(add(&pool, &closed, "p1", 1, None, T1).await, Err(AppError::Validation(_))));
    let active = order_id(&pool, "pending", None).await;
    assert!(matches!(add(&pool, &active, "missing-product", 1, None, T1).await, Err(AppError::NotFound(_))));
    sqlx::query("UPDATE products SET is_active=0 WHERE id='p1'").execute(&pool).await.unwrap();
    assert!(matches!(add(&pool, &active, "p1", 1, None, T1).await, Err(AppError::NotFound(_))));
}

#[sqlx::test]
async fn order_item_add_validates_quantity_and_normalizes_notes() {
    let pool = pool().await;
    product(&pool, "p1", 3000, 1).await;
    let oid = order_id(&pool, "pending", None).await;
    for qty in [0, -1, 1000] { assert!(matches!(add(&pool, &oid, "p1", qty, None, T1).await, Err(AppError::Validation(_)))); }
    let blank = add(&pool, &oid, "p1", 1, Some("   "), T1).await.unwrap();
    assert!(blank.items.last().unwrap().notes.is_none());
    let exact = add(&pool, &oid, "p1", 999, Some(&"x".repeat(500)), T1).await.unwrap();
    let boundary_item = exact.items.iter().find(|item| item.qty == 999).unwrap();
    assert_eq!(boundary_item.notes.as_ref().unwrap().len(), 500);
    assert!(matches!(add(&pool, &oid, "p1", 1, Some(&"x".repeat(501)), T1).await, Err(AppError::Validation(_))));
}

#[sqlx::test]
async fn order_item_add_stock_shortage_rolls_back_and_exact_zero_is_allowed() {
    let pool = pool().await;
    product(&pool, "p1", 2, 100).await;
    let oid = order_id(&pool, "pending", None).await;
    assert!(matches!(add(&pool, &oid, "p1", 3, None, T1).await, Err(AppError::Validation(_))));
    let state: (i64, i64, i64, i64) = sqlx::query_as("SELECT p.stock,(SELECT COUNT(*) FROM inventory_movements WHERE product_id=p.id),(SELECT COUNT(*) FROM order_items WHERE order_id=?),(SELECT subtotal FROM orders WHERE id=?) FROM products p WHERE p.id='p1'").bind(&oid).bind(&oid).fetch_one(&pool).await.unwrap();
    assert_eq!(state, (2, 0, 0, 0));
    add(&pool, &oid, "p1", 2, None, T1).await.unwrap();
    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id='p1'").fetch_one(&pool).await.unwrap();
    assert_eq!(stock, 0);
}

#[sqlx::test]
async fn order_items_append_duplicates_and_preserve_subtotal_and_ledger_invariants() {
    let pool = pool().await;
    product(&pool, "p1", 20, 100).await;
    let oid = order_id(&pool, "pending", None).await;
    add(&pool, &oid, "p1", 2, None, T1).await.unwrap();
    let detail = add(&pool, &oid, "p1", 3, None, T1).await.unwrap();
    let sum: i64 = sqlx::query_scalar("SELECT SUM(line_total) FROM order_items WHERE order_id=?").bind(&oid).fetch_one(&pool).await.unwrap();
    assert_eq!(detail.items.len(), 2);
    assert_eq!(sum, detail.order.subtotal);
    assert_ledger(&pool, "p1").await;
}

#[sqlx::test]
async fn order_item_ledger_insert_failure_rolls_back_every_order_change() {
    let pool = pool().await;
    product(&pool, "p1", 5, 100).await;
    let oid = order_id(&pool, "pending", None).await;
    sqlx::query("CREATE TRIGGER fail_order_add BEFORE INSERT ON inventory_movements WHEN NEW.movement_type='order_add' BEGIN SELECT RAISE(ABORT,'forced'); END").execute(&pool).await.unwrap();
    assert!(add(&pool, &oid, "p1", 2, None, T1).await.is_err());
    let counts: (i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT stock FROM products WHERE id='p1'),(SELECT COUNT(*) FROM inventory_movements WHERE product_id='p1'),(SELECT COUNT(*) FROM order_items WHERE order_id=?),(SELECT subtotal FROM orders WHERE id=?)").bind(&oid).bind(&oid).fetch_one(&pool).await.unwrap();
    assert_eq!(counts, (5, 0, 0, 0));
}

#[sqlx::test]
async fn order_item_history_insert_failure_rolls_back_without_partial_rows() {
    let pool = pool().await;
    product(&pool, "p1", 5, 100).await;
    let oid = order_id(&pool, "pending", None).await;
    sqlx::query("CREATE TRIGGER fail_item_history BEFORE INSERT ON order_item_status_history BEGIN SELECT RAISE(ABORT,'forced'); END").execute(&pool).await.unwrap();
    assert!(add(&pool, &oid, "p1", 2, None, T1).await.is_err());
    let counts: (i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT stock FROM products WHERE id='p1'),(SELECT COUNT(*) FROM inventory_movements WHERE product_id='p1'),(SELECT COUNT(*) FROM order_items WHERE order_id=?),(SELECT subtotal FROM orders WHERE id=?)").bind(&oid).bind(&oid).fetch_one(&pool).await.unwrap();
    assert_eq!(counts, (5, 0, 0, 0));
}

#[sqlx::test]
async fn order_item_subtotal_overflow_is_rejected_without_changes() {
    let pool = pool().await;
    product(&pool, "p1", 999, 1).await;
    let oid = order_id(&pool, "pending", None).await;
    sqlx::query("UPDATE orders SET subtotal=9000000000000000 WHERE id=?").bind(&oid).execute(&pool).await.unwrap();
    assert!(add(&pool, &oid, "p1", 1, None, T1).await.is_err());
    let result: (i64, i64) = sqlx::query_as("SELECT (SELECT COUNT(*) FROM order_items WHERE order_id=?),subtotal FROM orders WHERE id=?").bind(&oid).bind(&oid).fetch_one(&pool).await.unwrap();
    assert_eq!(result, (0, 9_000_000_000_000_000));
}

#[sqlx::test]
async fn order_item_add_racing_for_last_stock_has_one_winner_for_twenty_rounds() {
    let (pool, path) = concurrent_pool().await;
    product(&pool, "p1", 1, 100).await;
    for round in 0..20 {
        let oid = order_id(&pool, "pending", None).await;
        let a_pool = pool.clone(); let a_order = oid.clone();
        let b_pool = pool.clone(); let b_order = oid.clone();
        let a = sqlx::__rt::spawn(async move { add(&a_pool, &a_order, "p1", 1, None, T1).await });
        let b = sqlx::__rt::spawn(async move { add(&b_pool, &b_order, "p1", 1, None, T1).await });
        let a = a.await; let b = b.await;
        assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1, "round {round}");
        let item = if a.is_ok() { a.unwrap() } else { b.unwrap() };
        let item_id = item.items[0].id.clone();
        sqlx::query("INSERT INTO inventory_movements(id,product_id,order_id,order_item_id,quantity_delta,reason,movement_type,stock_before,stock_after) VALUES(?, 'p1',?,?,1,'restore','order_cancel_restore',0,1)")
            .bind(uuid::Uuid::new_v4().to_string()).bind(&oid).bind(&item_id).execute(&pool).await.unwrap();
    }
    assert_ledger(&pool, "p1").await;
    remove(pool, path).await;
}

#[sqlx::test]
async fn order_item_add_racing_checkout_keeps_ledger_chain_for_twenty_rounds() {
    let (pool, path) = concurrent_pool().await;
    product(&pool, "p1", 100, 100).await;
    let oid = order_id(&pool, "pending", None).await;
    for _ in 0..20 {
        let add_pool = pool.clone(); let add_order_id = oid.clone();
        let sale_pool = pool.clone();
        let add_task = sqlx::__rt::spawn(async move { add(&add_pool, &add_order_id, "p1", 1, None, T1).await });
        let sale_task = sqlx::__rt::spawn(async move { transaction::create(&sale_pool, NewTransaction { items: vec![NewTransactionItem { product_id: "p1".into(), qty: 1 }], discount: 0, paid: 100, payment_method: "cash".into() }).await });
        add_task.await.unwrap(); sale_task.await.unwrap();
    }
    assert_ledger(&pool, "p1").await;
    remove(pool, path).await;
}

#[sqlx::test]
async fn order_item_add_racing_stock_out_keeps_ledger_chain_for_twenty_rounds() {
    let (pool, path) = concurrent_pool().await;
    product(&pool, "p1", 100, 100).await;
    let oid = order_id(&pool, "pending", None).await;
    for _ in 0..20 {
        let add_pool = pool.clone(); let add_order_id = oid.clone();
        let out_pool = pool.clone();
        let add_task = sqlx::__rt::spawn(async move { add(&add_pool, &add_order_id, "p1", 1, None, T1).await });
        let out_task = sqlx::__rt::spawn(async move { crate::commands::products::adjust_stock_inner(&out_pool, "p1", -1, "keluar paralel".into(), "stock_out").await });
        add_task.await.unwrap(); out_task.await.unwrap();
    }
    assert_ledger(&pool, "p1").await;
    remove(pool, path).await;
}
