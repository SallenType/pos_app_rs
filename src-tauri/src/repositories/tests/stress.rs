use crate::{
    error::AppError,
    models::{
        dining_table::NewDiningTable,
        order::{NewOrder, OrderType},
        product::NewProduct,
        transaction::{NewTransaction, NewTransactionItem},
    },
    services::{dining_table, order, product, transaction},
};
use super::{common::migrate_to, invariants::assert_all_invariants};
use sqlx::{SqlitePool, sqlite::{SqliteConnectOptions, SqlitePoolOptions}};
use std::{path::PathBuf, time::Duration};

const DATE: &str = "20261222";
const T: &str = "2026-12-22T12:00:00.000Z";

fn next_random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

async fn stress_pool(seed: u64) -> (SqlitePool, PathBuf, Vec<String>, Vec<String>) {
    let path = std::env::temp_dir().join(format!("pos-app-stress-{seed}-{}.sqlite", uuid::Uuid::new_v4()));
    let options = SqliteConnectOptions::new().filename(&path).create_if_missing(true).foreign_keys(true).busy_timeout(Duration::from_secs(15));
    let pool = SqlitePoolOptions::new().max_connections(12).connect_with(options).await.unwrap();
    migrate_to(&pool, 11).await;
    let mut products = Vec::new();
    for index in 0..3 {
        let created = product::create(&pool, NewProduct {
            name: format!("Stress menu {index}"), sku: None, barcode: None, price: 1000 + index, cost: Some(0),
            stock: Some(250), low_stock_threshold: Some(0), category_id: None,
        }).await.unwrap();
        products.push(created.id);
    }
    let mut tables = Vec::new();
    for index in 0..2 {
        tables.push(dining_table::create(&pool, NewDiningTable { label: format!("Stress meja {index}") }).await.unwrap().id);
    }
    (pool, path, products, tables)
}

async fn toggle_product(pool: &SqlitePool, id: &str) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE transaction_sequence_lock SET value=value WHERE id=1").execute(&mut *tx).await?;
    let changed = sqlx::query("UPDATE products SET is_active=1-is_active WHERE id=?").bind(id).execute(&mut *tx).await?;
    if changed.rows_affected() != 1 { return Err(AppError::NotFound("Produk tidak ditemukan".into())); }
    tx.commit().await?;
    Ok(())
}

async fn run_operation(
    operation: u64,
    rng: &mut u64,
    pool: &SqlitePool,
    products: &[String],
    tables: &[String],
    orders: &mut Vec<String>,
    items: &mut Vec<String>,
    worker: usize,
) -> Result<(), AppError> {
    let product_id = &products[(next_random(rng) as usize) % products.len()];
    let table_id = &tables[(next_random(rng) as usize) % tables.len()];
    let order_id = orders.get((next_random(rng) as usize) % orders.len().max(1));
    let item_id = items.get((next_random(rng) as usize) % items.len().max(1));
    match operation {
        0 => {
            let order_type = if next_random(rng) % 2 == 0 { OrderType::DineIn } else { OrderType::Takeaway };
            let created = order::create(pool, NewOrder {
                order_type,
                dining_table_id: (order_type == OrderType::DineIn).then(|| table_id.clone()),
                customer_name: (order_type == OrderType::Takeaway).then(|| format!("worker-{worker}")),
            }, DATE, T).await?;
            orders.push(created.order.id);
        }
        1 => {
            if let Some(oid) = order_id {
                let qty = (next_random(rng) % 3 + 1) as i64;
                let added = order::add_item(pool, oid, product_id, qty, Some("stress".into()), T).await?;
                if let Some(item) = added.items.last() { items.push(item.id.clone()); }
            }
        }
        2 => if let Some(oid) = order_id {
            let status = ["preparing", "ready", "served"][(next_random(rng) as usize) % 3];
            order::transition_status(pool, oid, status, T).await?;
        },
        3 => if let Some(iid) = item_id {
            let status = ["preparing", "ready", "served"][(next_random(rng) as usize) % 3];
            order::transition_item_status(pool, iid, status, T).await?;
        },
        4 => if let Some(iid) = item_id { order::cancel_item(pool, iid, Some("stress batal".into()), T).await?; },
        5 => if let Some(oid) = order_id { order::cancel(pool, oid, Some("stress batal".into()), T).await?; },
        6 => transaction::create(pool, NewTransaction {
            items: vec![NewTransactionItem { product_id: product_id.clone(), qty: (next_random(rng) % 3 + 1) as i64 }],
            discount: 0, paid: 1_000_000, payment_method: "cash".into(),
        }).await.map(|_| ())?,
        7 => crate::commands::products::adjust_stock_inner(pool, product_id, 1, "stress masuk".into(), "stock_in").await.map(|_| ())?,
        8 => crate::commands::products::adjust_stock_inner(pool, product_id, -1, "stress keluar".into(), "stock_out").await.map(|_| ())?,
        9 => {
            let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?").bind(product_id).fetch_one(pool).await?;
            product::stock_opname(pool, product_id, (stock + (next_random(rng) % 3) as i64).max(0), "stress opname").await?;
        }
        10 => dining_table::set_active(pool, table_id, next_random(rng) % 2 == 0).await.map(|_| ())?,
        _ => toggle_product(pool, product_id).await?,
    }
    Ok(())
}

#[sqlx::test]
async fn mixed_order_inventory_stress_is_deterministic_and_preserves_invariants() {
    for seed in [0x1357_u64, 0x2468, 0x5eed, 0xcafe, 0xdecafbad] {
        let (pool, path, products, tables) = stress_pool(seed).await;
        for round in 0..3 {
            let mut tasks = Vec::new();
            for worker in 0..8 {
                let pool = pool.clone();
                let products = products.clone();
                let tables = tables.clone();
                tasks.push(sqlx::__rt::spawn(async move {
                    let mut rng = seed ^ ((round as u64 + 1) << 32) ^ ((worker as u64 + 1) << 16);
                    let mut orders = Vec::new();
                    let mut items = Vec::new();
                    for step in 0..30 {
                        let operation = if step == 0 { 0 } else { next_random(&mut rng) % 12 };
                        if let Err(error) = run_operation(operation, &mut rng, &pool, &products, &tables, &mut orders, &mut items, worker).await {
                            if !matches!(error, AppError::Validation(_) | AppError::NotFound(_)) {
                                return Err(format!("seed={seed:#x}, round={round}, worker={worker}, step={step}, operation={operation}, error={error:?}"));
                            }
                        }
                    }
                    Ok::<(), String>(())
                }));
            }
            for task in tasks {
                task.await.unwrap_or_else(|failure| panic!("stress task failed for seed {seed:#x}: {failure}"));
            }
            assert_all_invariants(&pool).await.unwrap_or_else(|failure| panic!("invariant failure for seed {seed:#x}, round {round}: {failure}"));
        }
        pool.close().await;
        let _ = std::fs::remove_file(path);
    }
}
