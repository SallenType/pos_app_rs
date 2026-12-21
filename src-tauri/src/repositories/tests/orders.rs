use super::common::{migrate_to, test_pool};
use crate::{
    error::AppError,
    models::order::{NewOrder, OrderStatus, OrderType},
    services::order,
};
use sqlx::{SqlitePool, sqlite::{SqliteConnectOptions, SqlitePoolOptions}};
use std::time::Duration;

const BUSINESS_DATE: &str = "20261221";
const TIMESTAMP: &str = "2026-12-21T10:30:00.000Z";

async fn orders_pool() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 8).await;
    pool
}

async fn create_order(
    pool: &SqlitePool,
    order_type: OrderType,
    dining_table_id: Option<&str>,
    customer_name: Option<&str>,
    business_date: &str,
    timestamp: &str,
) -> Result<crate::models::order::OrderDetail, AppError> {
    order::create(
        pool,
        NewOrder {
            order_type,
            dining_table_id: dining_table_id.map(str::to_owned),
            customer_name: customer_name.map(str::to_owned),
        },
        business_date,
        timestamp,
    )
    .await
}

async fn create_table(pool: &SqlitePool, id: &str, label: &str) {
    sqlx::query("INSERT INTO dining_tables (id,label) VALUES (?,?)")
        .bind(id)
        .bind(label)
        .execute(pool)
        .await
        .unwrap();
}

async fn insert_order(
    pool: &SqlitePool,
    id: &str,
    code: &str,
    order_type: &str,
    table_id: Option<&str>,
    status: &str,
    closed_at: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO orders (id,order_code,order_type,dining_table_id,status,closed_at) \
         VALUES (?,?,?,?,?,?)",
    )
    .bind(id)
    .bind(code)
    .bind(order_type)
    .bind(table_id)
    .bind(status)
    .bind(closed_at)
    .execute(pool)
    .await
    .unwrap();
}

