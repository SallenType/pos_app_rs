use sqlx::SqlitePool;
use crate::{
    models::{order::{NewOrder, OrderType}, product::NewProduct},
    services::{order, product},
};
use super::common::{migrate_to, test_pool};

const DATE: &str = "20261222";
const T1: &str = "2026-12-22T10:00:00.000Z";
const T2: &str = "2026-12-22T10:01:00.000Z";

async fn fixture() -> (SqlitePool, String, String) {
    let pool = test_pool().await;
    migrate_to(&pool, 9).await;
    let created_product = product::create(&pool, NewProduct {
        name: "Menu uji".into(), sku: None, barcode: None, price: 100, cost: Some(0),
        stock: Some(10), low_stock_threshold: Some(0), category_id: None,
    }).await.unwrap();
    let created_order = order::create(&pool, NewOrder {
        order_type: OrderType::Takeaway, dining_table_id: None, customer_name: Some("Pelanggan".into()),
    }, DATE, T1).await.unwrap();
    let item = order::add_item(&pool, &created_order.order.id, &created_product.id, 2, None, T2).await.unwrap();
    (pool, created_product.id, item.items[0].id.clone())
}

pub async fn assert_all_invariants(pool: &SqlitePool) -> Result<(), String> {
    let bad_stock: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM products p WHERE p.stock < 0 OR NOT EXISTS ( \
         SELECT 1 FROM inventory_movements m WHERE m.product_id=p.id) OR p.stock != ( \
         SELECT m.stock_after FROM inventory_movements m WHERE m.product_id=p.id ORDER BY m.rowid DESC LIMIT 1)",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    if bad_stock != 0 { return Err(format!("Invariant a: stok produk tidak cocok dengan movement terakhir ({bad_stock})")); }
    let broken_chain: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM (SELECT stock_before, LAG(stock_after) OVER (PARTITION BY product_id ORDER BY rowid) AS previous_after \
         FROM inventory_movements) WHERE previous_after IS NOT NULL AND stock_before != previous_after",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    if broken_chain != 0 { return Err(format!("Invariant a: rantai ledger terputus ({broken_chain})")); }
    let negative_movement: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_movements WHERE stock_before < 0 OR stock_after < 0",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    if negative_movement != 0 { return Err(format!("Invariant a: ledger berisi stok negatif ({negative_movement})")); }

    let bad_subtotal: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM orders o WHERE o.status!='cancelled' AND o.subtotal != \
         COALESCE((SELECT SUM(i.line_total) FROM order_items i WHERE i.order_id=o.id AND i.status!='cancelled'),0)",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    if bad_subtotal != 0 { return Err(format!("Invariant b: subtotal tidak cocok ({bad_subtotal})")); }

    let duplicate_restore: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM (SELECT order_item_id FROM inventory_movements WHERE movement_type='order_cancel_restore' GROUP BY order_item_id HAVING COUNT(*)>1)",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    let bad_restore: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_movements m JOIN order_items i ON i.id=m.order_item_id \
         WHERE m.movement_type='order_cancel_restore' AND i.status!='cancelled'",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    if duplicate_restore + bad_restore != 0 { return Err(format!("Invariant c: restore ganda atau item belum cancelled ({})", duplicate_restore + bad_restore)); }

    let duplicate_table: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM (SELECT dining_table_id FROM orders WHERE order_type='dine_in' AND status!='cancelled' AND closed_at IS NULL GROUP BY dining_table_id HAVING COUNT(*)>1)",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    if duplicate_table != 0 { return Err(format!("Invariant d: beberapa order terbuka pada meja ({duplicate_table})")); }

    let bad_order_history: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM orders o WHERE o.status != (SELECT h.to_status FROM order_status_history h WHERE h.order_id=o.id ORDER BY h.rowid DESC LIMIT 1)",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    let bad_item_history: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM order_items i WHERE i.status != (SELECT h.to_status FROM order_item_status_history h WHERE h.order_item_id=i.id ORDER BY h.rowid DESC LIMIT 1)",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    if bad_order_history + bad_item_history != 0 { return Err(format!("Invariant e: status berbeda dari history terakhir ({})", bad_order_history + bad_item_history)); }

    let has_tx_order_id: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('transactions') WHERE name='order_id'",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    let has_closure_table: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='order_closure_history'",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    let bad_closure: i64 = if has_closure_table > 0 {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM orders o WHERE (o.status='cancelled' AND (o.closed_at IS NULL OR EXISTS(SELECT 1 FROM order_items i WHERE i.order_id=o.id AND i.status!='cancelled'))) \
             OR (o.status!='cancelled' AND o.closed_at IS NOT NULL AND NOT (o.status='served' AND (EXISTS(SELECT 1 FROM transactions t WHERE t.order_id=o.id AND t.source='order') OR EXISTS(SELECT 1 FROM order_closure_history c WHERE c.order_id=o.id))))",
        ).fetch_one(pool).await.map_err(|error| error.to_string())?
    } else if has_tx_order_id > 0 {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM orders o WHERE (o.status='cancelled' AND (o.closed_at IS NULL OR EXISTS(SELECT 1 FROM order_items i WHERE i.order_id=o.id AND i.status!='cancelled'))) \
             OR (o.status!='cancelled' AND o.closed_at IS NOT NULL AND NOT (o.status='served' AND EXISTS(SELECT 1 FROM transactions t WHERE t.order_id=o.id AND t.source='order')))",
        ).fetch_one(pool).await.map_err(|error| error.to_string())?
    } else {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM orders o WHERE (o.status='cancelled' AND (o.closed_at IS NULL OR EXISTS(SELECT 1 FROM order_items i WHERE i.order_id=o.id AND i.status!='cancelled'))) \
             OR (o.status!='cancelled' AND o.closed_at IS NOT NULL)",
        ).fetch_one(pool).await.map_err(|error| error.to_string())?
    };
    if bad_closure != 0 { return Err(format!("Invariant f: status order dan penutupan tidak cocok ({bad_closure})")); }

    if has_closure_table > 0 {
        let both_paid_and_closed: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM orders o WHERE EXISTS(SELECT 1 FROM transactions t WHERE t.order_id=o.id AND t.source='order') \
             AND EXISTS(SELECT 1 FROM order_closure_history c WHERE c.order_id=o.id)",
        ).fetch_one(pool).await.map_err(|error| error.to_string())?;
        if both_paid_and_closed != 0 {
            return Err(format!("Invariant h: order memiliki transaksi bayar sekaligus closure tanpa bayar ({both_paid_and_closed})"));
        }
        let orphan_closure: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM order_closure_history c JOIN orders o ON o.id=c.order_id \
             WHERE o.status!='served' OR o.closed_at IS NULL",
        ).fetch_one(pool).await.map_err(|error| error.to_string())?;
        if orphan_closure != 0 {
            return Err(format!("Invariant h: order_closure_history menunjuk order belum closed/served ({orphan_closure})"));
        }
    }

    let bad_sequence: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM (SELECT substr(order_code,5,8) AS business_date,COUNT(*) AS amount, \
         MIN(CAST(substr(order_code,14) AS INTEGER)) AS first_number,MAX(CAST(substr(order_code,14) AS INTEGER)) AS last_number \
         FROM orders GROUP BY substr(order_code,5,8) HAVING first_number!=1 OR last_number!=amount)",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    let duplicate_code: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM (SELECT order_code FROM orders GROUP BY order_code HAVING COUNT(*)>1)",
    ).fetch_one(pool).await.map_err(|error| error.to_string())?;
    if bad_sequence + duplicate_code != 0 { return Err(format!("Invariant g: kode order duplikat atau sequence berlubang ({})", bad_sequence + duplicate_code)); }
    Ok(())
}

