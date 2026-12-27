//! Just enough calendar to avoid a date library. Times are milliseconds
//! since 1970 in UTC.

pub const DAY_MS: i64 = 86_400_000;
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// (year, month 1-12, day 1-31) of a day number counted from 1970-01-01.
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Day number of a calendar date; the inverse of [`civil`].
pub fn days_from(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn day_of(ms: i64) -> i64 {
    ms.div_euclid(DAY_MS)
}

pub fn iso(day: i64) -> String {
    let (y, m, d) = civil(day);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn month_name(m: u32) -> &'static str {
    MONTHS[(m as usize - 1).min(11)]
}

/// "Nov 3"
pub fn short(day: i64) -> String {
    let (_, m, d) = civil(day);
    format!("{} {}", month_name(m), d)
}

/// "Nov 3, 2026"
pub fn long(day: i64) -> String {
    let (y, m, d) = civil(day);
    format!("{} {}, {}", month_name(m), d, y)
}

/// First day of the month `months - 1` before the month `now_ms` falls in:
/// "last 3 months" is this month and the two before it.
pub fn window_start(now_ms: i64, months: u32) -> i64 {
    let (y, m, _) = civil(day_of(now_ms));
    let index = y * 12 + i64::from(m) - 1 - (i64::from(months) - 1);
    days_from(index.div_euclid(12), index.rem_euclid(12) as u32 + 1, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_round_trips() {
        for day in -1000..40_000 {
            let (y, m, d) = civil(day);
            assert_eq!(days_from(y, m, d), day);
        }
        assert_eq!(iso(days_from(2026, 12, 25)), "2026-12-25");
        assert_eq!(iso(window_start(days_from(2026, 1, 9) * DAY_MS, 3)), "2025-11-01");
    }
}
