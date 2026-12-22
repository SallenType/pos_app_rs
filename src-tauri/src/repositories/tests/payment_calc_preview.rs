use super::common::{create_category, create_product, migrate_to, test_pool};
use crate::{
    error::AppError,
    models::{
        discount::{DiscountType, NewDiscount},
        store_settings::UpdateStoreSettings,
    },
    services::{
        payment,
        payment_calc::{DiscountInput, MAX_BPS, MAX_MONEY, OrderTotals, calculate_order_totals},
        settings,
    },
};
use sqlx::SqlitePool;

const TODAY: &str = "2026-12-22";

async fn pool_v10() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 11).await;
    pool
}

async fn configure_store(pool: &SqlitePool, service_rate_bps: i64, tax_rate_bps: i64) {
    settings::update_store_settings(
        pool,
        UpdateStoreSettings {
            store_name: "Warung Tes".into(),
            address: None,
            phone: None,
            tax_rate_bps,
            service_rate_bps,
            paper_width_mm: Some(58),
            characters_per_line: Some(32),
            receipt_footer: None,
        },
    )
    .await
    .unwrap();
}

async fn seed_order_with_items(
    pool: &SqlitePool,
    order_id: &str,
    order_code: &str,
    order_status: &str,
    closed_at: Option<&str>,
    items: &[(&str, i64, &str)],
) {
    let cat_exists: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM categories WHERE id = 'calc-cat'")
            .fetch_one(pool)
            .await
            .unwrap();
    if cat_exists == 0 {
        create_category(pool, "calc-cat", "Makanan").await;
        create_product(pool, "calc-prod", "calc-cat", 50).await;
    }
    sqlx::query(
        "INSERT INTO orders (id, order_code, order_type, dining_table_id, status, subtotal, closed_at) \
         VALUES (?, ?, 'takeaway', NULL, ?, 0, ?)",
    )
    .bind(order_id)
    .bind(order_code)
    .bind(order_status)
    .bind(closed_at)
    .execute(pool)
    .await
    .unwrap();
    let mut subtotal = 0i64;
    for (item_id, line_total, status) in items {
        sqlx::query(
            "INSERT INTO order_items (id, order_id, product_id, product_name, unit_price, qty, line_total, status) \
             VALUES (?, ?, 'calc-prod', 'Menu', ?, 1, ?, ?)",
        )
        .bind(item_id)
        .bind(order_id)
        .bind(line_total)
        .bind(line_total)
        .bind(status)
        .execute(pool)
        .await
        .unwrap();
        if *status != "cancelled" {
            subtotal += *line_total;
        }
    }
    sqlx::query("UPDATE orders SET subtotal = ? WHERE id = ?")
        .bind(subtotal)
        .bind(order_id)
        .execute(pool)
        .await
        .unwrap();
}

#[test]
fn calculate_order_totals_matches_all_seven_design_examples() {
    let assert_invariant = |t: &OrderTotals| {
        assert_eq!(t.discounted_subtotal, t.subtotal - t.discount_amount);
        assert_eq!(t.tax_base, t.discounted_subtotal + t.service_charge);
        assert_eq!(t.total, t.discounted_subtotal + t.service_charge + t.tax_amount);
    };

    // 1. Tanpa diskon, pajak, dan service
    let t1 = calculate_order_totals(10_000, None, 0, 0).unwrap();
    assert_eq!((t1.discount_amount, t1.service_charge, t1.tax_base, t1.tax_amount, t1.total), (0, 0, 10_000, 0, 10_000));
    assert_invariant(&t1);

    // 2. Service saja 5%
    let t2 = calculate_order_totals(10_000, None, 500, 0).unwrap();
    assert_eq!((t2.discount_amount, t2.service_charge, t2.tax_base, t2.tax_amount, t2.total), (0, 500, 10_500, 0, 10_500));
    assert_invariant(&t2);

    // 3. Pajak saja 11%
    let t3 = calculate_order_totals(10_000, None, 0, 1100).unwrap();
    assert_eq!((t3.discount_amount, t3.service_charge, t3.tax_base, t3.tax_amount, t3.total), (0, 0, 10_000, 1_100, 11_100));
    assert_invariant(&t3);

    // 4. Diskon nominal 1.000
    let t4 = calculate_order_totals(
        10_000,
        Some(DiscountInput {
            discount_type: DiscountType::Fixed,
            value: 1_000,
        }),
        0,
        0,
    )
    .unwrap();
    assert_eq!((t4.discount_amount, t4.discounted_subtotal, t4.service_charge, t4.tax_amount, t4.total), (1_000, 9_000, 0, 0, 9_000));
    assert_invariant(&t4);

    // 5. Diskon persen 2,5% + service 5% + pajak 11% atas 10.001
    let t5 = calculate_order_totals(
        10_001,
        Some(DiscountInput {
            discount_type: DiscountType::Percent,
            value: 250,
        }),
        500,
        1_100,
    )
    .unwrap();
    assert_eq!(t5.discount_amount, 250);
    assert_eq!(t5.discounted_subtotal, 9_751);
    assert_eq!(t5.service_charge, 488);
    assert_eq!(t5.tax_base, 10_239);
    assert_eq!(t5.tax_amount, 1_126);
    assert_eq!(t5.total, 11_365);
    assert_invariant(&t5);

    // 6. Setengah rupiah pada diskon: 1 * 50% = 0,5 -> 1
    let t6 = calculate_order_totals(
        1,
        Some(DiscountInput {
            discount_type: DiscountType::Percent,
            value: 5_000,
        }),
        0,
        0,
    )
    .unwrap();
    assert_eq!((t6.discount_amount, t6.discounted_subtotal, t6.total), (1, 0, 0));
    assert_invariant(&t6);

    // 7. Setengah rupiah pada pajak: 1 * 50% = 0,5 -> 1
    let t7 = calculate_order_totals(1, None, 0, 5_000).unwrap();
    assert_eq!((t7.tax_base, t7.tax_amount, t7.total), (1, 1, 2));
    assert_invariant(&t7);
}

