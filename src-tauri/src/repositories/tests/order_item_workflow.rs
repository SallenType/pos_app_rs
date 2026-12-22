use super::common::{migrate_to, test_pool};
use crate::{error::AppError, models::order::{NewOrder, OrderType}, services::order};
use sqlx::{SqlitePool, sqlite::{SqliteConnectOptions, SqlitePoolOptions}};
use std::{path::PathBuf, time::Duration};

const DAY: &str = "20261222";
const T0: &str = "2026-12-22T10:00:00.000Z";
const T1: &str = "2026-12-22T10:01:00.000Z";
const T2: &str = "2026-12-22T10:02:00.000Z";
const T3: &str = "2026-12-22T10:03:00.000Z";

async fn pool() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 9).await;
    pool
}

async fn product(pool: &SqlitePool, id: &str, stock: i64) {
    sqlx::query("INSERT INTO categories(id,name) VALUES('item-workflow-cat','Workflow')")
        .execute(pool).await.unwrap();
    sqlx::query("INSERT INTO products(id,category_id,name,sku,price,cost,stock) VALUES(?,'item-workflow-cat','Menu',?,100,40,?)")
        .bind(id).bind(format!("SKU-{id}")).bind(stock).execute(pool).await.unwrap();
}

async fn create_order(pool: &SqlitePool, status: &str) -> String {
    let detail = order::create(pool, NewOrder { order_type: OrderType::Takeaway, dining_table_id: None, customer_name: None }, DAY, T0).await.unwrap();
    if status != "pending" {
        sqlx::query("UPDATE orders SET status=? WHERE id=?").bind(status).bind(&detail.order.id).execute(pool).await.unwrap();
    }
    detail.order.id
}

async fn add(pool: &SqlitePool, order_id: &str, qty: i64, time: &str) -> String {
    let detail = order::add_item(pool, order_id, "p1", qty, None, time).await.unwrap();
    detail.items.iter().max_by_key(|item| item.created_at.clone()).unwrap().id.clone()
}

async fn write_pool() -> (SqlitePool, PathBuf) {
    let path = std::env::temp_dir().join(format!("pos-item-workflow-{}.sqlite", uuid::Uuid::new_v4()));
    let options = SqliteConnectOptions::new().filename(&path).create_if_missing(true).foreign_keys(true).busy_timeout(Duration::from_secs(10));
    let pool = SqlitePoolOptions::new().max_connections(12).connect_with(options).await.unwrap();
    migrate_to(&pool, 9).await;
    (pool, path)
}

async fn remove(pool: SqlitePool, path: PathBuf) {
    pool.close().await;
    let _ = std::fs::remove_file(path);
}

async fn assert_ledger(pool: &SqlitePool) {
    let rows: Vec<(i64,i64)> = sqlx::query_as("SELECT stock_before,stock_after FROM inventory_movements WHERE product_id='p1' ORDER BY rowid").fetch_all(pool).await.unwrap();
    for pair in rows.windows(2) { assert_eq!(pair[1].0,pair[0].1); }
    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id='p1'").fetch_one(pool).await.unwrap();
    assert_eq!(rows.last().unwrap().1,stock);
    assert!(rows.iter().all(|(before,after)| *before>=0 && *after>=0));
}

#[sqlx::test]
async fn order_item_workflow_transition_each_step_records_history_without_changing_order() {
    let pool=pool().await; product(&pool,"p1",10).await;
    let oid=create_order(&pool,"preparing").await; let iid=add(&pool,&oid,1,T1).await;
    let before:String=sqlx::query_scalar("SELECT updated_at FROM orders WHERE id=?").bind(&oid).fetch_one(&pool).await.unwrap();
    for (to,at) in [("preparing",T1),("ready",T2),("served",T3)] {
        let detail=order::transition_item_status(&pool,&iid,to,at).await.unwrap();
        assert_eq!(detail.order.status.as_str(),"preparing");
        assert_eq!(detail.items[0].status.as_str(),to);
    }
    let detail=order::get(&pool,&oid).await.unwrap();
    assert_eq!(detail.item_status_history.iter().filter(|row|row.order_item_id==iid).count(),4);
    assert_eq!(detail.item_status_history.last().unwrap().to_status.as_str(),"served");
    assert!(detail.order.updated_at>before);
}

