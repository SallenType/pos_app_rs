use super::common::{migrate_to, test_pool};
use crate::{
    error::AppError,
    models::dining_table::{NewDiningTable, UpdateDiningTable},
    services::dining_table,
};
use sqlx::{SqlitePool, sqlite::{SqliteConnectOptions, SqlitePoolOptions}};
use std::time::Duration;

async fn dining_pool() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 8).await;
    pool
}

async fn create_table(pool: &SqlitePool, label: &str) -> crate::models::dining_table::DiningTable {
    dining_table::create(
        pool,
        NewDiningTable {
            label: label.to_owned(),
        },
    )
    .await
    .unwrap()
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

#[sqlx::test]
async fn dining_table_create_trims_label_defaults_active_and_sets_valid_timestamps() {
    let pool = dining_pool().await;
    let table = create_table(&pool, "  Meja A1  ").await;
    let timestamp_is_valid: i64 = sqlx::query_scalar(
        "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', ?) = ?",
    )
    .bind(&table.updated_at)
    .bind(&table.updated_at)
    .fetch_one(&pool)
    .await
    .unwrap();

    assert_eq!(table.label, "Meja A1");
    assert!(table.is_active);
    assert!(!table.updated_at.is_empty());
    assert_eq!(timestamp_is_valid, 1);
    assert!(!table.has_open_order);
}

#[sqlx::test]
async fn dining_table_create_validates_blank_and_length_boundaries() {
    let pool = dining_pool().await;
    let blank = dining_table::create(
        &pool,
        NewDiningTable { label: "  \t ".into() },
    )
    .await;
    let too_long = dining_table::create(
        &pool,
        NewDiningTable { label: "x".repeat(81) },
    )
    .await;
    let exact_limit = dining_table::create(
        &pool,
        NewDiningTable { label: "x".repeat(80) },
    )
    .await;

    assert!(matches!(blank, Err(AppError::Validation(_))));
    assert!(matches!(too_long, Err(AppError::Validation(_))));
    assert_eq!(exact_limit.unwrap().label.chars().count(), 80);
}

#[sqlx::test]
async fn dining_table_create_rejects_duplicate_labels_after_trim_and_case_fold() {
    let pool = dining_pool().await;
    create_table(&pool, " A1 ").await;
    let exact = dining_table::create(&pool, NewDiningTable { label: "A1".into() }).await;
    let different_case = dining_table::create(&pool, NewDiningTable { label: "a1".into() }).await;
    let edge_spaces = dining_table::create(&pool, NewDiningTable { label: "  A1  ".into() }).await;

    for result in [exact, different_case, edge_spaces] {
        let error = result.unwrap_err();
        assert!(error.to_string().contains("Label meja sudah dipakai"));
    }
}

#[sqlx::test]
async fn dining_table_get_returns_table_or_not_found() {
    let pool = dining_pool().await;
    let created = create_table(&pool, "A1").await;
    let found = dining_table::get(&pool, &created.id).await.unwrap();
    let missing = dining_table::get(&pool, "missing-table").await;

    assert_eq!(found.id, created.id);
    assert_eq!(found.label, "A1");
    assert!(matches!(missing, Err(AppError::NotFound(_))));
}

#[sqlx::test]
async fn dining_table_update_changes_label_timestamp_and_handles_duplicates_safely() {
    let pool = dining_pool().await;
    let first = create_table(&pool, "A1").await;
    let second = create_table(&pool, "B1").await;
    let update = dining_table::update(
        &pool,
        &first.id,
        UpdateDiningTable { label: " A2 ".into() },
    )
    .await
    .unwrap();
    assert_eq!(update.label, "A2");
    assert!(update.updated_at > first.updated_at);

    let duplicate = dining_table::update(
        &pool,
        &first.id,
        UpdateDiningTable { label: " b1 ".into() },
    )
    .await;
    assert!(matches!(duplicate, Err(AppError::Validation(message)) if message.contains("Label meja sudah dipakai")));
    let own_case_change = dining_table::update(
        &pool,
        &second.id,
        UpdateDiningTable { label: "b1".into() },
    )
    .await
    .unwrap();
    assert_eq!(own_case_change.label, "b1");
}

#[sqlx::test]
async fn dining_table_set_active_can_deactivate_and_reactivate_without_open_orders() {
    let pool = dining_pool().await;
    let created = create_table(&pool, "A1").await;
    let inactive = dining_table::set_active(&pool, &created.id, false)
        .await
        .unwrap();
    let active = dining_table::set_active(&pool, &created.id, true)
        .await
        .unwrap();

    assert!(!inactive.is_active);
    assert!(active.is_active);
    assert!(inactive.updated_at > created.updated_at);
    assert!(active.updated_at > inactive.updated_at);
}

#[sqlx::test]
async fn dining_table_set_active_rejects_each_open_order_status_and_allows_closed_orders() {
    let pool = dining_pool().await;
    for (index, status) in ["pending", "preparing", "ready", "served"].into_iter().enumerate() {
        let table = create_table(&pool, &format!("T{index}")).await;
        insert_order(
            &pool,
            &format!("order-{index}"),
            &format!("ORD-20261221-{:03}", index + 1),
            "dine_in",
            Some(&table.id),
            status,
            None,
        )
        .await;
        let denied = dining_table::set_active(&pool, &table.id, false).await;
        assert!(matches!(denied, Err(AppError::Validation(message)) if message.contains("pesanan terbuka")));

        sqlx::query("UPDATE orders SET status='cancelled' WHERE id=?")
            .bind(format!("order-{index}"))
            .execute(&pool)
            .await
            .unwrap();
        let inactive = dining_table::set_active(&pool, &table.id, false).await.unwrap();
        assert!(!inactive.is_active);
    }

    let closed = create_table(&pool, "C1").await;
    insert_order(&pool, "closed-order", "ORD-20261221-010", "dine_in", Some(&closed.id), "served", Some("2026-12-21T12:00:00Z")).await;
    assert!(!dining_table::set_active(&pool, &closed.id, false).await.unwrap().is_active);
}

#[sqlx::test]
async fn dining_table_has_open_order_matches_status_type_and_close_time_rules() {
    let pool = dining_pool().await;
    let pending = create_table(&pool, "P1").await;
    insert_order(&pool, "pending", "ORD-20261221-001", "dine_in", Some(&pending.id), "pending", None).await;
    assert!(dining_table::get(&pool, &pending.id).await.unwrap().has_open_order);

    let cancelled = create_table(&pool, "C1").await;
    insert_order(&pool, "cancelled", "ORD-20261221-002", "dine_in", Some(&cancelled.id), "cancelled", None).await;
    assert!(!dining_table::get(&pool, &cancelled.id).await.unwrap().has_open_order);

    let closed = create_table(&pool, "D1").await;
    insert_order(&pool, "closed", "ORD-20261221-003", "dine_in", Some(&closed.id), "served", Some("2026-12-21T12:00:00Z")).await;
    assert!(!dining_table::get(&pool, &closed.id).await.unwrap().has_open_order);

    insert_order(&pool, "takeaway", "ORD-20261221-004", "takeaway", None, "pending", None).await;
    assert!(!dining_table::get(&pool, &cancelled.id).await.unwrap().has_open_order);
}

#[sqlx::test]
async fn dining_table_list_filters_status_and_searches_case_insensitive_partial_labels() {
    let pool = dining_pool().await;
    create_table(&pool, "Alpha").await;
    create_table(&pool, "Beta").await;
    let inactive = create_table(&pool, "alpha corner").await;
    dining_table::set_active(&pool, &inactive.id, false).await.unwrap();

    let active = dining_table::page(&pool, None, Some(true), 1, 50, "label".into(), true)
        .await
        .unwrap();
    let inactive_page = dining_table::page(&pool, None, Some(false), 1, 50, "label".into(), true)
        .await
        .unwrap();
    let all = dining_table::page(&pool, None, None, 1, 50, "label".into(), true)
        .await
        .unwrap();
    let search = dining_table::page(&pool, Some("PHA cOr".into()), None, 1, 50, "label".into(), true)
        .await
        .unwrap();

    assert_eq!(active.total, 2);
    assert_eq!(inactive_page.total, 1);
    assert_eq!(all.total, 3);
    assert_eq!(search.total, 1);
    assert_eq!(search.items[0].label, "alpha corner");
}

#[sqlx::test]
async fn dining_table_list_sorting_is_allowlisted_and_unsafe_input_is_ignored() {
    let pool = dining_pool().await;
    create_table(&pool, "A").await;
    create_table(&pool, "B").await;
    create_table(&pool, "C").await;
    let ascending = dining_table::page(&pool, None, None, 1, 50, "label".into(), true)
        .await
        .unwrap();
    let descending = dining_table::page(&pool, None, None, 1, 50, "label".into(), false)
        .await
        .unwrap();
    let created = dining_table::page(&pool, None, None, 1, 50, "created_at".into(), false)
        .await
        .unwrap();
    let unsafe_sort = dining_table::page(
        &pool,
        None,
        None,
        1,
        50,
        "label; DROP TABLE dining_tables".into(),
        true,
    )
    .await
    .unwrap();
    let tables_still_exist: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM dining_tables")
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(ascending.items.iter().map(|row| row.label.as_str()).collect::<Vec<_>>(), vec!["A", "B", "C"]);
    assert_eq!(descending.items.iter().map(|row| row.label.as_str()).collect::<Vec<_>>(), vec!["C", "B", "A"]);
    assert_eq!(created.total, 3);
    assert_eq!(unsafe_sort.total, 3);
    assert_eq!(tables_still_exist, 3);
}

#[sqlx::test]
async fn dining_table_list_pagination_handles_first_last_out_of_range_and_limit_bounds() {
    let pool = dining_pool().await;
    for label in ["A", "B", "C"] {
        create_table(&pool, label).await;
    }
    let first = dining_table::page(&pool, None, None, 1, 2, "label".into(), true)
        .await
        .unwrap();
    let last = dining_table::page(&pool, None, None, 2, 2, "label".into(), true)
        .await
        .unwrap();
    let beyond = dining_table::page(&pool, None, None, 3, 2, "label".into(), true)
        .await
        .unwrap();
    let min_limit = dining_table::page(&pool, None, None, 1, 1, "label".into(), true)
        .await
        .unwrap();
    let max_limit = dining_table::page(&pool, None, None, 1, 200, "label".into(), true)
        .await
        .unwrap();

    assert_eq!(first.items.len(), 2);
    assert_eq!(last.items.len(), 1);
    assert!(beyond.items.is_empty());
    assert_eq!(min_limit.items.len(), 1);
    assert_eq!(max_limit.items.len(), 3);
    for invalid_limit in [0, -1, 201, i64::MAX] {
        assert!(matches!(
            dining_table::page(&pool, None, None, 1, invalid_limit, "label".into(), true).await,
            Err(AppError::Validation(_))
        ));
    }
}

#[sqlx::test]
async fn dining_table_update_trigger_failure_rolls_back_label_and_timestamp() {
    let pool = dining_pool().await;
    let table = create_table(&pool, "A1").await;
    sqlx::query(
        "CREATE TRIGGER fail_dining_table_label_update BEFORE UPDATE OF label ON dining_tables \
         BEGIN SELECT RAISE(ABORT,'forced update failure'); END",
    )
    .execute(&pool)
    .await
    .unwrap();
    let result = dining_table::update(
        &pool,
        &table.id,
        UpdateDiningTable { label: "A2".into() },
    )
    .await;
    let after = dining_table::get(&pool, &table.id).await.unwrap();

    assert!(result.is_err());
    assert_eq!(after.label, table.label);
    assert_eq!(after.updated_at, table.updated_at);
}

#[sqlx::test]
async fn dining_table_set_active_trigger_failure_rolls_back_active_state_and_timestamp() {
    let pool = dining_pool().await;
    let table = create_table(&pool, "A1").await;
    sqlx::query(
        "CREATE TRIGGER fail_dining_table_active_update BEFORE UPDATE OF is_active ON dining_tables \
         BEGIN SELECT RAISE(ABORT,'forced active failure'); END",
    )
    .execute(&pool)
    .await
    .unwrap();
    let result = dining_table::set_active(&pool, &table.id, false).await;
    let after = dining_table::get(&pool, &table.id).await.unwrap();

    assert!(result.is_err());
    assert!(after.is_active);
    assert_eq!(after.updated_at, table.updated_at);
}

#[sqlx::test]
async fn dining_table_deactivation_and_open_order_race_stays_consistent_for_twenty_rounds() {
    let path = std::env::temp_dir().join(format!(
        "pos-app-dining-race-{}.sqlite",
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
    migrate_to(&pool, 8).await;
    let table = create_table(&pool, "RACE").await;

    for round in 0..20 {
        let pool_a = pool.clone();
        let table_a = table.id.clone();
        let deactivate_a = sqlx::__rt::spawn(async move {
            dining_table::set_active(&pool_a, &table_a, false).await
        });
        let pool_b = pool.clone();
        let table_b = table.id.clone();
        let deactivate_b = sqlx::__rt::spawn(async move {
            dining_table::set_active(&pool_b, &table_b, false).await
        });
        let pool_order = pool.clone();
        let table_order = table.id.clone();
        let create_order = sqlx::__rt::spawn(async move {
            let mut tx = pool_order.begin().await.unwrap();
            sqlx::query("UPDATE transaction_sequence_lock SET value=value WHERE id=1")
                .execute(&mut *tx)
                .await
                .unwrap();
            let active: bool = sqlx::query_scalar("SELECT is_active FROM dining_tables WHERE id=?")
                .bind(&table_order)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            if active {
                let code = format!("ORD-20261221-{:03}", round + 1);
                sqlx::query(
                    "INSERT INTO orders (id,order_code,order_type,dining_table_id) \
                     VALUES (?,?, 'dine_in',?)",
                )
                .bind(format!("race-order-{round}"))
                .bind(code)
                .bind(&table_order)
                .execute(&mut *tx)
                .await
                .unwrap();
            }
            tx.commit().await.unwrap();
        });
        let result_a = deactivate_a.await;
        let result_b = deactivate_b.await;
        create_order.await;
        assert!(result_a.is_ok() || matches!(result_a, Err(AppError::Validation(_))));
        assert!(result_b.is_ok() || matches!(result_b, Err(AppError::Validation(_))));

        let (active, open_orders): (bool, i64) = sqlx::query_as(
            "SELECT t.is_active, (SELECT COUNT(*) FROM orders o WHERE o.dining_table_id=t.id \
             AND o.order_type='dine_in' AND o.status!='cancelled' AND o.closed_at IS NULL) \
             FROM dining_tables t WHERE t.id=?",
        )
        .bind(&table.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(active || open_orders == 0, "inactive table has an open order in round {round}");

        let mut cleanup = pool.begin().await.unwrap();
        sqlx::query("UPDATE transaction_sequence_lock SET value=value WHERE id=1")
            .execute(&mut *cleanup)
            .await
            .unwrap();
        sqlx::query("UPDATE orders SET status='cancelled' WHERE dining_table_id=?")
            .bind(&table.id)
            .execute(&mut *cleanup)
            .await
            .unwrap();
        sqlx::query("UPDATE dining_tables SET is_active=1 WHERE id=?")
            .bind(&table.id)
            .execute(&mut *cleanup)
            .await
            .unwrap();
        cleanup.commit().await.unwrap();
    }

    pool.close().await;
    let _ = std::fs::remove_file(path);
}
