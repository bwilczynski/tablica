//! Battery percentage and remaining-days estimate from voltage readings.

use chrono::{DateTime, Duration, Utc};

use crate::history::Reading;

/// Battery data older than this does not count: an offline device reports none.
pub const RECENT: Duration = Duration::days(7);
/// How far back the trend reaches. A drain of under 1 %/day needs weeks before
/// it outweighs the steps the voltage arrives in and the flat stretches of the
/// discharge curve.
pub const TREND: Duration = Duration::days(30);
/// The smallest drop, in percent, that gives a days-left estimate, both fitted
/// and measured; less is within a few voltage steps of noise.
const MIN_DROP: f64 = 5.0;
/// Slack for float error when comparing a drop with `MIN_DROP`.
const EPSILON: f64 = 1e-9;
/// A silence longer than this starts the data afresh: the battery may have been
/// swapped or charged while the device was off. The server never schedules a
/// sleep this long (overnight is under a day, the low-battery screen 12 h)
/// unless `refresh_minutes` is set to about 2,880 or more, which leaves the
/// estimate collecting.
const GAP: Duration = Duration::hours(48);

const CURVE: [(f64, f64); 11] = [
    (3.30, 0.0),
    (3.50, 5.0),
    (3.60, 12.0),
    (3.65, 20.0),
    (3.70, 30.0),
    (3.75, 40.0),
    (3.80, 50.0),
    (3.90, 65.0),
    (4.00, 80.0),
    (4.10, 90.0),
    (4.20, 100.0),
];

/// Battery percentage for a cell voltage: piecewise linear, clamped to 0..=100.
pub fn percent(volts: f64) -> f64 {
    let (lo_v, lo_p) = CURVE[0];
    let (hi_v, hi_p) = CURVE[CURVE.len() - 1];
    if volts <= lo_v {
        return lo_p;
    }
    if volts >= hi_v {
        return hi_p;
    }
    for pair in CURVE.windows(2) {
        let ((v0, p0), (v1, p1)) = (pair[0], pair[1]);
        if volts <= v1 {
            return p0 + (p1 - p0) * (volts - v0) / (v1 - v0);
        }
    }
    hi_p
}

