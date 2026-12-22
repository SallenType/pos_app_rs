use crate::{
    models::{dining_table::NewDiningTable, order::{NewOrder, OrderItemStatus, OrderType}, product::NewProduct},
    services::{dining_table, order, product},
};
use super::{common::{migrate_to, test_pool}, invariants::assert_all_invariants};
use sqlx::SqlitePool;

const DATE: &str = "20261222";
const T1: &str = "2026-12-22T11:00:00.000Z";
const T2: &str = "2026-12-22T11:01:00.000Z";
const T3: &str = "2026-12-22T11:02:00.000Z";
const T4: &str = "2026-12-22T11:03:00.000Z";

async fn setup() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 9).await;
    pool
}

async fn make_product(pool: &SqlitePool, name: &str, price: i64, stock: i64) -> String {
    product::create(pool, NewProduct { name: name.into(), sku: None, barcode: None, price, cost: None, stock: Some(stock), low_stock_threshold: Some(0), category_id: None }).await.unwrap().id
}

async fn make_order(pool: &SqlitePool, kind: OrderType, table: Option<String>, name: Option<&str>) -> String {
    order::create(pool, NewOrder { order_type: kind, dining_table_id: table, customer_name: name.map(str::to_owned) }, DATE, T1).await.unwrap().order.id
}

async fn add(pool: &SqlitePool, oid: &str, pid: &str, qty: i64, at: &str) -> String {
    order::add_item(pool, oid, pid, qty, None, at).await.unwrap().items.last().unwrap().id.clone()
}

