use crate::error::{AppError, AppResult};

pub(crate) fn validate_date(value: Option<&str>) -> AppResult<()> {
    if let Some(value) = value {
        let has_shape = value.len() == 10
            && value.as_bytes().get(4) == Some(&b'-')
            && value.as_bytes().get(7) == Some(&b'-')
            && value
                .chars()
                .enumerate()
                .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
        let valid_calendar_date = if has_shape {
            let year = value[0..4].parse::<u32>().unwrap_or(0);
            let month = value[5..7].parse::<u32>().unwrap_or(0);
            let day = value[8..10].parse::<u32>().unwrap_or(0);
            let leap_year = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let days_in_month = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                2 if leap_year => 29,
                2 => 28,
                _ => 0,
            };
            year > 0 && day > 0 && day <= days_in_month
        } else {
            false
        };
        if !valid_calendar_date {
            return Err(AppError::Validation(
                "Tanggal harus valid dengan format YYYY-MM-DD".into(),
            ));
        }
    }
    Ok(())
}