#[sqlx::test]
async fn order_item_workflow_rejects_invalid_transitions_cancelled_items_orders_and_pending_order() {
    let pool=pool().await; product(&pool,"p1",20).await;
    let pending_order=create_order(&pool,"pending").await; let pending_item=add(&pool,&pending_order,1,T1).await;
    for to in ["ready","served","pending","cancelled","unknown"] {
        assert!(matches!(order::transition_item_status(&pool,&pending_item,to,T2).await,Err(AppError::Validation(_))),"{to}");
    }
    assert!(matches!(order::transition_item_status(&pool,&pending_item,"preparing",T2).await,Err(AppError::Validation(message)) if message=="Pesanan belum diproses"));
    let oid=create_order(&pool,"preparing").await; let iid=add(&pool,&oid,1,T1).await;
    order::transition_item_status(&pool,&iid,"preparing",T2).await.unwrap();
    for to in ["pending","preparing","served"] {
        assert!(matches!(order::transition_item_status(&pool,&iid,to,T2).await,Err(AppError::Validation(_))),"{to}");
    }
    let cancelled_item=add(&pool,&oid,1,T2).await;
    order::cancel_item(&pool,&cancelled_item,None,T3).await.unwrap();
    assert!(matches!(order::transition_item_status(&pool,&cancelled_item,"preparing",T3).await,Err(AppError::Validation(_))));
    let cancelled_order=create_order(&pool,"preparing").await; let cancelled_order_item=add(&pool,&cancelled_order,1,T1).await;
    order::cancel(&pool,&cancelled_order,Some("batal".into()),T2).await.unwrap();
    assert!(matches!(order::transition_item_status(&pool,&cancelled_order_item,"preparing",T3).await,Err(AppError::Validation(_))));
    let closed=create_order(&pool,"ready").await; let closed_item=add(&pool,&closed,1,T1).await;
    sqlx::query("UPDATE orders SET closed_at=? WHERE id=?").bind(T2).bind(&closed).execute(&pool).await.unwrap();
    assert!(matches!(order::transition_item_status(&pool,&closed_item,"preparing",T3).await,Err(AppError::Validation(_))));
}

#[sqlx::test]
async fn order_item_workflow_late_item_on_served_order_can_advance_and_ready_order_can_finish() {
    let pool=pool().await; product(&pool,"p1",20).await;
    let served=create_order(&pool,"served").await; let late=add(&pool,&served,1,T1).await;
    for (status,at) in [("preparing",T1),("ready",T2),("served",T3)] {
        let detail=order::transition_item_status(&pool,&late,status,at).await.unwrap();
        assert_eq!(detail.order.status.as_str(),"served");
    }
    let ready=create_order(&pool,"ready").await; let iid=add(&pool,&ready,1,T1).await;
    order::transition_item_status(&pool,&iid,"preparing",T1).await.unwrap();
    let detail=order::transition_item_status(&pool,&iid,"ready",T2).await.unwrap();
    assert_eq!(detail.order.status.as_str(),"ready");
    let finished=order::transition_status(&pool,&ready,"served",T3).await.unwrap();
    assert_eq!(finished.order.status.as_str(),"served");
    assert_eq!(finished.items[0].status.as_str(),"served");
}