#[sqlx::test]
async fn invariant_checker_detects_stock_mismatch() {
    let (pool, product_id, _) = fixture().await;
    assert_all_invariants(&pool).await.unwrap();
    sqlx::query("UPDATE products SET stock=stock+1 WHERE id=?").bind(product_id).execute(&pool).await.unwrap();
    assert!(assert_all_invariants(&pool).await.unwrap_err().contains("Invariant a"));
}

#[sqlx::test]
async fn invariant_checker_detects_subtotal_mismatch() {
    let (pool, _, item_id) = fixture().await;
    let order_id: String = sqlx::query_scalar("SELECT order_id FROM order_items WHERE id=?").bind(item_id).fetch_one(&pool).await.unwrap();
    sqlx::query("UPDATE orders SET subtotal=subtotal+1 WHERE id=?").bind(order_id).execute(&pool).await.unwrap();
    assert!(assert_all_invariants(&pool).await.unwrap_err().contains("Invariant b"));
}

#[sqlx::test]
async fn invariant_checker_detects_restore_for_active_item() {
    let (pool, product_id, item_id) = fixture().await;
    let order_id: String = sqlx::query_scalar("SELECT order_id FROM order_items WHERE id=?").bind(&item_id).fetch_one(&pool).await.unwrap();
    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?").bind(&product_id).fetch_one(&pool).await.unwrap();
    sqlx::query("INSERT INTO inventory_movements(id,product_id,order_id,order_item_id,quantity_delta,reason,movement_type,stock_before,stock_after) VALUES('bad-restore',?,?,?,1,'uji','order_cancel_restore',?,?)")
        .bind(product_id).bind(order_id).bind(item_id).bind(stock).bind(stock+1).execute(&pool).await.unwrap();
    assert!(assert_all_invariants(&pool).await.unwrap_err().contains("Invariant c"));
}

