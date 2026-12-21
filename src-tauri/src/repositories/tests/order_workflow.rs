use super::common::{migrate_to, test_pool};
use crate::{
    error::AppError,
    models::order::{NewOrder, OrderType},
    services::order,
};
use sqlx::{SqlitePool, sqlite::{SqliteConnectOptions, SqlitePoolOptions}};
use std::{path::PathBuf, time::Duration};

const DAY: &str = "20261221";
const T0: &str = "2026-12-21T10:00:00.000Z";
const T1: &str = "2026-12-21T10:01:00.000Z";
const T2: &str = "2026-12-21T10:02:00.000Z";

async fn pool() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 9).await;
    pool
}

async fn product(pool: &SqlitePool, id: &str, stock: i64) {
    sqlx::query("INSERT INTO categories(id,name) VALUES('workflow-cat','Workflow')")
        .execute(pool).await.unwrap();
    sqlx::query("INSERT INTO products(id,category_id,name,sku,price,cost,stock) VALUES(?,'workflow-cat','Menu',?,100,50,?)")
        .bind(id).bind(format!("SKU-{id}")).bind(stock).execute(pool).await.unwrap();
}

async fn order_id(pool: &SqlitePool, status: &str, closed_at: Option<&str>) -> String {
    let created = order::create(pool, NewOrder { order_type: OrderType::Takeaway, dining_table_id: None, customer_name: None }, DAY, T0).await.unwrap();
    sqlx::query("UPDATE orders SET status=?,closed_at=? WHERE id=?").bind(status).bind(closed_at).bind(&created.order.id).execute(pool).await.unwrap();
    created.order.id
}

async fn add(pool: &SqlitePool, oid: &str, pid: &str, qty: i64, at: &str) {
    order::add_item(pool, oid, pid, qty, None, at).await.unwrap();
}

async fn item(pool: &SqlitePool, oid: &str, pid: &str, status: &str, qty: i64) -> String {
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO order_items(id,order_id,product_id,product_name,unit_price,qty,line_total,status) VALUES(?,?,?,'Menu',100,?,? ,?)")
        .bind(&id).bind(oid).bind(pid).bind(qty).bind(qty * 100).bind(status).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO order_item_status_history(id,order_item_id,from_status,to_status,changed_at) VALUES(?,?,NULL,?,?)")
        .bind(uuid::Uuid::new_v4().to_string()).bind(&id).bind(status).bind(T0).execute(pool).await.unwrap();
    id
}

async fn write_pool() -> (SqlitePool, PathBuf) {
    let path = std::env::temp_dir().join(format!("pos-order-workflow-{}.sqlite", uuid::Uuid::new_v4()));
    let options = SqliteConnectOptions::new().filename(&path).create_if_missing(true).foreign_keys(true).busy_timeout(Duration::from_secs(10));
    let pool = SqlitePoolOptions::new().max_connections(12).connect_with(options).await.unwrap();
    migrate_to(&pool, 9).await;
    (pool, path)
}

async fn remove(pool: SqlitePool, path: PathBuf) {
    pool.close().await;
    let _ = std::fs::remove_file(path);
}

async fn ledger_is_contiguous(pool: &SqlitePool, pid: &str) {
    let rows: Vec<(i64,i64)> = sqlx::query_as("SELECT stock_before,stock_after FROM inventory_movements WHERE product_id=? ORDER BY rowid")
        .bind(pid).fetch_all(pool).await.unwrap();
    for pair in rows.windows(2) { assert_eq!(pair[1].0, pair[0].1); }
    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?").bind(pid).fetch_one(pool).await.unwrap();
    if let Some(last) = rows.last() { assert_eq!(stock, last.1); }
    assert!(rows.iter().all(|(before,after)| *before >= 0 && *after >= 0));
}

