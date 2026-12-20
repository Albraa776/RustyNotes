//! Alarm scheduling math: computes the next trigger time of a [`Alarm`].
//!
//! All calculations are done in the device's local time zone so that alarms
//! fire at the wall-clock time the user picked, even across DST changes.

use chrono::{
    DateTime, Datelike, Duration, Local, LocalResult, Months, NaiveDate, NaiveDateTime, NaiveTime,
    TimeZone, Timelike,
};
use serde::{Deserialize, Serialize};

use crate::model::{Alarm, RepeatRule, RepeatUnit};

/// Convert epoch milliseconds to a local `DateTime`.
pub fn local_from_ms(ms: i64) -> DateTime<Local> {
    let utc = DateTime::<chrono::Utc>::from_timestamp_millis(ms)
        .unwrap_or_else(|| DateTime::<chrono::Utc>::from_timestamp_millis(0).unwrap());
    let naive = utc.naive_utc();
    Local.from_utc_datetime(&naive)
}

/// Convert a local naive datetime to epoch milliseconds.
///
/// Returns `None` for local times that do not exist (DST spring-forward gap).
pub fn ms_from_local(naive: NaiveDateTime) -> Option<i64> {
    match Local.from_local_datetime(&naive) {
        LocalResult::Single(dt) => Some(dt.timestamp_millis()),
        LocalResult::Ambiguous(a, b) => Some(a.min(b).timestamp_millis()),
        LocalResult::None => None,
    }
}

/// Combine a local date and time into epoch ms, skipping DST gaps gracefully.
fn local_ms(date: NaiveDate, time: NaiveTime) -> Option<i64> {
    ms_from_local(date.and_time(time))
}

/// Number of days in the given month.
pub fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let first_next = NaiveDate::from_ymd_opt(ny, nm, 1);
    let first_this = NaiveDate::from_ymd_opt(year, month, 1);
    match (first_this, first_next) {
        (Some(a), Some(b)) => (b - a).num_days().max(28) as u32,
        _ => 30,
    }
}

/// Returns the next trigger time of `alarm` that is strictly after `now_ms`.
///
/// `None` means the alarm will never fire again (e.g. a one-shot alarm that
/// is already in the past, or a rule with no valid days).
pub fn next_trigger(alarm: &Alarm, now_ms: i64) -> Option<i64> {
    let anchor = alarm.anchor;
    match &alarm.repeat {
        RepeatRule::Once => {
            if anchor > now_ms {
                Some(anchor)
            } else {
                None
            }
        }
        RepeatRule::Interval { unit, every } => {
            next_interval(anchor, *unit, (*every).max(1), now_ms)
        }
        RepeatRule::Weekly { days } => next_weekly(anchor, days, now_ms),
        RepeatRule::Monthly { days } => next_monthly(anchor, days, now_ms),
        RepeatRule::LastDayOfMonth => next_monthly(anchor, &[31], now_ms),
        RepeatRule::Yearly { month, day } => {
            next_yearly(anchor, *month as u32, *day as u32, now_ms)
        }
    }
}

fn next_interval(anchor: i64, unit: RepeatUnit, every: u32, now_ms: i64) -> Option<i64> {
    if anchor > now_ms {
        return Some(anchor);
    }
    let every_i = every as i64;
    match unit {
        RepeatUnit::Minute | RepeatUnit::Hour | RepeatUnit::Day | RepeatUnit::Week => {
            let unit_ms: i64 = match unit {
                RepeatUnit::Minute => 60_000,
                RepeatUnit::Hour => 3_600_000,
                RepeatUnit::Day => 86_400_000,
                RepeatUnit::Week => 7 * 86_400_000,
                _ => unreachable!(),
            };
            let step = unit_ms.checked_mul(every_i)?;
            if step <= 0 {
                return None;
            }
            let elapsed = now_ms.checked_sub(anchor)?;
            let k = elapsed / step + 1;
            anchor.checked_add(k.checked_mul(step)?)
        }
        RepeatUnit::Month | RepeatUnit::Year => {
            // Calendar-aware stepping in local time.
            let anchor_local = local_from_ms(anchor);
            let anchor_naive = anchor_local.naive_local();
            let months_per_step = if unit == RepeatUnit::Year { 12 } else { 1 };
            let step_months = Months::new(months_per_step * every);
            // Estimate where to start to avoid walking years of history.
            let now_local = local_from_ms(now_ms).naive_local();
            let mut steps: u64 = 0;
            if now_local > anchor_naive {
                let years_diff = (now_local.year() - anchor_naive.year()).max(0) as u64;
                let months_diff = years_diff * 12
                    + (now_local.month() as i64 - anchor_naive.month() as i64).max(0) as u64;
                let per = (months_per_step * every) as u64;
                steps = (months_diff / per).saturating_sub(1);
            }
            let mut candidate_naive = anchor_naive;
            if steps > 0 {
                candidate_naive = candidate_naive.checked_add_months(step_months * steps as u32)?;
            }
            for _ in 0..100_000 {
                if let Some(ms) = ms_from_local(candidate_naive) {
                    if ms > now_ms {
                        return Some(ms);
                    }
                }
                candidate_naive = candidate_naive.checked_add_months(step_months)?;
            }
            None
        }
    }
}