async fn concurrent_pool() -> (SqlitePool, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!(
        "pos-app-orders-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(10));
    let pool = SqlitePoolOptions::new()
        .max_connections(12)
        .connect_with(options)
        .await
        .unwrap();
    migrate_to(&pool, 8).await;
    (pool, path)
}

#[sqlx::test]
async fn order_create_dine_in_sets_code_pending_zero_subtotal_and_initial_history() {
    let pool = orders_pool().await;
    create_table(&pool, "table-1", "A1").await;
    let created = create_order(
        &pool,
        OrderType::DineIn,
        Some("table-1"),
        None,
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await
    .unwrap();

    assert_eq!(created.order.order_code, "ORD-20261221-001");
    assert_eq!(created.order.status, OrderStatus::Pending);
    assert_eq!(created.order.subtotal, 0);
    assert!(created.order.closed_at.is_none());
    assert_eq!(created.dining_table_label.as_deref(), Some("A1"));
    assert!(created.items.is_empty());
    assert_eq!(created.status_history.len(), 1);
    assert!(created.status_history[0].from_status.is_none());
    assert_eq!(created.status_history[0].to_status, OrderStatus::Pending);
    assert_eq!(created.status_history[0].changed_at, TIMESTAMP);
}

#[sqlx::test]
async fn order_sequence_increments_resets_daily_and_keeps_numbers_over_999() {
    let pool = orders_pool().await;
    let first = create_order(&pool, OrderType::Takeaway, None, None, BUSINESS_DATE, TIMESTAMP)
        .await
        .unwrap();
    let second = create_order(&pool, OrderType::Takeaway, None, None, BUSINESS_DATE, TIMESTAMP)
        .await
        .unwrap();
    let next_day = create_order(&pool, OrderType::Takeaway, None, None, "20261222", TIMESTAMP)
        .await
        .unwrap();
    sqlx::query("INSERT INTO order_sequences (business_date,last_number) VALUES ('20261223',999)")
        .execute(&pool)
        .await
        .unwrap();
    let after_999 = create_order(&pool, OrderType::Takeaway, None, None, "20261223", TIMESTAMP)
        .await
        .unwrap();

    assert_eq!(first.order.order_code, "ORD-20261221-001");
    assert_eq!(second.order.order_code, "ORD-20261221-002");
    assert_eq!(next_day.order.order_code, "ORD-20261222-001");
    assert_eq!(after_999.order.order_code, "ORD-20261223-1000");
}

#[sqlx::test]
async fn order_takeaway_normalizes_optional_customer_name() {
    let pool = orders_pool().await;
    let unnamed = create_order(
        &pool,
        OrderType::Takeaway,
        None,
        None,
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await
    .unwrap();
    let blank = create_order(
        &pool,
        OrderType::Takeaway,
        None,
        Some("   "),
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await
    .unwrap();
    let named = create_order(
        &pool,
        OrderType::Takeaway,
        None,
        Some("  Dinda  "),
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await
    .unwrap();

    assert!(unnamed.order.customer_name.is_none());
    assert!(blank.order.customer_name.is_none());
    assert_eq!(named.order.customer_name.as_deref(), Some("Dinda"));
}

#[sqlx::test]
async fn order_type_requires_correct_table_presence() {
    let pool = orders_pool().await;
    create_table(&pool, "table-1", "A1").await;
    let dine_in_missing = create_order(
        &pool,
        OrderType::DineIn,
        None,
        None,
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await;
    let takeaway_with_table = create_order(
        &pool,
        OrderType::Takeaway,
        Some("table-1"),
        None,
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await;

    assert!(matches!(dine_in_missing, Err(AppError::Validation(_))));
    assert!(matches!(takeaway_with_table, Err(AppError::Validation(_))));
}

#[sqlx::test]
async fn order_create_rejects_missing_or_inactive_table() {
    let pool = orders_pool().await;
    let missing = create_order(
        &pool,
        OrderType::DineIn,
        Some("missing-table"),
        None,
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await;
    create_table(&pool, "inactive-table", "A1").await;
    sqlx::query("UPDATE dining_tables SET is_active=0 WHERE id='inactive-table'")
        .execute(&pool)
        .await
        .unwrap();
    let inactive = create_order(
        &pool,
        OrderType::DineIn,
        Some("inactive-table"),
        None,
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await;

    assert!(matches!(missing, Err(AppError::NotFound(message)) if message.contains("Meja tidak ditemukan")));
    assert!(matches!(inactive, Err(AppError::Validation(message)) if message.contains("Meja tidak aktif")));
}

#[sqlx::test]
async fn order_create_rejects_each_open_table_status_and_allows_cancelled_or_closed_order() {
    let pool = orders_pool().await;
    for (index, status) in ["pending", "preparing", "ready", "served"].into_iter().enumerate() {
        let table_id = format!("table-{index}");
        let order_id = format!("existing-{index}");
        create_table(&pool, &table_id, &format!("T{index}")).await;
        insert_order(
            &pool,
            &order_id,
            &format!("ORD-20261220-{:03}", index + 1),
            "dine_in",
            Some(&table_id),
            status,
            None,
        )
        .await;
        let denied = create_order(
            &pool,
            OrderType::DineIn,
            Some(&table_id),
            None,
            BUSINESS_DATE,
            TIMESTAMP,
        )
        .await;
        assert!(matches!(denied, Err(AppError::Validation(message)) if message.contains("Meja sudah memiliki pesanan terbuka")));

        sqlx::query("UPDATE orders SET status='cancelled' WHERE id=?")
            .bind(&order_id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(create_order(
            &pool,
            OrderType::DineIn,
            Some(&table_id),
            None,
            BUSINESS_DATE,
            TIMESTAMP,
        )
        .await
        .is_ok());
    }

    create_table(&pool, "closed-table", "C1").await;
    insert_order(
        &pool,
        "closed-order",
        "ORD-20261220-010",
        "dine_in",
        Some("closed-table"),
        "served",
        Some(TIMESTAMP),
    )
    .await;
    assert!(create_order(
        &pool,
        OrderType::DineIn,
        Some("closed-table"),
        None,
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await
    .is_ok());
}

#[sqlx::test]
async fn order_customer_name_enforces_120_character_limit() {
    let pool = orders_pool().await;
    let too_long = create_order(
        &pool,
        OrderType::Takeaway,
        None,
        Some(&"x".repeat(121)),
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await;
    let exact = create_order(
        &pool,
        OrderType::Takeaway,
        None,
        Some(&"x".repeat(120)),
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await
    .unwrap();

    assert!(matches!(too_long, Err(AppError::Validation(_))));
    assert_eq!(exact.order.customer_name.unwrap().chars().count(), 120);
}

#[sqlx::test]
async fn order_create_rolls_back_order_and_sequence_if_history_insert_fails() {
    let pool = orders_pool().await;
    sqlx::query(
        "CREATE TRIGGER fail_order_history BEFORE INSERT ON order_status_history \
         BEGIN SELECT RAISE(ABORT,'forced history failure'); END",
    )
    .execute(&pool)
    .await
    .unwrap();
    let result = create_order(
        &pool,
        OrderType::Takeaway,
        None,
        None,
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await;
    let orders: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM orders")
        .fetch_one(&pool)
        .await
        .unwrap();
    let sequences: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM order_sequences")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert!(result.is_err());
    assert_eq!(orders, 0);
    assert_eq!(sequences, 0);
}

#[sqlx::test]
async fn order_get_returns_table_history_and_empty_items_or_not_found() {
    let pool = orders_pool().await;
    create_table(&pool, "table-1", "A1").await;
    let created = create_order(
        &pool,
        OrderType::DineIn,
        Some("table-1"),
        None,
        BUSINESS_DATE,
        TIMESTAMP,
    )
    .await
    .unwrap();
    let loaded = order::get(&pool, &created.order.id).await.unwrap();
    let missing = order::get(&pool, "missing-order").await;

    assert_eq!(loaded.dining_table_label.as_deref(), Some("A1"));
    assert!(loaded.items.is_empty());
    assert_eq!(loaded.status_history.len(), 1);
    assert_eq!(loaded.status_history[0].to_status, OrderStatus::Pending);
    assert!(matches!(missing, Err(AppError::NotFound(_))));
}

#[sqlx::test]
async fn order_list_applies_status_type_table_and_business_date_filters_and_search() {
    let pool = orders_pool().await;
    create_table(&pool, "table-1", "A1").await;
    let yesterday = create_order(&pool, OrderType::Takeaway, None, Some("Sari"), "20261220", TIMESTAMP)
        .await.unwrap();
    let today = create_order(&pool, OrderType::DineIn, Some("table-1"), Some("Ayu"), "20261221", TIMESTAMP)
        .await.unwrap();
    let tomorrow = create_order(&pool, OrderType::Takeaway, None, Some("Budi"), "20261222", TIMESTAMP)
        .await.unwrap();
    sqlx::query("UPDATE orders SET status='ready' WHERE id=?")
        .bind(&tomorrow.order.id)
        .execute(&pool)
        .await
        .unwrap();

    let by_status = order::list(&pool, Some(OrderStatus::Ready), None, None, None, None, None, 1, 50, "created_at".into(), true).await.unwrap();
    let by_type = order::list(&pool, None, Some(OrderType::DineIn), None, None, None, None, 1, 50, "created_at".into(), true).await.unwrap();
    let by_table = order::list(&pool, None, None, Some("table-1".into()), None, None, None, 1, 50, "created_at".into(), true).await.unwrap();
    let by_dates = order::list(&pool, None, None, None, Some("2026-12-21".into()), Some("2026-12-23".into()), None, 1, 50, "created_at".into(), true).await.unwrap();
    let by_code = order::list(&pool, None, None, None, None, None, Some("ORD-20261221".into()), 1, 50, "created_at".into(), true).await.unwrap();
    let by_name = order::list(&pool, None, None, None, None, None, Some("bUd".into()), 1, 50, "created_at".into(), true).await.unwrap();

    assert_eq!(by_status.total, 1);
    assert_eq!(by_type.total, 1);
    assert_eq!(by_table.total, 1);
    assert_eq!(by_dates.total, 2);
    assert_eq!(by_code.total, 1);
    assert_eq!(by_name.total, 1);
    assert_eq!(by_name.items[0].order.id, tomorrow.order.id);
    assert_eq!(by_table.items[0].dining_table_label.as_deref(), Some("A1"));
    assert_ne!(yesterday.order.id, today.order.id);
}

#[sqlx::test]
async fn order_list_sorting_is_allowlisted_and_unsafe_input_is_ignored() {
    let pool = orders_pool().await;
    let late = create_order(&pool, OrderType::Takeaway, None, None, "20261221", "2026-12-21T12:00:00.000Z").await.unwrap();
    let early = create_order(&pool, OrderType::Takeaway, None, None, "20261220", "2026-12-20T12:00:00.000Z").await.unwrap();
    let code_ascending = order::list(&pool, None, None, None, None, None, None, 1, 50, "order_code".into(), true).await.unwrap();
    let code_descending = order::list(&pool, None, None, None, None, None, None, 1, 50, "order_code".into(), false).await.unwrap();
    let status_sort = order::list(&pool, None, None, None, None, None, None, 1, 50, "status".into(), true).await.unwrap();
    let unsafe_sort = order::list(&pool, None, None, None, None, None, None, 1, 50, "order_code; DROP TABLE orders".into(), true).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM orders").fetch_one(&pool).await.unwrap();

    assert_eq!(code_ascending.items[0].order.order_code, "ORD-20261220-001");
    assert_eq!(code_descending.items[0].order.order_code, "ORD-20261221-001");
    assert_eq!(status_sort.total, 2);
    assert_eq!(unsafe_sort.total, 2);
    assert_eq!(count, 2);
    assert_ne!(late.order.id, early.order.id);
}

#[sqlx::test]
async fn order_list_pagination_handles_first_last_out_of_range_and_limit_bounds() {
    let pool = orders_pool().await;
    for day in ["20261220", "20261221", "20261222"] {
        create_order(&pool, OrderType::Takeaway, None, None, day, TIMESTAMP)
            .await
            .unwrap();
    }
    let first = order::list(&pool, None, None, None, None, None, None, 1, 2, "order_code".into(), true).await.unwrap();
    let last = order::list(&pool, None, None, None, None, None, None, 2, 2, "order_code".into(), true).await.unwrap();
    let beyond = order::list(&pool, None, None, None, None, None, None, 3, 2, "order_code".into(), true).await.unwrap();
    let min_limit = order::list(&pool, None, None, None, None, None, None, 1, 1, "order_code".into(), true).await.unwrap();
    let max_limit = order::list(&pool, None, None, None, None, None, None, 1, 200, "order_code".into(), true).await.unwrap();

    assert_eq!(first.items.len(), 2);
    assert_eq!(last.items.len(), 1);
    assert!(beyond.items.is_empty());
    assert_eq!(min_limit.items.len(), 1);
    assert_eq!(max_limit.items.len(), 3);
    for limit in [0, -1, 201, i64::MAX] {
        assert!(matches!(order::list(&pool, None, None, None, None, None, None, 1, limit, "created_at".into(), true).await, Err(AppError::Validation(_))));
    }
}

#[sqlx::test]
async fn order_list_rejects_invalid_calendar_dates_and_reversed_range() {
    let pool = orders_pool().await;
    for invalid in ["2025-02-30", "2025-13-01", "2025-04-31", "2025-02-29"] {
        assert!(matches!(
            order::list(&pool, None, None, None, Some(invalid.into()), None, None, 1, 50, "created_at".into(), true).await,
            Err(AppError::Validation(_))
        ));
    }
    assert!(matches!(
        order::list(&pool, None, None, None, Some("2026-12-22".into()), Some("2026-12-21".into()), None, 1, 50, "created_at".into(), true).await,
        Err(AppError::Validation(_))
    ));
}

#[sqlx::test]
async fn order_list_open_returns_only_open_orders_oldest_first() {
    let pool = orders_pool().await;
    let oldest = create_order(&pool, OrderType::Takeaway, None, None, "20261221", "2026-12-21T10:00:00.000Z").await.unwrap();
    let next = create_order(&pool, OrderType::Takeaway, None, None, "20261221", "2026-12-21T11:00:00.000Z").await.unwrap();
    let cancelled = create_order(&pool, OrderType::Takeaway, None, None, "20261221", "2026-12-21T12:00:00.000Z").await.unwrap();
    let closed = create_order(&pool, OrderType::Takeaway, None, None, "20261221", "2026-12-21T13:00:00.000Z").await.unwrap();
    sqlx::query("UPDATE orders SET status='cancelled' WHERE id=?").bind(&cancelled.order.id).execute(&pool).await.unwrap();
    sqlx::query("UPDATE orders SET closed_at=? WHERE id=?").bind(TIMESTAMP).bind(&closed.order.id).execute(&pool).await.unwrap();
    let open = order::list_open(&pool).await.unwrap();

    assert_eq!(open.len(), 2);
    assert_eq!(open[0].order.id, oldest.order.id);
    assert_eq!(open[1].order.id, next.order.id);
}

#[sqlx::test]
async fn order_sequence_concurrent_twenty_orders_are_contiguous_for_twenty_rounds() {
    let (pool, path) = concurrent_pool().await;
    let mut all_codes = Vec::new();
    for _round in 0..20 {
        let mut tasks = Vec::new();
        for _ in 0..20 {
            let task_pool = pool.clone();
            tasks.push(sqlx::__rt::spawn(async move {
                create_order(
                    &task_pool,
                    OrderType::Takeaway,
                    None,
                    None,
                    BUSINESS_DATE,
                    TIMESTAMP,
                )
                .await
            }));
        }
        for task in tasks {
            all_codes.push(task.await.unwrap().order.order_code);
        }
        let mut sequence_numbers: Vec<i64> = all_codes
            .iter()
            .map(|code| code.rsplit('-').next().unwrap().parse().unwrap())
            .collect();
        sequence_numbers.sort_unstable();
        assert_eq!(sequence_numbers, (1..=all_codes.len() as i64).collect::<Vec<_>>());
    }
    pool.close().await;
    let _ = std::fs::remove_file(path);
}

#[sqlx::test]
async fn order_same_table_concurrent_create_has_one_winner_for_twenty_rounds() {
    let (pool, path) = concurrent_pool().await;
    create_table(&pool, "race-table", "R1").await;
    for round in 0..20 {
        let pool_a = pool.clone();
        let task_a = sqlx::__rt::spawn(async move {
            create_order(&pool_a, OrderType::DineIn, Some("race-table"), None, BUSINESS_DATE, TIMESTAMP).await
        });
        let pool_b = pool.clone();
        let task_b = sqlx::__rt::spawn(async move {
            create_order(&pool_b, OrderType::DineIn, Some("race-table"), None, BUSINESS_DATE, TIMESTAMP).await
        });
        let result_a = task_a.await;
        let result_b = task_b.await;
        let successes = usize::from(result_a.is_ok()) + usize::from(result_b.is_ok());
        assert_eq!(successes, 1, "round {round}");
        let failure = if let Err(error) = result_a { error } else { result_b.unwrap_err() };
        assert!(failure.to_string().contains("Meja sudah memiliki pesanan terbuka"));
        let open: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM orders WHERE dining_table_id='race-table' \
             AND order_type='dine_in' AND status!='cancelled' AND closed_at IS NULL",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(open, 1);
        sqlx::query("UPDATE orders SET status='cancelled' WHERE dining_table_id='race-table'")
            .execute(&pool)
            .await
            .unwrap();
    }
    pool.close().await;
    let _ = std::fs::remove_file(path);
}