#[sqlx::test]
async fn order_workflow_each_forward_transition_cascades_one_step_and_records_history() {
    let pool = pool().await;
    product(&pool, "p1", 20).await;
    let pending = order_id(&pool, "pending", None).await;
    add(&pool, &pending, "p1", 1, T1).await;
    let before: String = sqlx::query_scalar("SELECT updated_at FROM orders WHERE id=?").bind(&pending).fetch_one(&pool).await.unwrap();
    let preparing = order::transition_status(&pool, &pending, "preparing", T2).await.unwrap();
    assert_eq!(preparing.order.status.as_str(), "preparing");
    assert_eq!(preparing.items[0].status.as_str(), "preparing");
    assert!(preparing.order.updated_at > before);
    assert_eq!(preparing.status_history.last().unwrap().from_status.unwrap().as_str(), "pending");
    assert_eq!(preparing.item_status_history.last().unwrap().to_status.as_str(), "preparing");

    let ready = order_id(&pool, "preparing", None).await;
    let ready_item = item(&pool, &ready, "p1", "preparing", 1).await;
    let result = order::transition_status(&pool, &ready, "ready", T2).await.unwrap();
    assert_eq!(result.order.status.as_str(), "ready");
    assert_eq!(result.items.iter().find(|value| value.id == ready_item).unwrap().status.as_str(), "ready");
    assert_eq!(result.status_history.last().unwrap().to_status.as_str(), "ready");

    let served = order_id(&pool, "ready", None).await;
    item(&pool, &served, "p1", "ready", 1).await;
    let result = order::transition_status(&pool, &served, "served", T2).await.unwrap();
    assert_eq!(result.order.status.as_str(), "served");
    assert!(result.items.iter().all(|value| value.status.as_str() == "served"));
}

#[sqlx::test]
async fn order_workflow_cascade_changes_only_items_one_step_behind_and_not_cancelled() {
    let pool = pool().await;
    product(&pool, "p1", 20).await;
    let oid = order_id(&pool, "preparing", None).await;
    let pending = item(&pool, &oid, "p1", "pending", 1).await;
    let preparing = item(&pool, &oid, "p1", "preparing", 1).await;
    let ready = item(&pool, &oid, "p1", "ready", 1).await;
    let cancelled = item(&pool, &oid, "p1", "cancelled", 1).await;
    let detail = order::transition_status(&pool, &oid, "ready", T1).await.unwrap();
    let status = |id: &String| detail.items.iter().find(|value| &value.id == id).unwrap().status.as_str();
    assert_eq!(status(&pending), "pending");
    assert_eq!(status(&preparing), "ready");
    assert_eq!(status(&ready), "ready");
    assert_eq!(status(&cancelled), "cancelled");
    assert_eq!(detail.item_status_history.iter().filter(|history| history.order_item_id == preparing).count(), 2);
    assert_eq!(detail.item_status_history.iter().filter(|history| history.order_item_id == pending).count(), 1);
}

#[sqlx::test]
async fn order_workflow_rejects_jumps_backwards_same_unknown_and_closed_states() {
    let pool = pool().await;
    product(&pool, "p1", 10).await;
    let pending = order_id(&pool, "pending", None).await;
    add(&pool, &pending, "p1", 1, T1).await;
    for target in ["ready", "pending", "cancelled", "unknown"] {
        assert!(matches!(order::transition_status(&pool, &pending, target, T2).await, Err(AppError::Validation(_))), "{target}");
    }
    let cancelled = order_id(&pool, "cancelled", None).await;
    assert!(matches!(order::transition_status(&pool, &cancelled, "preparing", T2).await, Err(AppError::Validation(_))));
    let closed = order_id(&pool, "served", Some(T1)).await;
    assert!(matches!(order::transition_status(&pool, &closed, "served", T2).await, Err(AppError::Validation(_))));
    let served = order_id(&pool, "served", None).await;
    assert!(matches!(order::transition_status(&pool, &served, "served", T2).await, Err(AppError::Validation(_))));
}

#[sqlx::test]
async fn order_workflow_pending_order_without_active_items_cannot_start_preparing() {
    let pool = pool().await;
    let oid = order_id(&pool, "pending", None).await;
    let result = order::transition_status(&pool, &oid, "preparing", T1).await;
    assert!(matches!(result, Err(AppError::Validation(message)) if message == "Pesanan belum memiliki item"));
}