#[sqlx::test]
async fn invariant_checker_detects_two_open_orders_on_one_table() {
    let pool = test_pool().await;
    migrate_to(&pool, 9).await;
    let table = crate::services::dining_table::create(&pool, crate::models::dining_table::NewDiningTable { label: "Meja uji".into() }).await.unwrap();
    order::create(&pool, NewOrder { order_type: OrderType::DineIn, dining_table_id: Some(table.id.clone()), customer_name: None }, DATE, T1).await.unwrap();
    sqlx::query("DROP INDEX idx_orders_one_open_per_table").execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO orders(id,order_code,order_type,dining_table_id,status) VALUES('second','ORD-20261222-002','dine_in',?,'pending')")
        .bind(table.id).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO order_status_history(id,order_id,from_status,to_status,changed_at) VALUES('second-history','second',NULL,'pending',?)")
        .bind(T2).execute(&pool).await.unwrap();
    assert!(assert_all_invariants(&pool).await.unwrap_err().contains("Invariant d"));
}

#[sqlx::test]
async fn invariant_checker_detects_status_without_matching_history() {
    let (pool, _, item_id) = fixture().await;
    let order_id: String = sqlx::query_scalar("SELECT order_id FROM order_items WHERE id=?").bind(&item_id).fetch_one(&pool).await.unwrap();
    sqlx::query("UPDATE orders SET status='preparing' WHERE id=?").bind(&order_id).execute(&pool).await.unwrap();
    assert!(assert_all_invariants(&pool).await.unwrap_err().contains("Invariant e"));
    sqlx::query("UPDATE orders SET status='pending' WHERE id=?").bind(&order_id).execute(&pool).await.unwrap();
    sqlx::query("UPDATE order_items SET status='ready' WHERE id=?").bind(item_id).execute(&pool).await.unwrap();
    assert!(assert_all_invariants(&pool).await.unwrap_err().contains("Invariant e"));
}

#[sqlx::test]
async fn invariant_checker_detects_bad_closed_at() {
    let (pool, _, item_id) = fixture().await;
    let order_id: String = sqlx::query_scalar("SELECT order_id FROM order_items WHERE id=?").bind(item_id).fetch_one(&pool).await.unwrap();
    sqlx::query("UPDATE orders SET closed_at=? WHERE id=?").bind(T2).bind(order_id).execute(&pool).await.unwrap();
    assert!(assert_all_invariants(&pool).await.unwrap_err().contains("Invariant f"));
}

#[sqlx::test]
async fn invariant_checker_detects_order_sequence_gap() {
    let (pool, _, _) = fixture().await;
    let second = order::create(&pool, NewOrder { order_type: OrderType::Takeaway, dining_table_id: None, customer_name: None }, DATE, T2).await.unwrap();
    sqlx::query("UPDATE orders SET order_code='ORD-20261222-003' WHERE id=?").bind(second.order.id).execute(&pool).await.unwrap();
    assert!(assert_all_invariants(&pool).await.unwrap_err().contains("Invariant g"));
}