#[sqlx::test]
async fn lifecycle_dine_in_runs_from_table_to_served_with_correct_stock_and_ledger() {
    let pool = setup().await;
    let table = dining_table::create(&pool, NewDiningTable { label: "Meja 1".into() }).await.unwrap();
    let pid = make_product(&pool, "Nasi", 25000, 5).await;
    let oid = make_order(&pool, OrderType::DineIn, Some(table.id.clone()), None).await;
    let iid = add(&pool, &oid, &pid, 2, T1).await;
    order::transition_status(&pool, &oid, "preparing", T2).await.unwrap();
    order::transition_item_status(&pool, &iid, "ready", T3).await.unwrap();
    order::transition_status(&pool, &oid, "ready", T3).await.unwrap();
    order::transition_item_status(&pool, &iid, "served", T4).await.unwrap();
    order::transition_status(&pool, &oid, "served", T4).await.unwrap();
    let detail = order::get(&pool, &oid).await.unwrap();
    assert_eq!(detail.order.status.as_str(), "served");
    assert_eq!(detail.items[0].status, OrderItemStatus::Served);
    assert_eq!(detail.order.subtotal, 50000);
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT stock FROM products WHERE id=?").bind(pid).fetch_one(&pool).await.unwrap(), 3);
    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn lifecycle_takeaway_keeps_customer_name_and_stock_ledger_consistent() {
    let pool = setup().await;
    let pid = make_product(&pool, "Teh", 5000, 4).await;
    let oid = make_order(&pool, OrderType::Takeaway, None, Some("  Budi  ")).await;
    add(&pool, &oid, &pid, 2, T1).await;
    let detail = order::get(&pool, &oid).await.unwrap();
    assert_eq!(detail.order.customer_name.as_deref(), Some("Budi"));
    assert_eq!(detail.dining_table_label, None);
    assert_eq!(detail.order.subtotal, 10000);
    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn lifecycle_cancel_preparing_order_restores_only_new_pending_item_and_releases_table() {
    let pool = setup().await;
    let table = dining_table::create(&pool, NewDiningTable { label: "Meja 2".into() }).await.unwrap();
    let pid = make_product(&pool, "Mie", 12000, 10).await;
    let oid = make_order(&pool, OrderType::DineIn, Some(table.id.clone()), None).await;
    let processing = add(&pool, &oid, &pid, 2, T1).await;
    order::transition_status(&pool, &oid, "preparing", T2).await.unwrap();
    let pending = add(&pool, &oid, &pid, 3, T3).await;
    order::cancel(&pool, &oid, Some("pesanan dihentikan".into()), T4).await.unwrap();
    let detail = order::get(&pool, &oid).await.unwrap();
    assert_eq!(detail.items.iter().find(|i| i.id == processing).unwrap().status, OrderItemStatus::Cancelled);
    assert_eq!(detail.items.iter().find(|i| i.id == pending).unwrap().status, OrderItemStatus::Cancelled);
    let restored: i64 = sqlx::query_scalar("SELECT SUM(quantity_delta) FROM inventory_movements WHERE movement_type='order_cancel_restore' AND order_id=?").bind(&oid).fetch_one(&pool).await.unwrap();
    assert_eq!(restored, 3);
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT stock FROM products WHERE id=?").bind(pid).fetch_one(&pool).await.unwrap(), 8);
    assert!(!dining_table::get(&pool, &table.id).await.unwrap().has_open_order);
    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn lifecycle_served_order_keeps_table_and_rejects_cancellation() {
    let pool = setup().await;
    let table = dining_table::create(&pool, NewDiningTable { label: "Meja 3".into() }).await.unwrap();
    let pid = make_product(&pool, "Soto", 18000, 3).await;
    let oid = make_order(&pool, OrderType::DineIn, Some(table.id.clone()), None).await;
    let iid = add(&pool, &oid, &pid, 1, T1).await;
    order::transition_status(&pool, &oid, "preparing", T2).await.unwrap();
    order::transition_status(&pool, &oid, "ready", T3).await.unwrap();
    order::transition_status(&pool, &oid, "served", T4).await.unwrap();
    assert!(dining_table::get(&pool, &table.id).await.unwrap().has_open_order);
    assert!(order::cancel(&pool, &oid, Some("tidak boleh".into()), T4).await.is_err());
    assert!(dining_table::get(&pool, &table.id).await.unwrap().has_open_order);
    assert_eq!(order::get(&pool, &oid).await.unwrap().items[0].id, iid);
    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn lifecycle_shared_stock_can_be_restored_by_cancel_item_and_sold_again() {
    let pool = setup().await;
    let pid = make_product(&pool, "Porsi terbatas", 9000, 3).await;
    let one = make_order(&pool, OrderType::Takeaway, None, None).await;
    let two = make_order(&pool, OrderType::Takeaway, None, None).await;
    add(&pool, &one, &pid, 2, T1).await;
    let cancelled = add(&pool, &two, &pid, 1, T2).await;
    assert!(order::add_item(&pool, &two, &pid, 1, None, T3).await.is_err());
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT stock FROM products WHERE id=?").bind(&pid).fetch_one(&pool).await.unwrap(), 0);
    order::cancel_item(&pool, &cancelled, None, T4).await.unwrap();
    let added = order::add_item(&pool, &one, &pid, 1, None, T4).await.unwrap();
    assert_eq!(added.order.subtotal, 27000);
    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn lifecycle_product_edits_and_deactivation_do_not_change_item_snapshot_or_restore() {
    let pool = setup().await;
    let pid = make_product(&pool, "Nama awal", 2000, 5).await;
    let oid = make_order(&pool, OrderType::Takeaway, None, None).await;
    let iid = add(&pool, &oid, &pid, 2, T1).await;
    sqlx::query("UPDATE products SET name='Nama baru',price=9999,is_active=0 WHERE id=?").bind(&pid).execute(&pool).await.unwrap();
    let detail = order::get(&pool, &oid).await.unwrap();
    assert_eq!(detail.items[0].product_name, "Nama awal");
    assert_eq!(detail.items[0].unit_price, 2000);
    assert_eq!(detail.items[0].id, iid);
    order::cancel_item(&pool, &iid, None, T2).await.unwrap();
    assert_eq!(sqlx::query_scalar::<_, i64>("SELECT stock FROM products WHERE id=?").bind(pid).fetch_one(&pool).await.unwrap(), 5);
    assert_all_invariants(&pool).await.unwrap();
}

#[sqlx::test]
async fn lifecycle_order_queries_and_kitchen_queue_agree_at_each_stage() {
    let pool = setup().await;
    let pid = make_product(&pool, "Ayam", 14000, 8).await;
    let oid = make_order(&pool, OrderType::Takeaway, None, Some("Rina")).await;
    let pending_item = add(&pool, &oid, &pid, 1, T1).await;
    let pending = order::get(&pool, &oid).await.unwrap();
    assert_eq!(pending.order.status.as_str(), "pending");
    assert_eq!(order::list(&pool, None, None, None, None, None, None, 1, 50, "created_at".into(), false).await.unwrap().total, 1);
    assert!(order::list_open(&pool).await.unwrap().iter().any(|entry| entry.order.id == oid));
    assert!(order::kitchen_queue(&pool, None, None, None, 1, 50, None, None).await.unwrap().items.is_empty());
    order::transition_status(&pool, &oid, "preparing", T2).await.unwrap();
    let running = order::get(&pool, &oid).await.unwrap();
    let kitchen = order::kitchen_queue(&pool, None, None, None, 1, 50, None, None).await.unwrap();
    assert_eq!(running.items[0].id, pending_item);
    assert_eq!(kitchen.items[0].order_item_id, pending_item);
    assert_eq!(kitchen.total, 1);
    order::transition_item_status(&pool, &pending_item, "ready", T3).await.unwrap();
    let ready = order::get(&pool, &oid).await.unwrap();
    assert_eq!(ready.items[0].status, OrderItemStatus::Ready);
    let ready_queue = order::kitchen_queue(&pool, Some(vec![OrderItemStatus::Ready]), None, None, 1, 50, None, None).await.unwrap();
    assert_eq!(ready_queue.total, 1);
    assert!(order::list_open(&pool).await.unwrap().iter().any(|entry| entry.order.id == oid));
    assert_all_invariants(&pool).await.unwrap();
}