#[sqlx::test]
async fn order_workflow_served_requires_no_pending_or_preparing_items() {
    let pool = pool().await;
    product(&pool, "p1", 20).await;
    let oid = order_id(&pool, "ready", None).await;
    let pending = item(&pool, &oid, "p1", "pending", 1).await;
    let preparing = item(&pool, &oid, "p1", "preparing", 1).await;
    let denied = order::transition_status(&pool, &oid, "served", T1).await;
    assert!(matches!(denied, Err(AppError::Validation(message)) if message.contains("pending atau preparing")));
    sqlx::query("UPDATE order_items SET status='ready' WHERE id=? OR id=?").bind(&pending).bind(&preparing).execute(&pool).await.unwrap();
    let accepted = order::transition_status(&pool, &oid, "served", T2).await.unwrap();
    assert_eq!(accepted.order.status.as_str(), "served");
    assert!(accepted.items.iter().all(|value| value.status.as_str() == "served"));
}

#[sqlx::test]
async fn order_workflow_cancel_validates_reasons_by_current_status_and_served_is_rejected() {
    let pool = pool().await;
    let pending = order_id(&pool, "pending", None).await;
    assert!(order::cancel(&pool, &pending, None, T1).await.is_ok());
    let preparing = order_id(&pool, "preparing", None).await;
    assert!(matches!(order::cancel(&pool, &preparing, None, T1).await, Err(AppError::Validation(_))));
    assert!(matches!(order::cancel(&pool, &preparing, Some("   ".into()), T1).await, Err(AppError::Validation(_))));
    let ready = order_id(&pool, "ready", None).await;
    assert!(matches!(order::cancel(&pool, &ready, None, T1).await, Err(AppError::Validation(_))));
    let exact = "x".repeat(200);
    assert!(order::cancel(&pool, &ready, Some(exact), T1).await.is_ok());
    let preparing_allowed = order_id(&pool, "preparing", None).await;
    let cancelled = order::cancel(&pool, &preparing_allowed, Some("  dapur tutup  ".into()), T1).await.unwrap();
    assert_eq!(cancelled.status_history.last().unwrap().reason.as_deref(), Some("dapur tutup"));
    let too_long = order_id(&pool, "pending", None).await;
    assert!(matches!(order::cancel(&pool, &too_long, Some("x".repeat(201)), T1).await, Err(AppError::Validation(_))));
    let served = order_id(&pool, "served", None).await;
    assert!(matches!(order::cancel(&pool, &served, Some("alasan".into()), T1).await, Err(AppError::Validation(_))));
}

#[sqlx::test]
async fn order_workflow_cancel_pending_restores_only_pending_items_and_freezes_subtotal() {
    let pool = pool().await;
    product(&pool, "p1", 20).await;
    let oid = order_id(&pool, "preparing", None).await;
    let detail = order::add_item(&pool, &oid, "p1", 2, None, T1).await.unwrap();
    let pending_id = detail.items[0].id.clone();
    let preparing_id = item(&pool, &oid, "p1", "preparing", 3).await;
    let ready_id = item(&pool, &oid, "p1", "ready", 1).await;
    sqlx::query("UPDATE orders SET subtotal=600 WHERE id=?").bind(&oid).execute(&pool).await.unwrap();
    let before_stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id='p1'").fetch_one(&pool).await.unwrap();
    let cancelled = order::cancel(&pool, &oid, Some("  pelanggan batal  ".into()), T2).await.unwrap();
    assert_eq!(cancelled.order.status.as_str(), "cancelled");
    assert_eq!(cancelled.order.close_reason, None);
    assert_eq!(cancelled.order.closed_at.as_deref(), Some(T2));
    assert_eq!(cancelled.order.subtotal, 600);
    assert!(cancelled.items.iter().all(|value| value.status.as_str() == "cancelled"));
    let restore: Vec<(i64,i64,i64,String)> = sqlx::query_as("SELECT quantity_delta,stock_before,stock_after,order_item_id FROM inventory_movements WHERE movement_type='order_cancel_restore'").fetch_all(&pool).await.unwrap();
    assert_eq!(restore, vec![(2,before_stock,before_stock+2,pending_id.clone())]);
    assert!(cancelled.item_status_history.iter().any(|history| history.order_item_id == pending_id && history.to_status.as_str() == "cancelled"));
    assert!(cancelled.item_status_history.iter().any(|history| history.order_item_id == preparing_id && history.to_status.as_str() == "cancelled"));
    assert!(cancelled.item_status_history.iter().any(|history| history.order_item_id == ready_id && history.to_status.as_str() == "cancelled"));
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT stock FROM products WHERE id='p1'").fetch_one(&pool).await.unwrap(), before_stock+2);
    assert!(matches!(order::cancel(&pool, &oid, Some("lagi".into()), T2).await, Err(AppError::Validation(_))));
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT COUNT(*) FROM inventory_movements WHERE movement_type='order_cancel_restore'").fetch_one(&pool).await.unwrap(), 1);
}

