use crate::{
    error::{AppError, AppResult},
    models::discount::DiscountType,
};

pub const MAX_MONEY: i64 = 9_000_000_000_000_000;
pub const MAX_BPS: i64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscountInput {
    pub discount_type: DiscountType,
    pub value: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrderTotals {
    pub subtotal: i64,
    pub discount_amount: i64,
    pub discounted_subtotal: i64,
    pub service_charge: i64,
    pub tax_base: i64,
    pub tax_amount: i64,
    pub total: i64,
}

/// Menghitung persentase dalam basis points (1 bp = 0,01%) dengan round half up:
/// `floor((base * rate_bps + 5000) / 10000)`.
fn round_half_up_bps(base: i64, rate_bps: i64) -> AppResult<i64> {
    let product = i128::from(base)
        .checked_mul(i128::from(rate_bps))
        .ok_or_else(|| AppError::Validation("Perhitungan nominal melebihi batas".into()))?;
    let rounded = product
        .checked_add(5_000)
        .ok_or_else(|| AppError::Validation("Perhitungan nominal melebihi batas".into()))?
        / 10_000;
    let value = i64::try_from(rounded)
        .map_err(|_| AppError::Validation("Hasil perhitungan nominal melebihi batas".into()))?;
    if !(0..=MAX_MONEY).contains(&value) {
        return Err(AppError::Validation(
            "Hasil perhitungan nominal berada di luar batas yang didukung".into(),
        ));
    }
    Ok(value)
}

fn checked_add_money(a: i64, b: i64) -> AppResult<i64> {
    let sum = a
        .checked_add(b)
        .ok_or_else(|| AppError::Validation("Total transaksi melampaui batas".into()))?;
    if !(0..=MAX_MONEY).contains(&sum) {
        return Err(AppError::Validation(
            "Total transaksi berada di luar batas yang didukung".into(),
        ));
    }
    Ok(sum)
}

/// Fungsi murni kalkulasi komponen tagihan order (tanpa akses database, tanpa float).
pub fn calculate_order_totals(
    subtotal: i64,
    discount: Option<DiscountInput>,
    service_rate_bps: i64,
    tax_rate_bps: i64,
) -> AppResult<OrderTotals> {
    if !(0..=MAX_MONEY).contains(&subtotal) {
        return Err(AppError::Validation(
            "Subtotal berada di luar batas yang didukung".into(),
        ));
    }
    if !(0..=MAX_BPS).contains(&service_rate_bps) {
        return Err(AppError::Validation(
            "Tarif service charge harus antara 0 dan 10000 basis points".into(),
        ));
    }
    if !(0..=MAX_BPS).contains(&tax_rate_bps) {
        return Err(AppError::Validation(
            "Tarif pajak harus antara 0 dan 10000 basis points".into(),
        ));
    }

    let discount_amount = match discount {
        None => 0,
        Some(DiscountInput {
            discount_type: DiscountType::Fixed,
            value,
        }) => {
            if !(0..=MAX_MONEY).contains(&value) {
                return Err(AppError::Validation(
                    "Nominal diskon berada di luar batas yang didukung".into(),
                ));
            }
            if value > subtotal {
                return Err(AppError::Validation(
                    "Diskon nominal melebihi subtotal".into(),
                ));
            }
            value
        }
        Some(DiscountInput {
            discount_type: DiscountType::Percent,
            value,
        }) => {
            if !(0..=MAX_BPS).contains(&value) {
                return Err(AppError::Validation(
                    "Persentase diskon harus antara 0 dan 10000 basis points".into(),
                ));
            }
            let computed = round_half_up_bps(subtotal, value)?;
            if computed > subtotal {
                return Err(AppError::Validation(
                    "Diskon persentase melebihi subtotal".into(),
                ));
            }
            computed
        }
    };

    let discounted_subtotal = subtotal
        .checked_sub(discount_amount)
        .filter(|v| *v >= 0)
        .ok_or_else(|| AppError::Validation("Subtotal setelah diskon tidak boleh negatif".into()))?;
    let service_charge = round_half_up_bps(discounted_subtotal, service_rate_bps)?;
    let tax_base = checked_add_money(discounted_subtotal, service_charge)?;
    let tax_amount = round_half_up_bps(tax_base, tax_rate_bps)?;
    let total = checked_add_money(tax_base, tax_amount)?;

    Ok(OrderTotals {
        subtotal,
        discount_amount,
        discounted_subtotal,
        service_charge,
        tax_base,
        tax_amount,
        total,
    })
}