#[sqlx::test]
async fn order_item_workflow_cancel_pending_restores_once_subtracts_subtotal_and_writes_history() {
    let pool=pool().await; product(&pool,"p1",10).await;
    let oid=create_order(&pool,"pending").await; let iid=add(&pool,&oid,3,T1).await;
    let detail=order::cancel_item(&pool,&iid,None,T2).await.unwrap();
    let movement:(i64,i64,i64,String,String)=sqlx::query_as("SELECT quantity_delta,stock_before,stock_after,order_id,order_item_id FROM inventory_movements WHERE movement_type='order_cancel_restore'").fetch_one(&pool).await.unwrap();
    assert_eq!(movement,(3,7,10,oid.clone(),iid.clone()));
    assert_eq!(detail.order.subtotal,0); assert_eq!(detail.items[0].line_total,300);
    assert_eq!(detail.items[0].status.as_str(),"cancelled");
    let history=detail.item_status_history.iter().find(|row|row.order_item_id==iid && row.to_status.as_str()=="cancelled").unwrap();
    assert_eq!(history.from_status.unwrap().as_str(),"pending");
    assert!(order::cancel_item(&pool,&iid,None,T3).await.is_err());
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT COUNT(*) FROM inventory_movements WHERE movement_type='order_cancel_restore'").fetch_one(&pool).await.unwrap(),1);
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT stock FROM products WHERE id='p1'").fetch_one(&pool).await.unwrap(),10);
}

#[sqlx::test]
async fn order_item_workflow_cancel_preparing_and_ready_requires_reason_and_does_not_restore_stock() {
    let pool=pool().await; product(&pool,"p1",20).await;
    let preparing_order=create_order(&pool,"preparing").await; let preparing=add(&pool,&preparing_order,2,T1).await;
    order::transition_item_status(&pool,&preparing,"preparing",T2).await.unwrap();
    assert!(order::cancel_item(&pool,&preparing,None,T3).await.is_err());
    assert!(order::cancel_item(&pool,&preparing,Some("  ".into()),T3).await.is_err());
    let ready_order=create_order(&pool,"ready").await; let ready=add(&pool,&ready_order,2,T1).await;
    order::transition_item_status(&pool,&ready,"preparing",T2).await.unwrap();
    order::transition_item_status(&pool,&ready,"ready",T3).await.unwrap();
    assert!(order::cancel_item(&pool,&ready,None,T3).await.is_err());
    assert!(order::cancel_item(&pool,&ready,Some("x".repeat(201)),T3).await.is_err());
    assert!(order::cancel_item(&pool,&preparing,Some("alasan".into()),T3).await.is_ok());
    let exact="x".repeat(200);
    let cancelled=order::cancel_item(&pool,&ready,Some(exact.clone()),T3).await.unwrap();
    assert_eq!(cancelled.item_status_history.iter().find(|row|row.order_item_id==ready && row.to_status.as_str()=="cancelled").unwrap().reason.as_deref(),Some(exact.as_str()));
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT stock FROM products WHERE id='p1'").fetch_one(&pool).await.unwrap(),16);
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT COUNT(*) FROM inventory_movements WHERE movement_type='order_cancel_restore'").fetch_one(&pool).await.unwrap(),0);
}

#[sqlx::test]
async fn order_item_workflow_rejects_served_cancel_and_second_cancel() {
    let pool=pool().await; product(&pool,"p1",10).await;
    let oid=create_order(&pool,"served").await; let iid=add(&pool,&oid,1,T1).await;
    order::transition_item_status(&pool,&iid,"preparing",T1).await.unwrap();
    order::transition_item_status(&pool,&iid,"ready",T2).await.unwrap();
    order::transition_item_status(&pool,&iid,"served",T3).await.unwrap();
    assert!(matches!(order::cancel_item(&pool,&iid,Some("alasan".into()),T3).await,Err(AppError::Validation(_))));
    let pending=add(&pool,&oid,1,T3).await;
    order::cancel_item(&pool,&pending,None,T3).await.unwrap();
    assert!(matches!(order::cancel_item(&pool,&pending,None,T3).await,Err(AppError::Validation(_))));
}

