//! Store timezone lookup and local date/hour helpers shared across reports.

use chrono::{DateTime, NaiveDate, Timelike, Utc};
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