#[sqlx::test]
async fn order_workflow_cancel_pending_restores_stock_for_inactive_product() {
    let pool = pool().await;
    product(&pool, "p1", 10).await;
    let oid = order_id(&pool, "pending", None).await;
    add(&pool, &oid, "p1", 2, T1).await;
    sqlx::query("UPDATE products SET is_active=0 WHERE id='p1'").execute(&pool).await.unwrap();
    let detail = order::cancel(&pool, &oid, None, T2).await.unwrap();
    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id='p1'").fetch_one(&pool).await.unwrap();
    let ledger: (i64,i64,i64) = sqlx::query_as("SELECT quantity_delta,stock_before,stock_after FROM inventory_movements WHERE movement_type='order_cancel_restore'").fetch_one(&pool).await.unwrap();
    assert_eq!(detail.order.status.as_str(), "cancelled");
    assert_eq!(stock, 10);
    assert_eq!(ledger, (2,8,10));
    ledger_is_contiguous(&pool, "p1").await;
}

#[sqlx::test]
async fn order_workflow_cancel_pending_releases_table_for_new_dine_in_order() {
    let pool = pool().await;
    sqlx::query("INSERT INTO dining_tables(id,label) VALUES('table-1','A1')").execute(&pool).await.unwrap();
    let created = order::create(&pool, NewOrder { order_type: OrderType::DineIn, dining_table_id: Some("table-1".into()), customer_name: None }, DAY, T0).await.unwrap();
    order::cancel(&pool, &created.order.id, None, T1).await.unwrap();
    let next = order::create(&pool, NewOrder { order_type: OrderType::DineIn, dining_table_id: Some("table-1".into()), customer_name: None }, DAY, T2).await.unwrap();
    assert_eq!(next.order.status.as_str(), "pending");
}

#[sqlx::test]
async fn order_workflow_cancel_restore_failure_rolls_back_order_items_and_ledger() {
    let pool = pool().await;
    product(&pool, "p1", 10).await;
    let oid = order_id(&pool, "pending", None).await;
    add(&pool, &oid, "p1", 2, T1).await;
    sqlx::query("CREATE TRIGGER fail_workflow_restore BEFORE INSERT ON inventory_movements WHEN NEW.movement_type='order_cancel_restore' BEGIN SELECT RAISE(ABORT,'forced'); END").execute(&pool).await.unwrap();
    assert!(order::cancel(&pool, &oid, None, T2).await.is_err());
    let state: (String,Option<String>,i64,i64,i64) = sqlx::query_as("SELECT o.status,o.closed_at,p.stock,(SELECT COUNT(*) FROM order_items i WHERE i.order_id=o.id AND i.status='pending'),(SELECT COUNT(*) FROM inventory_movements WHERE movement_type='order_cancel_restore') FROM orders o JOIN products p ON p.id='p1' WHERE o.id=?").bind(&oid).fetch_one(&pool).await.unwrap();
    assert_eq!(state, ("pending".into(),None,8,1,0));
}

#[sqlx::test]
async fn order_workflow_history_failure_rolls_back_order_item_restore_and_stock() {
    let pool = pool().await;
    product(&pool, "p1", 10).await;
    let oid = order_id(&pool, "pending", None).await;
    add(&pool, &oid, "p1", 2, T1).await;
    sqlx::query("CREATE TRIGGER fail_cancel_history BEFORE INSERT ON order_status_history WHEN NEW.to_status='cancelled' BEGIN SELECT RAISE(ABORT,'forced'); END").execute(&pool).await.unwrap();
    assert!(order::cancel(&pool, &oid, None, T2).await.is_err());
    let state: (String,Option<String>,i64,i64,i64,i64) = sqlx::query_as("SELECT o.status,o.closed_at,p.stock,(SELECT COUNT(*) FROM order_items i WHERE i.order_id=o.id AND i.status='pending'),(SELECT COUNT(*) FROM inventory_movements WHERE movement_type='order_cancel_restore'),(SELECT COUNT(*) FROM order_status_history h WHERE h.order_id=o.id AND h.to_status='cancelled') FROM orders o JOIN products p ON p.id='p1' WHERE o.id=?").bind(&oid).fetch_one(&pool).await.unwrap();
    assert_eq!(state, ("pending".into(),None,8,1,0,0));
}