fn next_weekly(anchor: i64, days: &[u8], now_ms: i64) -> Option<i64> {
    if days.is_empty() {
        return None;
    }
    let anchor_dt = local_from_ms(anchor).naive_local();
    let time = NaiveTime::from_hms_opt(anchor_dt.hour(), anchor_dt.minute(), anchor_dt.second())?;
    let now_dt = local_from_ms(now_ms).naive_local();
    let mut date = now_dt.date().max(anchor_dt.date());
    // At most search two years ahead.
    for _ in 0..=740 {
        let wd = date.weekday().num_days_from_monday() as u8;
        if days.contains(&wd) {
            if let Some(ms) = local_ms(date, time) {
                if ms > now_ms && ms >= anchor {
                    return Some(ms);
                }
            }
        }
        date = date.succ_opt()?;
    }
    None
}

fn next_monthly(anchor: i64, days: &[u8], now_ms: i64) -> Option<i64> {
    if days.is_empty() {
        return None;
    }
    let anchor_dt = local_from_ms(anchor).naive_local();
    let time = NaiveTime::from_hms_opt(anchor_dt.hour(), anchor_dt.minute(), anchor_dt.second())?;
    let now_dt = local_from_ms(now_ms).naive_local();
    // Start from the current month, but never before the anchor's month.
    let start_month = {
        let a = NaiveDate::from_ymd_opt(anchor_dt.year(), anchor_dt.month(), 1)?;
        let n = NaiveDate::from_ymd_opt(now_dt.year(), now_dt.month(), 1)?;
        a.max(n)
    };
    let mut year = start_month.year();
    let mut month = start_month.month();
    for _ in 0..=600 {
        let dim = days_in_month(year, month);
        let mut best: Option<i64> = None;
        for &d in days {
            if d == 0 {
                continue;
            }
            let day = (d as u32).min(dim);
            if let Some(date) = NaiveDate::from_ymd_opt(year, month, day) {
                if let Some(ms) = local_ms(date, time) {
                    if ms > now_ms && ms >= anchor && best.map_or(true, |b| ms < b) {
                        best = Some(ms);
                    }
                }
            }
        }
        if best.is_some() {
            return best;
        }
        if month == 12 {
            month = 1;
            year += 1;
        } else {
            month += 1;
        }
    }
    None
}

fn next_yearly(anchor: i64, month: u32, day: u32, now_ms: i64) -> Option<i64> {
    if !(1..=12).contains(&month) || day == 0 || day > 31 {
        return None;
    }
    let anchor_dt = local_from_ms(anchor).naive_local();
    let time = NaiveTime::from_hms_opt(anchor_dt.hour(), anchor_dt.minute(), anchor_dt.second())?;
    let now_dt = local_from_ms(now_ms).naive_local();
    let mut year = anchor_dt.year().max(now_dt.year());
    for _ in 0..=100 {
        let dim = days_in_month(year, month);
        let d = day.min(dim);
        if let Some(date) = NaiveDate::from_ymd_opt(year, month, d) {
            if let Some(ms) = local_ms(date, time) {
                if ms > now_ms && ms >= anchor {
                    return Some(ms);
                }
            }
        }
        year += 1;
    }
    None
}

/// Returns `true` if `ms` falls inside the configured quiet hours window
/// (which may wrap around midnight, e.g. 22:30 → 07:00).
pub fn in_quiet_hours(ms: i64, start_minute_of_day: u16, end_minute_of_day: u16) -> bool {
    if start_minute_of_day == end_minute_of_day {
        return false;
    }
    let dt = local_from_ms(ms);
    let cur = (dt.hour() * 60 + dt.minute()) as u16;
    if start_minute_of_day < end_minute_of_day {
        cur >= start_minute_of_day && cur < end_minute_of_day
    } else {
        cur >= start_minute_of_day || cur < end_minute_of_day
    }
}