#[sqlx::test]
async fn order_item_workflow_cancel_restore_succeeds_after_product_is_inactive() {
    let pool=pool().await; product(&pool,"p1",9).await;
    let oid=create_order(&pool,"pending").await; let iid=add(&pool,&oid,4,T1).await;
    sqlx::query("UPDATE products SET is_active=0 WHERE id='p1'").execute(&pool).await.unwrap();
    order::cancel_item(&pool,&iid,None,T2).await.unwrap();
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT stock FROM products WHERE id='p1'").fetch_one(&pool).await.unwrap(),9);
    assert_ledger(&pool).await;
}

#[sqlx::test]
async fn order_item_workflow_cancel_last_item_leaves_order_open_and_empty_pending_cannot_start() {
    let pool=pool().await; product(&pool,"p1",10).await;
    let oid=create_order(&pool,"pending").await; let iid=add(&pool,&oid,2,T1).await;
    let detail=order::cancel_item(&pool,&iid,None,T2).await.unwrap();
    assert_eq!(detail.order.status.as_str(),"pending"); assert_eq!(detail.order.subtotal,0);
    assert!(detail.items.is_empty() || detail.items.iter().all(|item|item.status.as_str()=="cancelled"));
    assert!(order::list_open(&pool).await.unwrap().iter().any(|entry|entry.order.id==oid));
    assert!(matches!(order::transition_status(&pool,&oid,"preparing",T3).await,Err(AppError::Validation(message)) if message=="Pesanan belum memiliki item"));
}

#[sqlx::test]
async fn order_item_workflow_subtotal_and_ledger_stay_consistent_through_mixed_operations() {
    let pool=pool().await; product(&pool,"p1",30).await;
    let oid=create_order(&pool,"pending").await;
    let first=add(&pool,&oid,2,T1).await; let second=add(&pool,&oid,3,T2).await;
    order::cancel_item(&pool,&first,None,T2).await.unwrap();
    order::transition_status(&pool,&oid,"preparing",T3).await.unwrap();
    order::transition_item_status(&pool,&second,"ready",T3).await.unwrap();
    let active_total:i64=sqlx::query_scalar("SELECT COALESCE(SUM(line_total),0) FROM order_items WHERE order_id=? AND status!='cancelled'").bind(&oid).fetch_one(&pool).await.unwrap();
    let subtotal:i64=sqlx::query_scalar("SELECT subtotal FROM orders WHERE id=?").bind(&oid).fetch_one(&pool).await.unwrap();
    assert_eq!(subtotal,active_total);
    order::cancel(&pool,&oid,Some("tutup".into()),T3).await.unwrap();
    ledger_is_contiguous_after_close(&pool).await;
}

async fn ledger_is_contiguous_after_close(pool:&SqlitePool) { assert_ledger(pool).await; }

#[sqlx::test]
async fn order_item_workflow_cancel_order_does_not_restore_previously_cancelled_item_again() {
    let pool=pool().await; product(&pool,"p1",10).await;
    let oid=create_order(&pool,"pending").await; let first=add(&pool,&oid,2,T1).await; let second=add(&pool,&oid,3,T2).await;
    order::cancel_item(&pool,&first,None,T2).await.unwrap();
    order::cancel(&pool,&oid,None,T3).await.unwrap();
    let restored:Vec<(String,i64)>=sqlx::query_as("SELECT order_item_id,quantity_delta FROM inventory_movements WHERE movement_type='order_cancel_restore' ORDER BY rowid").fetch_all(&pool).await.unwrap();
    assert_eq!(restored,vec![(first,2),(second,3)]);
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT stock FROM products WHERE id='p1'").fetch_one(&pool).await.unwrap(),10);
}