#[test]
fn calculate_order_totals_handles_half_up_service_zero_full_discount_bounds_and_errors() {
    // Exact half-up on service charge: 1 * 50% = 0.5 -> 1
    let svc_half = calculate_order_totals(1, None, 5_000, 0).unwrap();
    assert_eq!((svc_half.service_charge, svc_half.tax_base, svc_half.total), (1, 2, 2));

    // Subtotal 0 with 0 and 100% rates
    let zero = calculate_order_totals(0, None, 0, 0).unwrap();
    assert_eq!(zero.total, 0);
    let zero_max_rates = calculate_order_totals(0, None, MAX_BPS, MAX_BPS).unwrap();
    assert_eq!(zero_max_rates.total, 0);

    // 100% discount makes total 0 even with 100% service & tax
    let full_disc = calculate_order_totals(
        50_000,
        Some(DiscountInput {
            discount_type: DiscountType::Percent,
            value: MAX_BPS,
        }),
        MAX_BPS,
        MAX_BPS,
    )
    .unwrap();
    assert_eq!((full_disc.discount_amount, full_disc.total), (50_000, 0));

    // Large value right at MAX_MONEY without extra charges succeeds
    let max_ok = calculate_order_totals(MAX_MONEY, None, 0, 0).unwrap();
    assert_eq!(max_ok.total, MAX_MONEY);

    // Large value where service/tax pushes past MAX_MONEY is rejected
    assert!(matches!(
        calculate_order_totals(MAX_MONEY, None, 1, 0),
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        calculate_order_totals(MAX_MONEY, None, 0, 1),
        Err(AppError::Validation(_))
    ));
    assert!(matches!(
        calculate_order_totals(MAX_MONEY + 1, None, 0, 0),
        Err(AppError::Validation(_))
    ));

    // Fixed discount exceeding subtotal is rejected (not silently clamped)
    assert!(matches!(
        calculate_order_totals(
            10_000,
            Some(DiscountInput {
                discount_type: DiscountType::Fixed,
                value: 10_001,
            }),
            0,
            0,
        ),
        Err(AppError::Validation(_))
    ));

    // Invalid rates / negative values rejected
    assert!(calculate_order_totals(-1, None, 0, 0).is_err());
    assert!(calculate_order_totals(100, None, -1, 0).is_err());
    assert!(calculate_order_totals(100, None, MAX_BPS + 1, 0).is_err());
    assert!(calculate_order_totals(100, None, 0, MAX_BPS + 1).is_err());
    assert!(calculate_order_totals(
        100,
        Some(DiscountInput {
            discount_type: DiscountType::Percent,
            value: MAX_BPS + 1,
        }),
        0,
        0,
    )
    .is_err());
}

