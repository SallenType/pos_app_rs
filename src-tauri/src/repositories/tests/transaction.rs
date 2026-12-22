use super::common::migrated_pool;
use crate::{
    error::AppError,
    models::{product::NewProduct, transaction::{NewTransaction, NewTransactionItem}},
    services::{product, transaction},
};

fn checkout(product_id: &str, qty: i64, paid: i64) -> NewTransaction {
    NewTransaction {
        items: vec![NewTransactionItem {
            product_id: product_id.into(),
            qty,
        }],
        discount: 0,
        paid,
        payment_method: "cash".into(),
    }
}

async fn sale_product(pool: &sqlx::SqlitePool, name: &str, price: i64, stock: i64) -> String {
    product::create(
        pool,
        NewProduct {
            name: name.into(),
            sku: None,
            barcode: None,
            price,
            cost: Some(price / 2),
            stock: Some(stock),
            low_stock_threshold: Some(5),
            category_id: None,
        },
    )
    .await
    .unwrap()
    .id
}

#[sqlx::test]
async fn transaction_checkout_creates_correct_header_item_total_change_and_invoice() {
    let pool = migrated_pool().await;
    let product_id = sale_product(&pool, "Nasi Goreng", 25000, 10).await;
    let mut input = checkout(&product_id, 2, 50000);
    input.discount = 5000;
    input.payment_method = "qris".into();

    let created = transaction::create(&pool, input).await.unwrap();

    assert_eq!(created.subtotal, 50000);
    assert_eq!(created.discount, 5000);
    assert_eq!(created.total, 45000);
    assert_eq!(created.paid, 50000);
    assert_eq!(created.change_amount, 5000);
    assert_eq!(created.payment_method, "qris");
    assert!(created.invoice_no.starts_with("INV-"));
    assert_eq!(created.items.len(), 1);
    assert_eq!(created.items[0].product_id, product_id);
    assert_eq!(created.items[0].qty, 2);
    assert_eq!(created.items[0].line_total, 50000);

    let header: (String, i64, i64, i64, i64, i64, String) = sqlx::query_as(
        "SELECT invoice_no,subtotal,discount,total,paid,change_amount,payment_method \
         FROM transactions WHERE id=?",
    )
    .bind(&created.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(header, (created.invoice_no, 50000, 5000, 45000, 50000, 5000, "qris".into()));
}

#[sqlx::test]
async fn transaction_snapshots_product_name_and_price_from_database() {
    let pool = migrated_pool().await;
    let product_id = sale_product(&pool, "Nama Asli", 17000, 10).await;
    let created = transaction::create(&pool, checkout(&product_id, 2, 34000))
        .await
        .unwrap();
    sqlx::query("UPDATE products SET name='Nama Baru',price=99999 WHERE id=?")
        .bind(&product_id)
        .execute(&pool)
        .await
        .unwrap();

    let loaded = transaction::get(&pool, &created.id).await.unwrap();

    assert_eq!(loaded.items[0].product_name, "Nama Asli");
    assert_eq!(loaded.items[0].price, 17000);
    assert_eq!(loaded.items[0].line_total, 34000);
}

#[sqlx::test]
async fn transaction_sale_reduces_stock_through_sale_movement() {
    let pool = migrated_pool().await;
    let product_id = sale_product(&pool, "Menu", 10000, 9).await;
    transaction::create(&pool, checkout(&product_id, 4, 40000))
        .await
        .unwrap();

    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(&product_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let movement: (i64, String, i64, i64) = sqlx::query_as(
        "SELECT quantity_delta,movement_type,stock_before,stock_after \
         FROM inventory_movements WHERE product_id=? ORDER BY rowid DESC LIMIT 1",
    )
    .bind(&product_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(stock, 5);
    assert_eq!(movement, (-4, "sale".into(), 9, 5));
}

#[sqlx::test]
async fn transaction_insufficient_stock_rolls_back_header_item_ledger_and_stock() {
    let pool = migrated_pool().await;
    let product_id = sale_product(&pool, "Menu", 10000, 2).await;
    let result = transaction::create(&pool, checkout(&product_id, 3, 30000)).await;
    assert!(matches!(result, Err(AppError::Validation(_))));

    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(&product_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let headers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
        .fetch_one(&pool)
        .await
        .unwrap();
    let items: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transaction_items")
        .fetch_one(&pool)
        .await
        .unwrap();
    let sales: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_movements WHERE movement_type='sale'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!((stock, headers, items, sales), (2, 0, 0, 0));
}

#[sqlx::test]
async fn transaction_rejects_empty_cart() {
    let pool = migrated_pool().await;
    let input = NewTransaction {
        items: Vec::new(),
        discount: 0,
        paid: 0,
        payment_method: "cash".into(),
    };
    assert!(matches!(transaction::create(&pool, input).await, Err(AppError::Validation(_))));
}

#[sqlx::test]
async fn transaction_rejects_zero_or_negative_quantity() {
    let pool = migrated_pool().await;
    let product_id = sale_product(&pool, "Menu", 10000, 10).await;
    for qty in [0, -1] {
        assert!(matches!(
            transaction::create(&pool, checkout(&product_id, qty, 10000)).await,
            Err(AppError::Validation(_))
        ));
    }
}

#[sqlx::test]
async fn transaction_rejects_missing_and_inactive_products() {
    let pool = migrated_pool().await;
    assert!(matches!(
        transaction::create(&pool, checkout("missing", 1, 10000)).await,
        Err(AppError::NotFound(_))
    ));
    let product_id = sale_product(&pool, "Menu", 10000, 10).await;
    sqlx::query("UPDATE products SET is_active=0 WHERE id=?")
        .bind(&product_id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        transaction::create(&pool, checkout(&product_id, 1, 10000)).await,
        Err(AppError::NotFound(_))
    ));
}

#[sqlx::test]
async fn transaction_rejects_negative_discount_and_underpayment() {
    let pool = migrated_pool().await;
    let product_id = sale_product(&pool, "Menu", 10000, 10).await;
    let mut negative_discount = checkout(&product_id, 1, 10000);
    negative_discount.discount = -1;
    assert!(matches!(
        transaction::create(&pool, negative_discount).await,
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        transaction::create(&pool, checkout(&product_id, 1, 9999)).await,
        Err(AppError::Validation(_))
    ));
}

#[sqlx::test]
async fn transaction_accepts_every_supported_payment_method() {
    let pool = migrated_pool().await;
    let product_id = sale_product(&pool, "Menu", 1000, 10).await;

    for method in ["cash", "qris", "transfer", "card"] {
        let mut input = checkout(&product_id, 1, 1000);
        input.payment_method = method.into();
        let result = transaction::create(&pool, input).await.unwrap();
        assert_eq!(result.payment_method, method);
    }
}

#[sqlx::test]
async fn transaction_rejects_unknown_payment_method() {
    let pool = migrated_pool().await;
    let product_id = sale_product(&pool, "Menu", 1000, 10).await;
    let mut input = checkout(&product_id, 1, 1000);
    input.payment_method = "wallet-x".into();

    assert!(matches!(transaction::create(&pool, input).await, Err(AppError::Validation(_))));
}

#[sqlx::test]
async fn transaction_invoice_numbers_are_unique_and_sequential() {
    let pool = migrated_pool().await;
    let product_id = sale_product(&pool, "Menu", 1000, 10).await;
    let mut invoices = Vec::new();
    for _ in 0..3 {
        invoices.push(
            transaction::create(&pool, checkout(&product_id, 1, 1000))
                .await
                .unwrap()
                .invoice_no,
        );
    }
    invoices.sort();
    assert_eq!(invoices.len(), 3);
    assert_ne!(invoices[0], invoices[1]);
    assert_ne!(invoices[1], invoices[2]);
    let sequence: Vec<i64> = invoices
        .iter()
        .map(|invoice| invoice.rsplit('-').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(sequence, vec![1, 2, 3]);
}

pub(super) async fn concurrent_pool() -> (sqlx::SqlitePool, std::path::PathBuf) {
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::time::Duration;

    let path = std::env::temp_dir().join(format!(
        "pos-app-transaction-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(10));
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await
        .unwrap();
    super::common::migrate_to(&pool, 10).await;
    (pool, path)
}

pub(super) async fn remove_database(pool: sqlx::SqlitePool, path: &std::path::Path) {
    pool.close().await;
    let _ = std::fs::remove_file(path);
}

#[sqlx::test]
async fn transaction_concurrent_checkouts_allocate_unique_contiguous_invoices_for_twenty_rounds() {
    let (pool, path) = concurrent_pool().await;
    let product_id = sale_product(&pool, "Menu", 1000, 100).await;
    let mut invoices = Vec::new();

    for _round in 0..20 {
        let mut handles = Vec::new();
        for _ in 0..4 {
            let pool = pool.clone();
            let product_id = product_id.clone();
            handles.push(sqlx::__rt::spawn(async move {
                transaction::create(&pool, checkout(&product_id, 1, 1000))
                    .await
                    .map(|created| created.invoice_no)
            }));
        }
        for handle in handles {
            invoices.push(handle.await.unwrap());
        }
    }

    invoices.sort();
    invoices.dedup();
    assert_eq!(invoices.len(), 80);
    let sequence: Vec<i64> = invoices
        .iter()
        .map(|invoice| invoice.rsplit('-').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(sequence, (1..=80).collect::<Vec<_>>());
    remove_database(pool, &path).await;
}

#[sqlx::test]
async fn transaction_and_stock_opname_race_preserves_ledger_chain_for_twenty_rounds() {
    let (pool, path) = concurrent_pool().await;
    let product_id = sale_product(&pool, "Menu", 1000, 50).await;

    for _round in 0..20 {
        let current: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
            .bind(&product_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        let sale_pool = pool.clone();
        let sale_id = product_id.clone();
        let count_pool = pool.clone();
        let count_id = product_id.clone();
        let sale = sqlx::__rt::spawn(async move {
            transaction::create(&sale_pool, checkout(&sale_id, 1, 1000)).await
        });
        let opname = sqlx::__rt::spawn(async move {
            product::stock_opname(&count_pool, &count_id, current, "race opname").await
        });
        sale.await.unwrap();
        opname.await.unwrap();
    }

    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT stock_before,stock_after FROM inventory_movements \
         WHERE product_id=? ORDER BY rowid",
    )
    .bind(&product_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let stock: i64 = sqlx::query_scalar("SELECT stock FROM products WHERE id=?")
        .bind(&product_id)
        .fetch_one(&pool)
        .await
        .unwrap();

    for pair in rows.windows(2) {
        assert_eq!(pair[1].0, pair[0].1);
        assert!(pair[1].0 >= 0 && pair[1].1 >= 0);
    }
    assert_eq!(rows.last().unwrap().1, stock);
    remove_database(pool, &path).await;
}

#[sqlx::test]
async fn transaction_get_returns_header_and_items_and_not_found_for_missing_id() {
    let pool = migrated_pool().await;
    let product_id = sale_product(&pool, "Menu", 1000, 5).await;
    let created = transaction::create(&pool, checkout(&product_id, 2, 2000))
        .await
        .unwrap();

    let found = transaction::get(&pool, &created.id).await.unwrap();
    let by_invoice = transaction::get(&pool, &created.invoice_no).await.unwrap();
    let missing = transaction::get(&pool, "missing").await;

    assert_eq!(found.id, created.id);
    assert_eq!(found.items.len(), 1);
    assert_eq!(found.items[0].qty, 2);
    assert_eq!(by_invoice.id, created.id);
    assert!(matches!(missing, Err(AppError::NotFound(_))));
}

#[sqlx::test]
async fn transaction_list_supports_pagination_and_inclusive_from_exclusive_to_dates() {
    let pool = migrated_pool().await;
    let product_id = sale_product(&pool, "Menu", 1000, 10).await;
    let mut ids = Vec::new();
    for _ in 0..3 {
        ids.push(
            transaction::create(&pool, checkout(&product_id, 1, 1000))
                .await
                .unwrap()
                .id,
        );
    }
    for (id, date) in ids.iter().zip([
        "2025-01-01T10:00:00.000Z",
        "2025-01-02T10:00:00.000Z",
        "2025-01-03T10:00:00.000Z",
    ]) {
        sqlx::query("UPDATE transactions SET created_at=? WHERE id=?")
            .bind(date)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    }

    let first_page = transaction::list(&pool, 1, 1, None, None).await.unwrap();
    let second_page = transaction::list(&pool, 2, 1, None, None).await.unwrap();
    let date_range = transaction::list(
        &pool,
        1,
        20,
        Some("2025-01-02".into()),
        Some("2025-01-03".into()),
    )
    .await
    .unwrap();

    assert_eq!(first_page.len(), 1);
    assert_eq!(first_page[0].id, ids[2]);
    assert_eq!(second_page[0].id, ids[1]);
    assert_eq!(date_range.len(), 1);
    assert_eq!(date_range[0].id, ids[1]);
}

#[sqlx::test]
async fn transaction_list_rejects_invalid_date_format_and_reversed_range() {
    let pool = migrated_pool().await;

    assert!(matches!(
        transaction::list(&pool, 1, 20, Some("2025-1-01".into()), None).await,
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        transaction::list(
            &pool,
            1,
            20,
            Some("2025-02-01".into()),
            Some("2025-02-01".into()),
        )
        .await,
        Err(AppError::Validation(_))
    ));
}

#[sqlx::test]
async fn transaction_list_rejects_impossible_calendar_date() {
    let pool = migrated_pool().await;
    for date in ["2025-02-30", "2025-13-01", "2025-04-31", "2025-02-29"] {
        assert!(matches!(
            transaction::list(&pool, 1, 20, Some(date.into()), None).await,
            Err(AppError::Validation(_))
        ), "date should be rejected: {date}");
    }
}

#[sqlx::test]
async fn transaction_list_accepts_february_twenty_ninth_in_leap_years() {
    let pool = migrated_pool().await;
    for date in ["2024-02-29", "2000-02-29"] {
        assert!(transaction::list(&pool, 1, 20, Some(date.into()), None)
            .await
            .is_ok(), "date should be accepted: {date}");
    }
}

#[sqlx::test]
async fn transaction_list_rejects_february_twenty_ninth_in_century_non_leap_year() {
    let pool = migrated_pool().await;
    assert!(matches!(
        transaction::list(&pool, 1, 20, Some("1900-02-29".into()), None).await,
        Err(AppError::Validation(_))
    ));
}