#[derive(Debug, Clone, PartialEq)]
pub enum Estimate {
    Collecting { hours: i64 },
    DaysLeft(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Power {
    NoData,
    NoBattery,
    Battery {
        volts: f64,
        percent: f64,
        estimate: Estimate,
    },
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    }
}

/// The latest check-in: its time and the voltage as sent.
pub type LatestBattery = (DateTime<Utc>, Option<f64>);

/// Voltage samples of `readings`, in input order. Zero means no battery.
pub fn samples_from(readings: &[Reading]) -> Vec<(DateTime<Utc>, f64)> {
    readings
        .iter()
        .filter_map(|r| r.battery_v.map(|v| (r.at, v)))
        .collect()
}

pub fn latest_from(r: Option<&Reading>) -> Option<LatestBattery> {
    r.map(|r| (r.at, r.battery_v))
}

/// Battery state as of `now`: the trend from samples within `TREND`, but
/// `NoData` unless a check-in within `RECENT` carried a voltage.
pub fn power_at(
    latest: Option<LatestBattery>,
    samples: &[(DateTime<Utc>, f64)],
    now: DateTime<Utc>,
) -> Power {
    let within = |at: DateTime<Utc>, d: Duration| at > now - d && at <= now;
    let latest = latest.filter(|l| within(l.0, RECENT));
    let samples: Vec<_> = samples
        .iter()
        .filter(|s| within(s.0, TREND))
        .copied()
        .collect();
    let zero = latest.is_some_and(|(_, v)| v == Some(0.0));
    let recent =
        latest.is_some_and(|(_, v)| v.is_some()) || samples.iter().any(|s| within(s.0, RECENT));
    if !zero && !recent {
        return Power::NoData;
    }
    power(latest, &samples)
}

/// Battery state from the latest check-in and the samples (volts, zero for no
/// battery; sorted by time), with no regard to their age. Only the readings
/// after the last zero and the last long silence count.
pub fn power(latest: Option<LatestBattery>, samples: &[(DateTime<Utc>, f64)]) -> Power {
    if latest.is_some_and(|(_, v)| v == Some(0.0)) {
        return Power::NoBattery;
    }
    let mut samples = samples.to_vec();
    if let Some((at, Some(v))) = latest
        && !samples.iter().any(|x| x.0 == at)
    {
        samples.push((at, v));
    }
    samples.sort_by_key(|s| s.0);
    // One sample per time, the last written, as the startup seed keeps them:
    // a retried check-in must not count as a zero-length interval.
    samples.reverse();
    samples.dedup_by_key(|s| s.0);
    samples.reverse();
    if samples.last().is_some_and(|s| s.1 == 0.0) {
        // Missing voltages since do not say a battery is back.
        return Power::NoBattery;
    }
    // A zero reading means the battery was out; the one after may be another.
    let samples = match samples.iter().rposition(|s| s.1 == 0.0) {
        Some(i) => &samples[i + 1..],
        None => &samples[..],
    };
    if samples.is_empty() {
        return Power::NoData;
    }

    let after_gap = (1..samples.len())
        .rev()
        .find(|&i| samples[i].0 - samples[i - 1].0 > GAP)
        .unwrap_or(0);
    let samples = &samples[after_gap..];

    let tail = &samples[samples.len().saturating_sub(4)..];
    let volts = median(tail.iter().map(|s| s.1).collect());
    let current = percent(volts);

    let points: Vec<_> = samples.iter().map(|(at, v)| (*at, percent(*v))).collect();
    // A recharge is a rise of the trailing median of three readings, so one odd
    // reading cannot restart the window; it takes two in a row. The rise in the
    // median at `i` means the raw jump began one reading earlier.
    let pcts: Vec<f64> = points.iter().map(|p| p.1).collect();
    let smoothed: Vec<f64> = (0..pcts.len())
        .map(|i| median(pcts[i.saturating_sub(2)..=i].to_vec()))
        .collect();
    let start = (1..smoothed.len())
        .rev()
        .find(|&i| smoothed[i] - smoothed[i - 1] >= 10.0)
        .map_or(0, |i| i - 1);
    let window = &points[start..];
    let first_at = window[0].0;
    let span = window[window.len() - 1].0 - first_at;
    let collecting = Estimate::Collecting {
        hours: span.num_hours(),
    };

    let estimate = if span < Duration::hours(48) {
        collecting
    } else {
        let day = Duration::days(1).num_milliseconds() as f64;
        let xs: Vec<f64> = window
            .iter()
            .map(|(at, _)| (*at - first_at).num_milliseconds() as f64 / day)
            .collect();
        let n = xs.len() as f64;
        let mean_x = xs.iter().sum::<f64>() / n;
        let mean_y = window.iter().map(|p| p.1).sum::<f64>() / n;
        let sxx: f64 = xs.iter().map(|x| (x - mean_x).powi(2)).sum();
        let sxy: f64 = xs
            .iter()
            .zip(window)
            .map(|(x, p)| (x - mean_x) * (p.1 - mean_y))
            .sum();
        let slope = if sxx > 0.0 { sxy / sxx } else { 0.0 };
        let days = span.num_milliseconds() as f64 / day;
        let start_pct = median(window.iter().take(4).map(|p| p.1).collect());
        let too_small = |drop: f64| drop < MIN_DROP - EPSILON;
        if slope >= 0.0 || too_small(-slope * days) || too_small(start_pct - current) {
            collecting
        } else {
            Estimate::DaysLeft(current / -slope)
        }
    };

    Power::Battery {
        volts,
        percent: current,
        estimate,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, TimeZone, Utc};

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 20, 12, 0, 0).unwrap()
    }

    fn reading(hours_ago: i64, v: Option<f64>) -> Reading {
        Reading {
            at: now() - Duration::hours(hours_ago),
            battery_v: v,
            ..Reading::default()
        }
    }

    fn series(hours: i64, f: impl Fn(i64) -> f64) -> Vec<Reading> {
        (0..=hours)
            .rev()
            .map(|h| reading(h, Some(f(hours - h))))
            .collect()
    }

    #[test]
    fn curve_points_and_clamping() {
        for (v, p) in CURVE {
            assert!((percent(v) - p).abs() < 1e-9, "{v}");
        }
        assert!((percent(3.95) - 72.5).abs() < 1e-9);
        assert_eq!(percent(4.5), 100.0);
        assert_eq!(percent(3.0), 0.0);
    }

    #[test]
    fn median_smooths_a_spike() {
        // The two older readings would pull a median over all six down to 3.70.
        let r = vec![
            reading(5, Some(3.50)),
            reading(4, Some(3.50)),
            reading(3, Some(3.90)),
            reading(2, Some(3.91)),
            reading(1, Some(3.50)),
            reading(0, Some(3.90)),
        ];
        match power(latest_from(r.last()), &samples_from(&r)) {
            Power::Battery { volts, .. } => assert!((volts - 3.90).abs() < 1e-9),
            p => panic!("{p:?}"),
        }
    }

    #[test]
    fn steady_drain_gives_days_left() {
        let r = series(96, |h| 4.00 - 0.20 * h as f64 / 96.0);
        match power(latest_from(r.last()), &samples_from(&r)) {
            Power::Battery {
                estimate: Estimate::DaysLeft(d),
                ..
            } => assert!((d - 6.7).abs() < 0.5, "{d}"),
            p => panic!("{p:?}"),
        }
    }

    #[test]
    fn too_little_history_is_collecting() {
        let r = series(30, |h| 4.00 - 0.01 * h as f64 / 30.0);
        match power(latest_from(r.last()), &samples_from(&r)) {
            Power::Battery { estimate, .. } => {
                assert_eq!(estimate, Estimate::Collecting { hours: 30 })
            }
            p => panic!("{p:?}"),
        }
    }

    #[test]
    fn flat_or_rising_is_collecting() {
        let r = series(96, |_| 3.90);
        assert!(matches!(
            power(latest_from(r.last()), &samples_from(&r)),
            Power::Battery {
                estimate: Estimate::Collecting { .. },
                ..
            }
        ));
    }

    #[test]
    fn recharge_restarts_window() {
        // 86 h of drain, then a recharge followed by 10 h of full readings.
        let mut r = series(96, |h| 4.00 - 0.20 * h as f64 / 96.0);
        r.truncate(r.len() - 11);
        let full = |h: i64| reading(h, Some(4.20 - 0.001 * (10 - h) as f64));
        r.extend((0..=10).rev().map(full));
        match power(latest_from(r.last()), &samples_from(&r)) {
            Power::Battery { estimate, .. } => {
                assert_eq!(estimate, Estimate::Collecting { hours: 10 })
            }
            p => panic!("{p:?}"),
        }
    }

    #[test]
    fn single_low_reading_does_not_restart_window() {
        let mut r = series(96, |h| 4.00 - 0.20 * h as f64 / 96.0);
        r[48].battery_v = Some(3.40);
        match power(latest_from(r.last()), &samples_from(&r)) {
            Power::Battery {
                estimate: Estimate::DaysLeft(d),
                ..
            } => assert!((d - 6.7).abs() < 1.0, "{d}"),
            p => panic!("{p:?}"),
        }
    }

    #[test]
    fn single_high_reading_does_not_restart_window() {
        let mut r = series(96, |h| 4.00 - 0.20 * h as f64 / 96.0);
        r[95].battery_v = Some(4.20);
        assert!(matches!(
            power(latest_from(r.last()), &samples_from(&r)),
            Power::Battery {
                estimate: Estimate::DaysLeft(_),
                ..
            }
        ));
    }

    fn days_left(r: &[Reading]) -> f64 {
        match power(latest_from(r.last()), &samples_from(r)) {
            Power::Battery {
                estimate: Estimate::DaysLeft(d),
                ..
            } => d,
            p => panic!("{p:?}"),
        }
    }

    /// Hourly readings over `days`, the volts from `f(day)` cut to 0.01 V steps.
    fn quantized(days: i64, f: impl Fn(f64) -> f64) -> Vec<Reading> {
        series(days * 24, |h| (f(h as f64 / 24.0) * 100.0).round() / 100.0)
    }

    #[test]
    fn back_from_offline_reports_the_new_voltage() {
        let r = vec![
            reading(10 * 24 + 3, Some(4.00)),
            reading(10 * 24 + 2, Some(4.00)),
            reading(10 * 24 + 1, Some(4.00)),
            reading(0, Some(3.80)),
        ];
        match power(latest_from(r.last()), &samples_from(&r)) {
            Power::Battery { volts, .. } => assert!((volts - 3.80).abs() < 1e-9),
            p => panic!("{p:?}"),
        }
    }

    #[test]
    fn gap_restarts_the_window() {
        // Ten days off, back with a lower (swapped) battery: no trend yet.
        let mut r = series(96, |h| 4.00 - 0.01 * h as f64 / 96.0);
        for x in &mut r {
            x.at -= Duration::days(10);
        }
        r.extend((0..=3).rev().map(|h| reading(h, Some(3.80))));
        assert!(matches!(
            power(latest_from(r.last()), &samples_from(&r)),
            Power::Battery {
                estimate: Estimate::Collecting { hours: 3 },
                ..
            }
        ));
    }

    #[test]
    fn step_under_the_minimum_drop_is_collecting() {
        // 3.93 V for half of 28 days, then 3.90 V: a 4.5 % drop, which the
        // fitted line stretches to about 6.75 %.
        let r = series(28 * 24, |h| if h < 14 * 24 { 3.93 } else { 3.90 });
        assert!(matches!(
            power(latest_from(r.last()), &samples_from(&r)),
            Power::Battery {
                estimate: Estimate::Collecting { .. },
                ..
            }
        ));
    }

    #[test]
    fn sparse_history_with_outages_restarts_at_the_last() {
        // Two readings, or a few between outages: the swap after the last
        // outage starts afresh whatever came before.
        for hours in [vec![10 * 24], vec![20 * 24, 19 * 24, 10 * 24]] {
            let mut r: Vec<Reading> = hours.iter().map(|&h| reading(h, Some(4.00))).collect();
            r.push(reading(0, Some(3.80)));
            assert_eq!(
                power(latest_from(r.last()), &samples_from(&r)),
                Power::Battery {
                    volts: 3.80,
                    percent: 50.0,
                    estimate: Estimate::Collecting { hours: 0 },
                }
            );
        }
    }

    #[test]
    fn exactly_the_minimum_drop_gives_days_left() {
        // 4.12 → 4.07 V is 5 % on the curve, give or take float error.
        let r = series(28 * 24, |h| if h < 14 * 24 { 4.12 } else { 4.07 });
        assert!(days_left(&r) > 0.0);
    }

    #[test]
    fn retried_check_ins_are_one_sample() {
        let r: Vec<Reading> = series(96, |h| 4.00 - 0.20 * h as f64 / 96.0)
            .into_iter()
            .flat_map(|x| [x.clone(), x])
            .collect();
        assert!((days_left(&r) - 6.7).abs() < 0.5);
    }

    #[test]
    fn zero_reading_restarts_the_window() {
        // Battery out (0 V) 6.5 days ago, a different one in since.
        let mut r = series(8 * 24, |h| 4.00 - 0.01 * h as f64 / 24.0);
        for x in &mut r[..36] {
            x.battery_v = Some(4.00);
        }
        r[36].battery_v = Some(0.0);
        for x in &mut r[37..] {
            x.battery_v = Some(3.80);
        }
        assert!(matches!(
            power(latest_from(r.last()), &samples_from(&r)),
            Power::Battery {
                estimate: Estimate::Collecting { .. },
                ..
            }
        ));

        // The battery is out until a voltage says otherwise.
        let r = vec![reading(2, Some(3.9)), reading(1, Some(0.0))];
        let latest = reading(0, None);
        assert_eq!(
            power(latest_from(Some(&latest)), &samples_from(&r)),
            Power::NoBattery
        );
    }

    #[test]
    fn spike_is_smoothed_for_infrequent_check_ins() {
        let r = vec![
            reading(36 * 3, Some(3.90)),
            reading(36 * 2, Some(3.90)),
            reading(36, Some(3.90)),
            reading(0, Some(3.50)),
        ];
        match power(latest_from(r.last()), &samples_from(&r)) {
            Power::Battery { volts, .. } => assert!((volts - 3.90).abs() < 1e-9),
            p => panic!("{p:?}"),
        }
    }

    #[test]
    fn small_drop_is_collecting() {
        // Three days down one 0.01 V step: 1.5 %, under `MIN_DROP`.
        let r = quantized(3, |d| if d < 1.5 { 3.91 } else { 3.90 });
        assert!(matches!(
            power(latest_from(r.last()), &samples_from(&r)),
            Power::Battery {
                estimate: Estimate::Collecting { hours: 72 },
                ..
            }
        ));
    }

    #[test]
    fn fast_start_then_flat_uses_the_whole_discharge() {
        // Issue #44's family device: 4.00 → 3.92 V in the first week, flat for
        // five days, then 3.92 → 3.90 V. Over all 17 days that is 15 % at about
        // 0.9 %/day, so ~74 days from 65 %; its last week alone gave 42–364.
        let r = quantized(17, |d| {
            if d < 7.0 {
                4.00 - 0.08 * d / 7.0
            } else if d < 12.0 {
                3.92
            } else {
                3.92 - 0.02 * (d - 12.0) / 5.0
            }
        });
        let d = days_left(&r);
        assert!((55.0..95.0).contains(&d), "{d}");
    }

    #[test]
    fn power_at_trend_and_recency() {
        let r = series(96, |h| 4.00 - 0.20 * h as f64 / 96.0);
        let s = samples_from(&r);
        let latest = latest_from(r.last());
        assert_eq!(power_at(latest, &s, now()), power(latest, &s));

        // Offline past `RECENT`: no data, though the samples are in `TREND`.
        let later = now() + RECENT + Duration::seconds(1);
        assert_eq!(power_at(latest, &s, later), Power::NoData);
        assert!(matches!(
            power_at(latest, &s, now() + RECENT - Duration::seconds(1)),
            Power::Battery { .. }
        ));

        // A check-in without a voltage brings no data of its own: samples
        // within `RECENT` of it are still used, older ones are not.
        let at = now() + Duration::days(8);
        assert_eq!(power_at(Some((at, None)), &s, at), Power::NoData);
        let near = now() + Duration::days(2);
        assert!(matches!(
            power_at(Some((near, None)), &s, near),
            Power::Battery { .. }
        ));
        assert_eq!(
            power_at(Some((near, Some(0.0))), &s, near),
            Power::NoBattery
        );

        // Samples at or before `now - TREND`, or after `now`, are left out.
        let edge = vec![
            (now() - TREND, 3.0),
            (now() - TREND + Duration::seconds(1), 4.0),
            (now(), 4.0),
            (now() + Duration::seconds(1), 3.0),
        ];
        match power_at(None, &edge, now()) {
            Power::Battery { volts, .. } => assert!((volts - 4.0).abs() < 1e-9),
            p => panic!("{p:?}"),
        }
    }

    #[test]
    fn zero_volts() {
        let r = vec![reading(1, Some(3.9)), reading(0, Some(0.0))];
        assert_eq!(
            power(latest_from(r.last()), &samples_from(&r)),
            Power::NoBattery
        );

        let mut r = series(96, |h| 4.00 - 0.20 * h as f64 / 96.0);
        r[40].battery_v = Some(0.0);
        assert!(matches!(
            power(latest_from(r.last()), &samples_from(&r)),
            Power::Battery {
                estimate: Estimate::DaysLeft(_),
                ..
            }
        ));

        let r = vec![
            reading(3, Some(3.9)),
            reading(2, Some(0.0)),
            reading(1, Some(3.9)),
        ];
        let latest = reading(0, None);
        assert!(matches!(
            power(latest_from(Some(&latest)), &samples_from(&r)),
            Power::Battery { .. }
        ));

        assert_eq!(power(latest_from(None), &samples_from(&[])), Power::NoData);
        assert_eq!(
            power(latest_from(Some(&latest)), &samples_from(&[])),
            Power::NoData
        );
    }

    #[test]
    fn latest_zero_then_missing() {
        let r = series(10, |_| 3.9);
        let t = now() + Duration::hours(1);
        assert_eq!(
            power(Some((t, Some(0.0))), &samples_from(&r)),
            Power::NoBattery
        );
        assert!(matches!(
            power(Some((t, None)), &samples_from(&r)),
            Power::Battery { .. }
        ));
    }
}