/// A minimal, serializable description of what the OS scheduler needs to know
/// about an alarm (kept in a plaintext index so the background receiver can
/// reschedule without decrypting the vault).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AlarmIndexEntry {
    pub alarm: Alarm,
    /// True when the note lives in the encrypted vault.
    #[serde(default)]
    pub vault: bool,
    /// Next trigger time (epoch ms) — cached for the OS scheduler.
    #[serde(default)]
    pub next_trigger_ms: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Alarm, RepeatRule, RepeatUnit};

    fn local_ms_of(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        ms_from_local(
            NaiveDate::from_ymd_opt(y, m, d)
                .unwrap()
                .and_hms_opt(h, min, 0)
                .unwrap(),
        )
        .unwrap()
    }

    fn base_alarm(anchor: i64, repeat: RepeatRule) -> Alarm {
        let mut a = Alarm::once("n1", anchor);
        a.repeat = repeat;
        a
    }

    #[test]
    fn once_alarm_only_in_future() {
        let anchor = local_ms_of(2030, 5, 10, 9, 30);
        let a = base_alarm(anchor, RepeatRule::Once);
        assert_eq!(next_trigger(&a, anchor - 1000), Some(anchor));
        assert_eq!(next_trigger(&a, anchor), None);
        assert_eq!(next_trigger(&a, anchor + 5000), None);
    }

    #[test]
    fn daily_interval() {
        let anchor = local_ms_of(2030, 1, 1, 8, 0);
        let a = base_alarm(
            anchor,
            RepeatRule::Interval {
                unit: RepeatUnit::Day,
                every: 1,
            },
        );
        let now = local_ms_of(2030, 1, 3, 9, 0);
        let expected = local_ms_of(2030, 1, 4, 8, 0);
        assert_eq!(next_trigger(&a, now), Some(expected));
        // Before the anchor, the anchor itself is next.
        assert_eq!(next_trigger(&a, anchor - 10), Some(anchor));
    }

    #[test]
    fn hourly_and_minute_intervals() {
        let anchor = local_ms_of(2030, 1, 1, 8, 0);
        let a = base_alarm(
            anchor,
            RepeatRule::Interval {
                unit: RepeatUnit::Minute,
                every: 15,
            },
        );
        assert_eq!(
            next_trigger(&a, anchor + 60_000),
            Some(anchor + 15 * 60_000)
        );
        let b = base_alarm(
            anchor,
            RepeatRule::Interval {
                unit: RepeatUnit::Hour,
                every: 6,
            },
        );
        assert_eq!(next_trigger(&b, anchor + 1), Some(anchor + 6 * 3_600_000));
    }

    #[test]
    fn weekly_days() {
        // 2030-01-07 is a Monday.
        let anchor = local_ms_of(2030, 1, 7, 7, 30);
        let a = base_alarm(anchor, RepeatRule::Weekly { days: vec![0, 4] });
        // Monday 07:30 already passed → next is Friday 2030-01-11 07:30.
        let now = local_ms_of(2030, 1, 7, 8, 0);
        assert_eq!(next_trigger(&a, now), Some(local_ms_of(2030, 1, 11, 7, 30)));
        // On Thursday evening the next is Friday.
        let now2 = local_ms_of(2030, 1, 10, 22, 0);
        assert_eq!(
            next_trigger(&a, now2),
            Some(local_ms_of(2030, 1, 11, 7, 30))
        );
    }

    #[test]
    fn monthly_clamps_to_last_day() {
        let anchor = local_ms_of(2030, 1, 31, 10, 0);
        let a = base_alarm(anchor, RepeatRule::Monthly { days: vec![31] });
        let now = local_ms_of(2030, 2, 1, 0, 0);
        // February 2030 has 28 days.
        assert_eq!(next_trigger(&a, now), Some(local_ms_of(2030, 2, 28, 10, 0)));
        assert_eq!(
            next_trigger(&a, anchor),
            Some(local_ms_of(2030, 2, 28, 10, 0))
        );
    }

    #[test]
    fn last_day_of_month_rule() {
        let anchor = local_ms_of(2030, 1, 31, 23, 0);
        let a = base_alarm(anchor, RepeatRule::LastDayOfMonth);
        let now = local_ms_of(2030, 2, 1, 0, 0);
        assert_eq!(next_trigger(&a, now), Some(local_ms_of(2030, 2, 28, 23, 0)));
    }

    #[test]
    fn yearly_rule() {
        let anchor = local_ms_of(2030, 3, 15, 12, 0);
        let a = base_alarm(anchor, RepeatRule::Yearly { month: 3, day: 15 });
        let now = local_ms_of(2030, 3, 16, 0, 0);
        assert_eq!(next_trigger(&a, now), Some(local_ms_of(2031, 3, 15, 12, 0)));
    }

    #[test]
    fn month_interval_stepping() {
        let anchor = local_ms_of(2030, 1, 15, 9, 0);
        let a = base_alarm(
            anchor,
            RepeatRule::Interval {
                unit: RepeatUnit::Month,
                every: 2,
            },
        );
        let now = local_ms_of(2030, 2, 1, 0, 0);
        assert_eq!(next_trigger(&a, now), Some(local_ms_of(2030, 3, 15, 9, 0)));
    }

    #[test]
    fn quiet_hours_wraparound() {
        // 22:30 → 07:00
        let start = 22 * 60 + 30;
        let end = 7 * 60;
        assert!(in_quiet_hours(local_ms_of(2030, 1, 1, 23, 0), start, end));
        assert!(in_quiet_hours(local_ms_of(2030, 1, 1, 6, 59), start, end));
        assert!(!in_quiet_hours(local_ms_of(2030, 1, 1, 7, 0), start, end));
        assert!(!in_quiet_hours(local_ms_of(2030, 1, 1, 12, 0), start, end));
    }
}
