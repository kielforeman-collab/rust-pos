//! Store timezone lookup and local date/hour helpers shared across reports.

use chrono::{DateTime, LocalResult, NaiveDate, TimeZone, Timelike, Utc};
use uuid::Uuid;

use crate::error::ReportError;

/// The timezone a store's reports bucket by: the store row's
/// IANA name parsed, or UTC when the store row is absent or the
/// name does not parse. Returns `(label, zone)` where the label
/// always names the zone actually used.
pub async fn store_timezone(
    pool: &rp_db::AnyPool,
    store_id: Uuid,
) -> Result<(String, chrono_tz::Tz), ReportError> {
    match rp_db::get_store(pool, store_id).await {
        Ok(store) => Ok(parse_timezone(&store.timezone)),
        Err(rp_db::DbError::NotFound(_)) => Ok(("UTC".to_string(), chrono_tz::Tz::UTC)),
        Err(err) => Err(err.into()),
    }
}

/// Parse an IANA timezone name, falling back to UTC (labelled
/// `UTC`) for blank/unparseable values.
pub fn parse_timezone(name: &str) -> (String, chrono_tz::Tz) {
    let trimmed = name.trim();
    match trimmed.parse::<chrono_tz::Tz>() {
        Ok(tz) if !trimmed.is_empty() => (trimmed.to_string(), tz),
        _ => ("UTC".to_string(), chrono_tz::Tz::UTC),
    }
}

/// The store-local calendar date of a UTC instant.
pub fn local_date(at: DateTime<Utc>, tz: chrono_tz::Tz) -> NaiveDate {
    at.with_timezone(&tz).date_naive()
}

/// The store-local hour (0–23) of a UTC instant.
pub fn local_hour(at: DateTime<Utc>, tz: chrono_tz::Tz) -> u32 {
    at.with_timezone(&tz).hour()
}

/// Today's store-local calendar date.
pub fn local_today(tz: chrono_tz::Tz) -> NaiveDate {
    local_date(Utc::now(), tz)
}

/// UTC instant bounds `[from, to)` covering the store-local
/// calendar days `[from, to]` inclusive, for SQL date-window
/// filtering (audit P2): local midnight at `from` through
/// local midnight after `to`. A local midnight that falls in
/// a DST gap widens that bound by two days instead of
/// guessing, so the SQL window is always a superset and the
/// exact local-date check in Rust stays the truth.
pub fn local_date_range_utc(
    from: NaiveDate,
    to: NaiveDate,
    tz: chrono_tz::Tz,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let start = local_midnight_utc(from, tz).unwrap_or_else(|| {
        from.and_hms_opt(0, 0, 0)
            .expect("midnight exists")
            .and_utc()
            - chrono::Duration::days(2)
    });
    let end_date = to.succ_opt().unwrap_or(to);
    let end = local_midnight_utc(end_date, tz).unwrap_or_else(|| {
        end_date
            .and_hms_opt(0, 0, 0)
            .expect("midnight exists")
            .and_utc()
            + chrono::Duration::days(2)
    });
    (start, end)
}

fn local_midnight_utc(date: NaiveDate, tz: chrono_tz::Tz) -> Option<DateTime<Utc>> {
    match tz.from_local_datetime(&date.and_hms_opt(0, 0, 0)?) {
        LocalResult::Single(at) => Some(at.with_timezone(&Utc)),
        // Fall-back repeats midnight: the day starts at the
        // first occurrence, and the exclusive end of the
        // previous day is that same first occurrence.
        LocalResult::Ambiguous(earliest, _) => Some(earliest.with_timezone(&Utc)),
        LocalResult::None => None,
    }
}

/// UTC bounds `[from, to)` for an inclusive UTC calendar-day
/// range `[from, to]` — reports that bucket by UTC date.
pub fn utc_date_range(from: NaiveDate, to: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
    (
        from.and_hms_opt(0, 0, 0)
            .expect("midnight exists")
            .and_utc(),
        to.succ_opt()
            .unwrap_or(to)
            .and_hms_opt(0, 0, 0)
            .expect("midnight exists")
            .and_utc(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn at(y: i32, m: u32, d: u32, h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap()
    }

    #[test]
    fn local_date_range_utc_bounds_cover_local_days_across_dst() {
        let tz: chrono_tz::Tz = "America/Vancouver".parse().unwrap();
        // Winter (PST, UTC-8): local Dec 24 starts 08:00Z.
        let (from, to) = local_date_range_utc(date(2026, 12, 24), date(2026, 12, 24), tz);
        assert_eq!(from, at(2026, 12, 24, 8));
        assert_eq!(to, at(2026, 12, 25, 8));
        // Spring forward 2026-03-08 (PST -> PDT): the local
        // day is 23 hours, 08:00Z to next-day 07:00Z.
        let (from, to) = local_date_range_utc(date(2026, 3, 8), date(2026, 3, 8), tz);
        assert_eq!(from, at(2026, 3, 8, 8));
        assert_eq!(to, at(2026, 3, 9, 7));
        // UTC range is plain midnights, end exclusive.
        let (from, to) = utc_date_range(date(2026, 12, 24), date(2026, 12, 25));
        assert_eq!(from, at(2026, 12, 24, 0));
        assert_eq!(to, at(2026, 12, 26, 0));
    }
}