#[sqlx::test]
async fn order_item_workflow_restore_failure_rolls_back_item_subtotal_stock_ledger_and_history() {
    let pool=pool().await; product(&pool,"p1",10).await;
    let oid=create_order(&pool,"pending").await; let iid=add(&pool,&oid,2,T1).await;
    sqlx::query("CREATE TRIGGER fail_item_restore BEFORE INSERT ON inventory_movements WHEN NEW.movement_type='order_cancel_restore' BEGIN SELECT RAISE(ABORT,'forced'); END").execute(&pool).await.unwrap();
    assert!(order::cancel_item(&pool,&iid,None,T2).await.is_err());
    let state:(String,i64,i64,i64,i64)=sqlx::query_as("SELECT i.status,o.subtotal,p.stock,(SELECT COUNT(*) FROM inventory_movements WHERE movement_type='order_cancel_restore'),(SELECT COUNT(*) FROM order_item_status_history WHERE order_item_id=? AND to_status='cancelled') FROM order_items i JOIN orders o ON o.id=i.order_id JOIN products p ON p.id=i.product_id WHERE i.id=?").bind(&iid).bind(&iid).fetch_one(&pool).await.unwrap();
    assert_eq!(state,("pending".into(),200,8,0,0));
}

#[sqlx::test]
async fn order_item_workflow_history_failure_rolls_back_item_subtotal_stock_and_restore() {
    let pool=pool().await; product(&pool,"p1",10).await;
    let oid=create_order(&pool,"pending").await; let iid=add(&pool,&oid,2,T1).await;
    sqlx::query("CREATE TRIGGER fail_item_cancel_history BEFORE INSERT ON order_item_status_history WHEN NEW.to_status='cancelled' BEGIN SELECT RAISE(ABORT,'forced'); END").execute(&pool).await.unwrap();
    assert!(order::cancel_item(&pool,&iid,None,T2).await.is_err());
    let state:(String,i64,i64,i64,i64)=sqlx::query_as("SELECT i.status,o.subtotal,p.stock,(SELECT COUNT(*) FROM inventory_movements WHERE movement_type='order_cancel_restore'),(SELECT COUNT(*) FROM order_item_status_history WHERE order_item_id=? AND to_status='cancelled') FROM order_items i JOIN orders o ON o.id=i.order_id JOIN products p ON p.id=i.product_id WHERE i.id=?").bind(&iid).bind(&iid).fetch_one(&pool).await.unwrap();
    assert_eq!(state,("pending".into(),200,8,0,0));
}

#[sqlx::test]
async fn order_item_workflow_double_cancel_race_restores_once_for_twenty_rounds() {
    let (pool,path)=write_pool().await; product(&pool,"p1",100).await;
    for round in 0..20 {
        let oid=create_order(&pool,"pending").await; let iid=add(&pool,&oid,1,T1).await;
        let a_pool=pool.clone(); let a_id=iid.clone(); let b_pool=pool.clone(); let b_id=iid.clone();
        let a=sqlx::__rt::spawn(async move {order::cancel_item(&a_pool,&a_id,None,T2).await});
        let b=sqlx::__rt::spawn(async move {order::cancel_item(&b_pool,&b_id,None,T2).await});
        let a=a.await;let b=b.await;
        assert_eq!(usize::from(a.is_ok())+usize::from(b.is_ok()),1,"round {round}");
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT COUNT(*) FROM inventory_movements WHERE order_item_id=? AND movement_type='order_cancel_restore'").bind(&iid).fetch_one(&pool).await.unwrap(),1);
    }
    assert_ledger(&pool).await;remove(pool,path).await;
}