#[sqlx::test]
async fn order_workflow_transition_race_has_one_winner_for_twenty_rounds() {
    let (pool,path) = write_pool().await;
    product(&pool,"p1",100).await;
    for round in 0..20 {
        let oid = order_id(&pool,"pending",None).await;
        add(&pool,&oid,"p1",1,T1).await;
        let a_pool=pool.clone(); let a_oid=oid.clone();
        let b_pool=pool.clone(); let b_oid=oid.clone();
        let a=sqlx::__rt::spawn(async move { order::transition_status(&a_pool,&a_oid,"preparing",T2).await });
        let b=sqlx::__rt::spawn(async move { order::transition_status(&b_pool,&b_oid,"preparing",T2).await });
        let a=a.await; let b=b.await;
        assert_eq!(usize::from(a.is_ok())+usize::from(b.is_ok()),1,"round {round}");
        let status:String=sqlx::query_scalar("SELECT status FROM orders WHERE id=?").bind(&oid).fetch_one(&pool).await.unwrap();
        assert_eq!(status,"preparing");
    }
    remove(pool,path).await;
}

#[sqlx::test]
async fn order_workflow_cancel_racing_add_item_is_consistent_for_twenty_rounds() {
    let (pool,path)=write_pool().await;
    product(&pool,"p1",100).await;
    for round in 0..20 {
        let oid=order_id(&pool,"pending",None).await;
        add(&pool,&oid,"p1",1,T1).await;
        let cancel_pool=pool.clone(); let cancel_oid=oid.clone();
        let add_pool=pool.clone(); let add_oid=oid.clone();
        let cancel_task=sqlx::__rt::spawn(async move { order::cancel(&cancel_pool,&cancel_oid,None,T2).await });
        let add_task=sqlx::__rt::spawn(async move { order::add_item(&add_pool,&add_oid,"p1",1,None,T2).await });
        let cancelled=cancel_task.await; let added=add_task.await;
        assert!(cancelled.is_ok(),"round {round}");
        let detail=order::get(&pool,&oid).await.unwrap();
        assert_eq!(detail.order.status.as_str(),"cancelled");
        assert!(detail.items.iter().all(|entry|entry.status.as_str()=="cancelled"));
        if added.is_ok() { assert_eq!(detail.items.len(),2); } else { assert_eq!(detail.items.len(),1); }
        let restore:i64=sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements WHERE order_id=? AND movement_type='order_cancel_restore'").bind(&oid).fetch_one(&pool).await.unwrap();
        assert_eq!(restore,detail.items.len() as i64);
        ledger_is_contiguous(&pool,"p1").await;
    }
    remove(pool,path).await;
}

#[sqlx::test]
async fn order_workflow_cancel_racing_transition_is_consistent_for_twenty_rounds() {
    let (pool,path)=write_pool().await;
    product(&pool,"p1",100).await;
    for round in 0..20 {
        let oid=order_id(&pool,"pending",None).await;
        add(&pool,&oid,"p1",1,T1).await;
        let cancel_pool=pool.clone(); let cancel_oid=oid.clone();
        let transition_pool=pool.clone(); let transition_oid=oid.clone();
        let cancel_task=sqlx::__rt::spawn(async move { order::cancel(&cancel_pool,&cancel_oid,None,T2).await });
        let transition_task=sqlx::__rt::spawn(async move { order::transition_status(&transition_pool,&transition_oid,"preparing",T2).await });
        let cancel_result=cancel_task.await; let transition_result=transition_task.await;
        assert!(cancel_result.is_ok() || transition_result.is_ok(),"round {round}");
        let detail=order::get(&pool,&oid).await.unwrap();
        if detail.order.status.as_str()=="cancelled" {
            assert_eq!(detail.items[0].status.as_str(),"cancelled");
            ledger_is_contiguous(&pool,"p1").await;
        } else {
            assert_eq!(detail.order.status.as_str(),"preparing");
            assert_eq!(detail.items[0].status.as_str(),"preparing");
            assert!(cancel_result.is_err());
            assert!(transition_result.is_ok());
        }
    }
    remove(pool,path).await;
}
