use crate::{
    models::{dining_table::NewDiningTable, order::{NewOrder, OrderItemStatus, OrderType}, product::NewProduct},
    services::{dining_table, order, product},
};
use super::common::{migrate_to, test_pool};
use sqlx::SqlitePool;

const DATE: &str = "20261222";
const T1: &str = "2026-12-22T10:00:00.000Z";
const T2: &str = "2026-12-22T10:01:00.000Z";
const T3: &str = "2026-12-22T10:02:00.000Z";

async fn setup() -> (SqlitePool, String) {
    let pool = test_pool().await;
    migrate_to(&pool, 9).await;
    let p = product::create(&pool, NewProduct { name: "Nasi".into(), sku: None, barcode: None, price: 100, cost: None, stock: Some(100), low_stock_threshold: None, category_id: None }).await.unwrap();
    (pool, p.id)
}

async fn make_order(pool: &SqlitePool, kind: OrderType, table_id: Option<String>, customer: Option<&str>, status: &str) -> String {
    let detail = order::create(pool, NewOrder { order_type: kind, dining_table_id: table_id, customer_name: customer.map(str::to_owned) }, DATE, T1).await.unwrap();
    let _ = status;
    detail.order.id
}

async fn add(pool: &SqlitePool, oid: &str, pid: &str, at: &str) -> String {
    order::add_item(pool, oid, pid, 1, None, at).await.unwrap().items.last().unwrap().id.clone()
}

async fn queue(pool: &SqlitePool, statuses: Option<Vec<OrderItemStatus>>, kind: Option<OrderType>, table: Option<String>, page: i64, limit: i64, sort: Option<&str>, ascending: Option<bool>) -> crate::models::order::KitchenQueuePage {
    order::kitchen_queue(pool, statuses, kind, table, page, limit, sort.map(str::to_owned), ascending).await.unwrap()
}

#[sqlx::test]
async fn kitchen_queue_only_shows_items_from_orders_that_left_pending() {
    let (pool, pid) = setup().await;
    let pending = make_order(&pool, OrderType::Takeaway, None, None, "pending").await;
    let running = make_order(&pool, OrderType::Takeaway, None, None, "preparing").await;
    add(&pool, &pending, &pid, T1).await;
    let running_item = add(&pool, &running, &pid, T2).await;
    order::transition_status(&pool, &running, "preparing", T3).await.unwrap();
    let result = queue(&pool, None, None, None, 1, 50, None, None).await;
    assert_eq!(result.total, 1);
    assert_eq!(result.items[0].order_item_id, running_item);
}

#[sqlx::test]
async fn kitchen_queue_excludes_cancelled_closed_and_served_unless_requested() {
    let (pool, pid) = setup().await;
    let cancelled_order = make_order(&pool, OrderType::Takeaway, None, None, "preparing").await;
    let cancelled_item = add(&pool, &cancelled_order, &pid, T1).await;
    order::transition_status(&pool, &cancelled_order, "preparing", T2).await.unwrap();
    order::cancel_item(&pool, &cancelled_item, Some("batal".into()), T2).await.unwrap();
    let closed_order = make_order(&pool, OrderType::Takeaway, None, None, "preparing").await;
    add(&pool, &closed_order, &pid, T1).await;
    order::transition_status(&pool, &closed_order, "preparing", T2).await.unwrap();
    sqlx::query("UPDATE orders SET closed_at=? WHERE id=?").bind(T2).bind(&closed_order).execute(&pool).await.unwrap();
    let served_order = make_order(&pool, OrderType::Takeaway, None, None, "pending").await;
    add(&pool, &served_order, &pid, T1).await;
    order::transition_status(&pool, &served_order, "preparing", T1).await.unwrap();
    order::transition_status(&pool, &served_order, "ready", T2).await.unwrap();
    order::transition_status(&pool, &served_order, "served", T3).await.unwrap();
    let default = queue(&pool, None, None, None, 1, 50, None, None).await;
    assert_eq!(default.total, 0);
    let served = queue(&pool, Some(vec![OrderItemStatus::Served]), None, None, 1, 50, None, None).await;
    assert_eq!(served.items.len(), 1);
    assert_eq!(served.items[0].status, OrderItemStatus::Served);
}

#[sqlx::test]
async fn kitchen_queue_shows_late_item_on_served_order_as_pending() {
    let (pool, pid) = setup().await;
    let oid = make_order(&pool, OrderType::Takeaway, None, None, "pending").await;
    add(&pool, &oid, &pid, T1).await;
    order::transition_status(&pool, &oid, "preparing", T1).await.unwrap();
    order::transition_status(&pool, &oid, "ready", T2).await.unwrap();
    order::transition_status(&pool, &oid, "served", T3).await.unwrap();
    let id = add(&pool, &oid, &pid, T3).await;
    let result = queue(&pool, None, None, None, 1, 50, None, None).await;
    assert_eq!(result.items.len(), 1);
    assert_eq!(result.items[0].order_item_id, id);
    assert_eq!(result.items[0].status, OrderItemStatus::Pending);
}