#[sqlx::test]
async fn preview_order_payment_reports_all_blocking_reasons_and_unconfigured_store() {
    let pool = pool_v10().await;

    // Store initially unconfigured: preview must still succeed and report is_store_configured = false
    seed_order_with_items(
        &pool,
        "ord-ready-pay",
        "ORD-20261222-001",
        "served",
        None,
        &[("i-1", 10_000, "served"), ("i-2", 5_000, "cancelled")],
    )
    .await;
    let preview_unconf = payment::preview_order_payment(&pool, "ord-ready-pay", None, TODAY)
        .await
        .unwrap();
    assert!(!preview_unconf.is_store_configured);
    assert!(preview_unconf.can_pay);
    assert_eq!(preview_unconf.blocking_reason, None);
    // Cancelled item must be ignored in subtotal
    assert_eq!(preview_unconf.subtotal, 10_000);
    assert_eq!(preview_unconf.total, 10_000);

    // Now configure store with 5% service + 11% tax
    configure_store(&pool, 500, 1_100).await;

    // Order not yet served
    seed_order_with_items(
        &pool,
        "ord-pending",
        "ORD-20261222-002",
        "preparing",
        None,
        &[("i-p1", 10_000, "preparing")],
    )
    .await;
    let p_pending = payment::preview_order_payment(&pool, "ord-pending", None, TODAY)
        .await
        .unwrap();
    assert!(p_pending.is_store_configured);
    assert!(!p_pending.can_pay);
    assert_eq!(p_pending.blocking_reason.as_deref(), Some("Order belum berstatus served"));

    // Served order with one active unserved item
    seed_order_with_items(
        &pool,
        "ord-mixed",
        "ORD-20261222-003",
        "served",
        None,
        &[("i-m1", 10_000, "served"), ("i-m2", 5_000, "pending")],
    )
    .await;
    let p_mixed = payment::preview_order_payment(&pool, "ord-mixed", None, TODAY)
        .await
        .unwrap();
    assert!(!p_mixed.can_pay);
    assert_eq!(
        p_mixed.blocking_reason.as_deref(),
        Some("Masih ada item aktif yang belum selesai disajikan")
    );

    // Served order with no active items (all cancelled)
    seed_order_with_items(
        &pool,
        "ord-empty",
        "ORD-20261222-004",
        "served",
        None,
        &[("i-e1", 10_000, "cancelled")],
    )
    .await;
    let p_empty = payment::preview_order_payment(&pool, "ord-empty", None, TODAY)
        .await
        .unwrap();
    assert!(!p_empty.can_pay);
    assert_eq!(p_empty.subtotal, 0);
    assert_eq!(p_empty.blocking_reason.as_deref(), Some("Order tidak memiliki item aktif"));

    // Closed order
    seed_order_with_items(
        &pool,
        "ord-closed",
        "ORD-20261222-005",
        "served",
        Some("2026-12-22T10:00:00.000Z"),
        &[("i-c1", 10_000, "served")],
    )
    .await;
    let p_closed = payment::preview_order_payment(&pool, "ord-closed", None, TODAY)
        .await
        .unwrap();
    assert!(!p_closed.can_pay);
    assert_eq!(p_closed.blocking_reason.as_deref(), Some("Order sudah ditutup"));

    // Cancelled order
    seed_order_with_items(
        &pool,
        "ord-cancel",
        "ORD-20261222-006",
        "cancelled",
        Some("2026-12-22T10:00:00.000Z"),
        &[("i-x1", 10_000, "cancelled")],
    )
    .await;
    let p_cancel = payment::preview_order_payment(&pool, "ord-cancel", None, TODAY)
        .await
        .unwrap();
    assert!(!p_cancel.can_pay);
    assert_eq!(p_cancel.blocking_reason.as_deref(), Some("Order sudah dibatalkan"));

    // Order with existing payment transaction
    sqlx::query(
        "INSERT INTO transactions (id, invoice_no, source, order_id, subtotal, total, paid, change_amount, payment_method) \
         VALUES ('tx-paid', 'INV-20261222-0001', 'order', 'ord-ready-pay', 10000, 10000, 10000, 0, 'cash')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let p_paid = payment::preview_order_payment(&pool, "ord-ready-pay", None, TODAY)
        .await
        .unwrap();
    assert!(!p_paid.can_pay);
    assert_eq!(p_paid.blocking_reason.as_deref(), Some("Order sudah dibayar"));
}

#[sqlx::test]
async fn preview_and_list_selectable_discounts_enforce_active_and_date_boundaries() {
    let pool = pool_v10().await;
    configure_store(&pool, 500, 1_100).await;
    seed_order_with_items(
        &pool,
        "ord-disc",
        "ORD-20261222-010",
        "served",
        None,
        &[("i-d1", 10_001, "served")],
    )
    .await;

    let d_valid_edge = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Edge Today".into(),
            discount_type: DiscountType::Percent,
            value: 250,
            is_active: Some(true),
            valid_from: Some(TODAY.into()),
            valid_until: Some(TODAY.into()),
        },
    )
    .await
    .unwrap();
    let d_inactive = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Inactive".into(),
            discount_type: DiscountType::Fixed,
            value: 1_000,
            is_active: Some(false),
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();
    let d_expired = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Expired".into(),
            discount_type: DiscountType::Fixed,
            value: 1_000,
            is_active: Some(true),
            valid_from: Some("2026-12-01".into()),
            valid_until: Some("2026-12-21".into()),
        },
    )
    .await
    .unwrap();
    let d_future = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Future".into(),
            discount_type: DiscountType::Fixed,
            value: 1_000,
            is_active: Some(true),
            valid_from: Some("2026-12-23".into()),
            valid_until: Some("2026-12-31".into()),
        },
    )
    .await
    .unwrap();
    let d_always = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Always Open".into(),
            discount_type: DiscountType::Fixed,
            value: 20_000,
            is_active: Some(true),
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();

    // Cashier selectable list includes only active & in-date-range discounts
    let selectable = payment::list_selectable_discounts(&pool, TODAY)
        .await
        .unwrap();
    let selectable_names: Vec<&str> = selectable.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(selectable_names, vec!["Always Open", "Edge Today"]);

    // Owner list_discounts(true) still returns all 5
    let all = settings::list_discounts(&pool, true).await.unwrap();
    assert_eq!(all.len(), 5);

    // Valid edge-date discount computes exact totals (example #5)
    let preview_ok =
        payment::preview_order_payment(&pool, "ord-disc", Some(d_valid_edge.id.clone()), TODAY)
            .await
            .unwrap();
    assert_eq!(preview_ok.discount_name.as_deref(), Some("Edge Today"));
    assert_eq!(preview_ok.discount_amount, 250);
    assert_eq!(preview_ok.service_charge, 488);
    assert_eq!(preview_ok.tax_amount, 1_126);
    assert_eq!(preview_ok.total, 11_365);

    // Inactive / expired / future / fixed > subtotal rejected
    for bad_id in [&d_inactive.id, &d_expired.id, &d_future.id, &d_always.id] {
        assert!(matches!(
            payment::preview_order_payment(&pool, "ord-disc", Some(bad_id.clone()), TODAY).await,
            Err(AppError::Validation(_))
        ));
    }
}