#[sqlx::test]
async fn order_item_workflow_cancel_item_races_transition_consistently_for_twenty_rounds() {
    let (pool,path)=write_pool().await; product(&pool,"p1",100).await;
    for round in 0..20 {
        let stock_before:i64=sqlx::query_scalar("SELECT stock FROM products WHERE id='p1'").fetch_one(&pool).await.unwrap();
        let oid=create_order(&pool,"preparing").await;let iid=add(&pool,&oid,1,T1).await;
        let cancel_pool=pool.clone();let cancel_id=iid.clone();let move_pool=pool.clone();let move_id=iid.clone();
        let cancel=sqlx::__rt::spawn(async move {order::cancel_item(&cancel_pool,&cancel_id,None,T2).await});
        let trans=sqlx::__rt::spawn(async move {order::transition_item_status(&move_pool,&move_id,"preparing",T2).await});
        let cancel=cancel.await;let trans=trans.await;
        assert!(cancel.is_ok() ^ trans.is_ok(),"round {round}");
        let detail=order::get(&pool,&oid).await.unwrap();
        let stock_after:i64=sqlx::query_scalar("SELECT stock FROM products WHERE id='p1'").fetch_one(&pool).await.unwrap();
        if cancel.is_ok() {assert_eq!(detail.items[0].status.as_str(),"cancelled");assert_eq!(stock_after,stock_before);}
        else {assert_eq!(detail.items[0].status.as_str(),"preparing");assert_eq!(stock_after,stock_before-1);}
        assert_ledger(&pool).await;
    }
    remove(pool,path).await;
}

#[sqlx::test]
async fn order_item_workflow_cancel_item_races_cancel_order_without_double_restore_for_twenty_rounds() {
    let (pool,path)=write_pool().await;product(&pool,"p1",100).await;
    for round in 0..20 {
        let oid=create_order(&pool,"pending").await;let iid=add(&pool,&oid,1,T1).await;
        let item_pool=pool.clone();let item_id=iid.clone();let order_pool=pool.clone();let order_id=oid.clone();
        let item_cancel=sqlx::__rt::spawn(async move {order::cancel_item(&item_pool,&item_id,None,T2).await});
        let order_cancel=sqlx::__rt::spawn(async move {order::cancel(&order_pool,&order_id,None,T2).await});
        let item_cancel=item_cancel.await;let order_cancel=order_cancel.await;
        assert!(item_cancel.is_ok() || order_cancel.is_ok(),"round {round}");
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT COUNT(*) FROM inventory_movements WHERE order_item_id=? AND movement_type='order_cancel_restore'").bind(&iid).fetch_one(&pool).await.unwrap(),1);
        let status:String=sqlx::query_scalar("SELECT status FROM orders WHERE id=?").bind(&oid).fetch_one(&pool).await.unwrap();
        if order_cancel.is_ok(){assert_eq!(status,"cancelled");}
        assert_ledger(&pool).await;
    }
    remove(pool,path).await;
}

#[sqlx::test]
async fn order_item_workflow_add_races_cancel_item_without_subtotal_or_stock_drift_for_twenty_rounds() {
    let (pool,path)=write_pool().await;product(&pool,"p1",200).await;
    for round in 0..20 {
        let oid=create_order(&pool,"pending").await;let old=add(&pool,&oid,2,T1).await;
        let add_pool=pool.clone();let add_oid=oid.clone();let cancel_pool=pool.clone();let cancel_id=old.clone();
        let adding=sqlx::__rt::spawn(async move {order::add_item(&add_pool,&add_oid,"p1",3,None,T2).await});
        let cancelling=sqlx::__rt::spawn(async move {order::cancel_item(&cancel_pool,&cancel_id,None,T2).await});
        adding.await.expect("add failed in its AppResult");
        cancelling.await.expect("cancel failed in its AppResult");
        let active_total:i64=sqlx::query_scalar("SELECT COALESCE(SUM(line_total),0) FROM order_items WHERE order_id=? AND status!='cancelled'").bind(&oid).fetch_one(&pool).await.unwrap();
        let subtotal:i64=sqlx::query_scalar("SELECT subtotal FROM orders WHERE id=?").bind(&oid).fetch_one(&pool).await.unwrap();
        assert_eq!(active_total,subtotal,"round {round}");assert_ledger(&pool).await;
    }
    remove(pool,path).await;
}