#[sqlx::test]
async fn kitchen_queue_filters_status_type_and_table_and_counts_before_pagination() {
    let (pool, pid) = setup().await;
    let table = dining_table::create(&pool, NewDiningTable { label: "Meja A".into() }).await.unwrap();
    let dine = make_order(&pool, OrderType::DineIn, Some(table.id.clone()), None, "pending").await;
    let starter = add(&pool, &dine, &pid, T1).await;
    order::transition_status(&pool, &dine, "preparing", T2).await.unwrap();
    order::cancel_item(&pool, &starter, Some("item awal".into()), T2).await.unwrap();
    add(&pool, &dine, &pid, T1).await;
    let i2 = add(&pool, &dine, &pid, T2).await;
    let i3 = add(&pool, &dine, &pid, T3).await;
    order::transition_item_status(&pool, &i2, "preparing", T2).await.unwrap();
    order::transition_item_status(&pool, &i3, "preparing", T2).await.unwrap();
    order::transition_item_status(&pool, &i3, "ready", T3).await.unwrap();
    let take = make_order(&pool, OrderType::Takeaway, None, None, "pending").await;
    add(&pool, &take, &pid, T1).await;
    order::transition_status(&pool, &take, "preparing", T2).await.unwrap();
    let filtered = queue(&pool, None, Some(OrderType::DineIn), Some(table.id.clone()), 1, 1, None, None).await;
    assert_eq!(filtered.total, 3);
    assert_eq!(filtered.items.len(), 1);
    assert_eq!(filtered.status_counts.iter().map(|c| c.count).sum::<i64>(), 3);
    assert_eq!(filtered.items[0].dining_table_label.as_deref(), Some("Meja A"));
    let by_status = queue(&pool, Some(vec![OrderItemStatus::Ready]), None, None, 1, 50, None, None).await;
    assert_eq!(by_status.total, 1);
    assert_eq!(by_status.status_counts[0].status, OrderItemStatus::Ready);
}

#[sqlx::test]
async fn kitchen_queue_is_fifo_and_sorting_is_allowlisted() {
    let (pool, pid) = setup().await;
    let oid = make_order(&pool, OrderType::Takeaway, None, None, "preparing").await;
    let first = add(&pool, &oid, &pid, T1).await;
    let second = add(&pool, &oid, &pid, T2).await;
    order::transition_status(&pool, &oid, "preparing", T3).await.unwrap();
    sqlx::query("UPDATE order_items SET created_at=? WHERE id=?").bind(T1).bind(&first).execute(&pool).await.unwrap();
    sqlx::query("UPDATE order_items SET created_at=? WHERE id=?").bind(T2).bind(&second).execute(&pool).await.unwrap();
    let fifo = queue(&pool, None, None, None, 1, 50, None, None).await;
    assert_eq!(fifo.items.iter().map(|item| item.order_item_id.as_str()).collect::<Vec<_>>(), vec![first.as_str(), second.as_str()]);
    let allowed = queue(&pool, None, None, None, 1, 50, Some("product_name"), Some(true)).await;
    let injection = queue(&pool, None, None, None, 1, 50, Some("created_at; DROP TABLE orders"), Some(true)).await;
    assert_eq!(allowed.total, 2);
    assert_eq!(injection.total, 2);
}

#[sqlx::test]
async fn kitchen_queue_pagination_handles_bounds_and_out_of_range_pages() {
    let (pool, pid) = setup().await;
    let oid = make_order(&pool, OrderType::Takeaway, None, None, "preparing").await;
    for _ in 0..3 { add(&pool, &oid, &pid, T1).await; }
    order::transition_status(&pool, &oid, "preparing", T2).await.unwrap();
    assert_eq!(queue(&pool, None, None, None, 1, 2, None, None).await.items.len(), 2);
    assert_eq!(queue(&pool, None, None, None, 2, 2, None, None).await.items.len(), 1);
    let outside = queue(&pool, None, None, None, 3, 2, None, None).await;
    assert!(outside.items.is_empty());
    assert_eq!(outside.total, 3);
    assert_eq!(queue(&pool, None, None, None, 1, 200, None, None).await.total, 3);
    assert!(order::kitchen_queue(&pool, None, None, None, 0, 50, None, None).await.is_err());
    assert!(order::kitchen_queue(&pool, None, None, None, 1, 201, None, None).await.is_err());
}

#[sqlx::test]
async fn kitchen_queue_takeaway_keeps_customer_and_product_snapshots() {
    let (pool, pid) = setup().await;
    let oid = make_order(&pool, OrderType::Takeaway, None, Some("  Sari  "), "pending").await;
    let id = add(&pool, &oid, &pid, T1).await;
    order::transition_status(&pool, &oid, "preparing", T2).await.unwrap();
    sqlx::query("UPDATE products SET name='Nama baru',price=999 WHERE id=?").bind(&pid).execute(&pool).await.unwrap();
    let result = queue(&pool, None, Some(OrderType::Takeaway), None, 1, 50, None, None).await;
    assert_eq!(result.items[0].order_item_id, id);
    assert_eq!(result.items[0].dining_table_label, None);
    assert_eq!(result.items[0].customer_name.as_deref(), Some("Sari"));
    assert_eq!(result.items[0].product_name, "Nasi");
    assert!(!result.items[0].status_changed_at.is_empty());
}