#[sqlx::test]
async fn preview_order_payment_is_strictly_read_only() {
    let pool = pool_v10().await;
    configure_store(&pool, 500, 1_100).await;
    seed_order_with_items(
        &pool,
        "ord-ro",
        "ORD-20261222-020",
        "served",
        None,
        &[("i-ro1", 20_000, "served")],
    )
    .await;
    let d = settings::create_discount(
        &pool,
        NewDiscount {
            name: "RO 10%".into(),
            discount_type: DiscountType::Percent,
            value: 1_000,
            is_active: Some(true),
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();

    async fn snapshot(pool: &SqlitePool) -> (i64, i64, i64, i64, Option<String>, i64) {
        let tx_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions")
            .fetch_one(pool)
            .await
            .unwrap();
        let tx_item_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transaction_items")
            .fetch_one(pool)
            .await
            .unwrap();
        let mv_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements")
            .fetch_one(pool)
            .await
            .unwrap();
        let prod_stock: i64 =
            sqlx::query_scalar("SELECT stock FROM products WHERE id = 'calc-prod'")
                .fetch_one(pool)
                .await
                .unwrap();
        let closed_at: Option<String> =
            sqlx::query_scalar("SELECT closed_at FROM orders WHERE id = 'ord-ro'")
                .fetch_one(pool)
                .await
                .unwrap();
        let lock_val: i64 =
            sqlx::query_scalar("SELECT value FROM transaction_sequence_lock WHERE id = 1")
                .fetch_one(pool)
                .await
                .unwrap();
        (tx_count, tx_item_count, mv_count, prod_stock, closed_at, lock_val)
    }

    let before = snapshot(&pool).await;
    let preview = payment::preview_order_payment(&pool, "ord-ro", Some(d.id), TODAY)
        .await
        .unwrap();
    let after = snapshot(&pool).await;

    assert!(preview.can_pay);
    assert_eq!(before, after);
}
