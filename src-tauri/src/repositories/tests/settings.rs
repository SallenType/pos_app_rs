use super::common::{migrate_to, test_pool};
use crate::{
    error::AppError,
    models::{
        discount::{DiscountType, NewDiscount, UpdateDiscount},
        store_settings::UpdateStoreSettings,
    },
    services::settings,
    state::AppState,
};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use std::{path::PathBuf, time::Duration};

async fn pool_v10() -> SqlitePool {
    let pool = test_pool().await;
    migrate_to(&pool, 10).await;
    pool
}

fn valid_settings() -> UpdateStoreSettings {
    UpdateStoreSettings {
        store_name: "  Warung Nusantara  ".into(),
        address: Some("  Jl. Merdeka No. 1  ".into()),
        phone: Some("  08123456789  ".into()),
        tax_rate_bps: 1100,
        service_rate_bps: 500,
        paper_width_mm: Some(58),
        characters_per_line: Some(32),
        receipt_footer: Some("  Terima kasih!  ".into()),
    }
}

async fn concurrent_pool() -> (SqlitePool, PathBuf) {
    let path = std::env::temp_dir().join(format!(
        "pos-settings-race-{}.sqlite",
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
    migrate_to(&pool, 10).await;
    (pool, path)
}

#[sqlx::test]
async fn store_settings_default_is_unconfigured_and_update_configures_and_trims() {
    let pool = pool_v10().await;

    let initial = settings::get_store_settings(&pool).await.unwrap();
    assert_eq!(initial.id, 1);
    assert_eq!(initial.store_name, "");
    assert_eq!(initial.tax_rate_bps, 0);
    assert_eq!(initial.service_rate_bps, 0);
    assert_eq!(initial.paper_width_mm, None);
    assert_eq!(initial.characters_per_line, None);
    assert!(!initial.is_configured);

    let updated = settings::update_store_settings(&pool, valid_settings())
        .await
        .unwrap();
    assert_eq!(updated.store_name, "Warung Nusantara");
    assert_eq!(updated.address.as_deref(), Some("Jl. Merdeka No. 1"));
    assert_eq!(updated.phone.as_deref(), Some("08123456789"));
    assert_eq!(updated.tax_rate_bps, 1100);
    assert_eq!(updated.service_rate_bps, 500);
    assert_eq!(updated.paper_width_mm, Some(58));
    assert_eq!(updated.characters_per_line, Some(32));
    assert_eq!(updated.receipt_footer.as_deref(), Some("Terima kasih!"));
    assert!(updated.is_configured);

    // Optional fields with whitespace normalize to None; paper_width 80 & boundary values allowed
    let edge = settings::update_store_settings(
        &pool,
        UpdateStoreSettings {
            store_name: "Toko Tepi".into(),
            address: Some("   ".into()),
            phone: Some("".into()),
            tax_rate_bps: 10_000,
            service_rate_bps: 0,
            paper_width_mm: Some(80),
            characters_per_line: Some(80),
            receipt_footer: Some("   ".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!(edge.address, None);
    assert_eq!(edge.phone, None);
    assert_eq!(edge.receipt_footer, None);
    assert_eq!(edge.tax_rate_bps, 10_000);
    assert_eq!(edge.service_rate_bps, 0);
    assert_eq!(edge.paper_width_mm, Some(80));
    assert_eq!(edge.characters_per_line, Some(80));

    let min_edge = settings::update_store_settings(
        &pool,
        UpdateStoreSettings {
            store_name: "A".into(),
            address: None,
            phone: None,
            tax_rate_bps: 0,
            service_rate_bps: 10_000,
            paper_width_mm: None,
            characters_per_line: Some(16),
            receipt_footer: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(min_edge.paper_width_mm, None);
    assert_eq!(min_edge.characters_per_line, Some(16));
    assert_eq!(min_edge.service_rate_bps, 10_000);
}

#[sqlx::test]
async fn store_settings_rejects_invalid_fields_without_modifying_existing_row() {
    let pool = pool_v10().await;
    let saved = settings::update_store_settings(&pool, valid_settings())
        .await
        .unwrap();

    let invalid_cases = vec![
        UpdateStoreSettings {
            store_name: "   ".into(),
            ..valid_settings()
        },
        UpdateStoreSettings {
            store_name: "x".repeat(101),
            ..valid_settings()
        },
        UpdateStoreSettings {
            address: Some("a".repeat(201)),
            ..valid_settings()
        },
        UpdateStoreSettings {
            phone: Some("1".repeat(41)),
            ..valid_settings()
        },
        UpdateStoreSettings {
            receipt_footer: Some("f".repeat(201)),
            ..valid_settings()
        },
        UpdateStoreSettings {
            tax_rate_bps: -1,
            ..valid_settings()
        },
        UpdateStoreSettings {
            tax_rate_bps: 10_001,
            ..valid_settings()
        },
        UpdateStoreSettings {
            service_rate_bps: -1,
            ..valid_settings()
        },
        UpdateStoreSettings {
            service_rate_bps: 10_001,
            ..valid_settings()
        },
        UpdateStoreSettings {
            paper_width_mm: Some(72),
            ..valid_settings()
        },
        UpdateStoreSettings {
            characters_per_line: Some(15),
            ..valid_settings()
        },
        UpdateStoreSettings {
            characters_per_line: Some(81),
            ..valid_settings()
        },
    ];

    for case in invalid_cases {
        let err = settings::update_store_settings(&pool, case).await;
        assert!(matches!(err, Err(AppError::Validation(_))));
    }

    let after = settings::get_store_settings(&pool).await.unwrap();
    assert_eq!(after.store_name, saved.store_name);
    assert_eq!(after.tax_rate_bps, saved.tax_rate_bps);
    assert_eq!(after.service_rate_bps, saved.service_rate_bps);
    assert_eq!(after.paper_width_mm, saved.paper_width_mm);
    assert_eq!(after.characters_per_line, saved.characters_per_line);
    assert_eq!(after.receipt_footer, saved.receipt_footer);
    assert_eq!(after.updated_at, saved.updated_at);
}

#[sqlx::test]
async fn store_settings_update_rolls_back_atomically_on_db_trigger_failure() {
    let pool = pool_v10().await;
    let saved = settings::update_store_settings(&pool, valid_settings())
        .await
        .unwrap();

    sqlx::query(
        "CREATE TRIGGER test_abort_settings_update \
         BEFORE UPDATE ON store_settings \
         BEGIN SELECT RAISE(ABORT, 'forced_abort'); END;",
    )
    .execute(&pool)
    .await
    .unwrap();

    let result = settings::update_store_settings(
        &pool,
        UpdateStoreSettings {
            store_name: "Harusnya Rollback".into(),
            tax_rate_bps: 0,
            ..valid_settings()
        },
    )
    .await;
    assert!(result.is_err());

    let after = settings::get_store_settings(&pool).await.unwrap();
    assert_eq!(after.store_name, saved.store_name);
    assert_eq!(after.tax_rate_bps, saved.tax_rate_bps);
}

#[sqlx::test]
async fn discounts_create_update_toggle_list_order_and_block_delete() {
    let pool = pool_v10().await;

    let fixed = settings::create_discount(
        &pool,
        NewDiscount {
            name: "  Zebra 5K  ".into(),
            discount_type: DiscountType::Fixed,
            value: 5000,
            is_active: Some(true),
            valid_from: Some(" 2026-12-01 ".into()),
            valid_until: Some(" 2026-12-31 ".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!(fixed.name, "Zebra 5K");
    assert_eq!(fixed.valid_from.as_deref(), Some("2026-12-01"));
    assert_eq!(fixed.valid_until.as_deref(), Some("2026-12-31"));
    assert!(fixed.is_active);

    let percent = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Alpha 10%".into(),
            discount_type: DiscountType::Percent,
            value: 1000,
            is_active: None,
            valid_from: Some("2024-02-29".into()),
            valid_until: Some("2024-02-29".into()),
        },
    )
    .await
    .unwrap();
    assert!(percent.is_active);

    // Inactive discount
    let inactive = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Beta Off".into(),
            discount_type: DiscountType::Percent,
            value: 10_000,
            is_active: Some(false),
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();
    assert!(!inactive.is_active);

    // Default list only returns active, ordered by name ASC
    let active_only = settings::list_discounts(&pool, false).await.unwrap();
    let active_names: Vec<&str> = active_only.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(active_names, vec!["Alpha 10%", "Zebra 5K"]);

    // Include inactive: active first, then inactive, each alphabetical
    let all = settings::list_discounts(&pool, true).await.unwrap();
    let all_names: Vec<&str> = all.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(all_names, vec!["Alpha 10%", "Zebra 5K", "Beta Off"]);

    // Toggle active back and forth
    let off = settings::set_discount_active(&pool, &percent.id, false)
        .await
        .unwrap();
    assert!(!off.is_active);
    let on = settings::set_discount_active(&pool, &percent.id, true)
        .await
        .unwrap();
    assert!(on.is_active);

    // Update discount
    let updated = settings::update_discount(
        &pool,
        &fixed.id,
        UpdateDiscount {
            name: "  Promo 10K  ".into(),
            discount_type: DiscountType::Fixed,
            value: 10_000,
            valid_from: Some("2026-12-10".into()),
            valid_until: Some("2026-12-10".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!(updated.name, "Promo 10K");
    assert_eq!(updated.value, 10_000);
    assert_eq!(updated.valid_from.as_deref(), Some("2026-12-10"));
    assert_eq!(updated.valid_until.as_deref(), Some("2026-12-10"));

    // NotFound on missing id
    assert!(matches!(
        settings::set_discount_active(&pool, "missing-id", false).await,
        Err(AppError::NotFound(_))
    ));
    assert!(matches!(
        settings::update_discount(
            &pool,
            "missing-id",
            UpdateDiscount {
                name: "Valid".into(),
                discount_type: DiscountType::Fixed,
                value: 100,
                valid_from: None,
                valid_until: None,
            },
        )
        .await,
        Err(AppError::NotFound(_))
    ));

    // Physical DELETE remains blocked by trigger
    assert!(sqlx::query("DELETE FROM discounts WHERE id = ?")
        .bind(&fixed.id)
        .execute(&pool)
        .await
        .is_err());
}

#[sqlx::test]
async fn discounts_reject_invalid_values_and_impossible_calendar_dates() {
    let pool = pool_v10().await;

    let cases = vec![
        NewDiscount {
            name: "   ".into(),
            discount_type: DiscountType::Fixed,
            value: 1000,
            is_active: None,
            valid_from: None,
            valid_until: None,
        },
        NewDiscount {
            name: "n".repeat(101),
            discount_type: DiscountType::Fixed,
            value: 1000,
            is_active: None,
            valid_from: None,
            valid_until: None,
        },
        NewDiscount {
            name: "Neg Fixed".into(),
            discount_type: DiscountType::Fixed,
            value: -1,
            is_active: None,
            valid_from: None,
            valid_until: None,
        },
        NewDiscount {
            name: "Over Fixed".into(),
            discount_type: DiscountType::Fixed,
            value: 9_000_000_000_000_001,
            is_active: None,
            valid_from: None,
            valid_until: None,
        },
        NewDiscount {
            name: "Neg Pct".into(),
            discount_type: DiscountType::Percent,
            value: -1,
            is_active: None,
            valid_from: None,
            valid_until: None,
        },
        NewDiscount {
            name: "Over Pct".into(),
            discount_type: DiscountType::Percent,
            value: 10_001,
            is_active: None,
            valid_from: None,
            valid_until: None,
        },
        // Impossible calendar dates (2025-02-30, non-leap 2025-02-29, 2026-04-31)
        NewDiscount {
            name: "Bad Feb 30".into(),
            discount_type: DiscountType::Fixed,
            value: 100,
            is_active: None,
            valid_from: Some("2025-02-30".into()),
            valid_until: None,
        },
        NewDiscount {
            name: "Bad Leap".into(),
            discount_type: DiscountType::Fixed,
            value: 100,
            is_active: None,
            valid_from: None,
            valid_until: Some("2025-02-29".into()),
        },
        NewDiscount {
            name: "Bad Apr 31".into(),
            discount_type: DiscountType::Fixed,
            value: 100,
            is_active: None,
            valid_from: Some("2026-04-31".into()),
            valid_until: None,
        },
        NewDiscount {
            name: "Reversed Dates".into(),
            discount_type: DiscountType::Fixed,
            value: 100,
            is_active: None,
            valid_from: Some("2026-12-31".into()),
            valid_until: Some("2026-12-01".into()),
        },
    ];

    for case in cases {
        let err = settings::create_discount(&pool, case).await;
        assert!(matches!(err, Err(AppError::Validation(_))));
    }

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM discounts")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[sqlx::test]
async fn owner_settings_guard_blocks_all_write_operations_when_rejected() {
    let pool = pool_v10().await;
    let existing = settings::create_discount(
        &pool,
        NewDiscount {
            name: "Awal".into(),
            discount_type: DiscountType::Fixed,
            value: 1000,
            is_active: Some(true),
            valid_from: None,
            valid_until: None,
        },
    )
    .await
    .unwrap();
    let state = AppState { db: pool.clone() };
    let deny = |_: &AppState| Err(AppError::Validation("Otorisasi pemilik ditolak".into()));

    assert!(settings::update_store_settings_with_guard(&state, valid_settings(), deny)
        .await
        .is_err());
    assert!(settings::create_discount_with_guard(
        &state,
        NewDiscount {
            name: "Ditolak".into(),
            discount_type: DiscountType::Fixed,
            value: 500,
            is_active: Some(true),
            valid_from: None,
            valid_until: None,
        },
        deny,
    )
    .await
    .is_err());
    assert!(settings::update_discount_with_guard(
        &state,
        &existing.id,
        UpdateDiscount {
            name: "Harus Tetap Awal".into(),
            discount_type: DiscountType::Percent,
            value: 500,
            valid_from: None,
            valid_until: None,
        },
        deny,
    )
    .await
    .is_err());
    assert!(settings::set_discount_active_with_guard(&state, &existing.id, false, deny)
        .await
        .is_err());

    let loaded_settings = settings::get_store_settings(&pool).await.unwrap();
    assert!(!loaded_settings.is_configured);
    let discounts = settings::list_discounts(&pool, true).await.unwrap();
    assert_eq!(discounts.len(), 1);
    assert_eq!(discounts[0].name, "Awal");
    assert!(discounts[0].is_active);
}

#[sqlx::test]
async fn store_settings_concurrent_updates_serialize_cleanly_for_twenty_rounds() {
    let (pool, path) = concurrent_pool().await;

    for round in 0..20 {
        let mut handles = Vec::new();
        for worker in 0..4 {
            let p = pool.clone();
            handles.push(sqlx::__rt::spawn(async move {
                settings::update_store_settings(
                    &p,
                    UpdateStoreSettings {
                        store_name: format!("Toko R{round}-W{worker}"),
                        address: Some(format!("Alamat R{round}-W{worker}")),
                        phone: Some(format!("0812{round:02}{worker:02}")),
                        tax_rate_bps: (round * 100 + worker * 10) % 10_000,
                        service_rate_bps: (worker * 250) % 10_000,
                        paper_width_mm: Some(if worker % 2 == 0 { 58 } else { 80 }),
                        characters_per_line: Some(32 + worker * 4),
                        receipt_footer: Some(format!("Footer R{round}-W{worker}")),
                    },
                )
                .await
            }));
        }
        for handle in handles {
            let updated = handle.await.unwrap();
            assert!(updated.is_configured);
        }

        // Verify no torn/mixed fields: all fields must correspond to the same (round, worker)
        let current = settings::get_store_settings(&pool).await.unwrap();
        assert!(current.is_configured);
        let suffix = current.store_name.strip_prefix("Toko ").unwrap();
        assert_eq!(current.address.as_deref(), Some(format!("Alamat {suffix}").as_str()));
        assert_eq!(current.receipt_footer.as_deref(), Some(format!("Footer {suffix}").as_str()));
    }

    pool.close().await;
    let _ = std::fs::remove_file(path);
}
