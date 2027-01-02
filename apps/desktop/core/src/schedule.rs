//! Recurring focus sessions, evaluated in the user's local time.

use crate::model::Schedule;
use crate::util::Millis;
use chrono::{Datelike, Days, LocalResult, NaiveDate, TimeZone};

/// The window of `schedule` that contains `now`, as start and end in epoch milliseconds.
pub fn current_window<Tz: TimeZone>(schedule: &Schedule, now: Millis, zone: &Tz) -> Option<(Millis, Millis)> {
    if !schedule.enabled {
        return None;
    }
    let today = zone.timestamp_millis_opt(now).single()?.date_naive();
    // Yesterday's window may still be running if it passes midnight.
    [today.checked_sub_days(Days::new(1))?, today]
        .into_iter()
        .filter(|date| schedule.days.contains(&(date.weekday().num_days_from_monday() as u8)))
        .filter_map(|date| window_on(schedule, date, zone))
        .find(|(start, end)| (*start..*end).contains(&now))
}

/// The next start after `now`, for display.
pub fn next_start<Tz: TimeZone>(schedule: &Schedule, now: Millis, zone: &Tz) -> Option<Millis> {
    if !schedule.enabled {
        return None;
    }
    let today = zone.timestamp_millis_opt(now).single()?.date_naive();
    (0..=7)
        .filter_map(|offset| today.checked_add_days(Days::new(offset)))
        .filter(|date| schedule.days.contains(&(date.weekday().num_days_from_monday() as u8)))
        .filter_map(|date| window_on(schedule, date, zone))
        .map(|(start, _)| start)
        .find(|start| *start > now)
}

fn window_on<Tz: TimeZone>(schedule: &Schedule, date: NaiveDate, zone: &Tz) -> Option<(Millis, Millis)> {
    let end_date =
        if schedule.end_minute > schedule.start_minute { date } else { date.checked_add_days(Days::new(1))? };
    let start = local_millis(date, schedule.start_minute, zone)?;
    let end = local_millis(end_date, schedule.end_minute, zone)?;
    (end > start).then_some((start, end))
}

fn local_millis<Tz: TimeZone>(date: NaiveDate, minute: u16, zone: &Tz) -> Option<Millis> {
    let minute = u32::from(minute);
    // Clock changes: use the first of two equal times, and move out of a skipped hour.
    (0..4).find_map(|step| {
        let shifted = minute + step * 30;
        let day = date.checked_add_days(Days::new(u64::from(shifted / 1440)))?;
        match zone.from_local_datetime(&day.and_hms_opt(shifted / 60 % 24, shifted % 60, 0)?) {
            LocalResult::Single(time) | LocalResult::Ambiguous(time, _) => Some(time.timestamp_millis()),
            LocalResult::None => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, Utc};

    fn schedule(days: &[u8], start: u16, end: u16) -> Schedule {
        Schedule {
            id: "s".into(),
            name: "Study".into(),
            days: days.to_vec(),
            start_minute: start,
            end_minute: end,
            enabled: true,
            task: None,
        }
    }

    fn at(zone: &impl TimeZone, day: u32, hour: u32, minute: u32) -> Millis {
        // 7 December 2026 is a Monday.
        zone.with_ymd_and_hms(2026, 12, day, hour, minute, 0).unwrap().timestamp_millis()
    }

    #[test]
    fn window_covers_start_but_not_end() {
        let study = schedule(&[0], 9 * 60, 11 * 60);
        assert_eq!(current_window(&study, at(&Utc, 7, 8, 59), &Utc), None);
        assert_eq!(current_window(&study, at(&Utc, 7, 9, 0), &Utc), Some((at(&Utc, 7, 9, 0), at(&Utc, 7, 11, 0))));
        assert_eq!(current_window(&study, at(&Utc, 7, 11, 0), &Utc), None);
        assert_eq!(current_window(&study, at(&Utc, 8, 10, 0), &Utc), None);
    }

    #[test]
    fn window_can_pass_midnight() {
        let night = schedule(&[0], 22 * 60, 60);
        assert!(current_window(&night, at(&Utc, 7, 23, 0), &Utc).is_some());
        assert!(current_window(&night, at(&Utc, 8, 0, 30), &Utc).is_some());
        assert!(current_window(&night, at(&Utc, 7, 0, 30), &Utc).is_none());
        assert!(current_window(&night, at(&Utc, 8, 23, 0), &Utc).is_none());
    }

    #[test]
    fn local_time_zone_is_used() {
        let zone = FixedOffset::west_opt(5 * 3600).unwrap();
        let study = schedule(&[0], 21 * 60, 23 * 60);
        // Monday 21:30 in New York is already Tuesday in UTC.
        assert!(current_window(&study, at(&Utc, 8, 2, 30), &zone).is_some());
    }

    #[test]
    fn disabled_schedules_do_nothing_and_next_start_is_found() {
        let mut study = schedule(&[0, 2], 9 * 60, 11 * 60);
        assert_eq!(next_start(&study, at(&Utc, 7, 10, 0), &Utc), Some(at(&Utc, 9, 9, 0)));
        assert_eq!(next_start(&study, at(&Utc, 9, 10, 0), &Utc), Some(at(&Utc, 14, 9, 0)));
        study.enabled = false;
        assert_eq!(current_window(&study, at(&Utc, 7, 10, 0), &Utc), None);
        assert_eq!(next_start(&study, at(&Utc, 7, 10, 0), &Utc), None);
    }
}
