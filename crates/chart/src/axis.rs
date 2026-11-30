//! Value-axis scaling ("nice numbers"), Format Axis options and label formatting.

use cella_core::date::{datetime_from_serial, days_in_month_in, serial_from_ymd};
use cella_core::{DateSystem, Value, number_to_text};
use cella_model::{AxisOptions, AxisTimeUnit};
use cella_numfmt::{NumberFormat, format_value};

/// Largest magnitude we plot; bigger values are clamped so ranges stay finite.
pub(crate) const MAX_ABS: f64 = 1e300;

/// An axis scale: `min..=max` with gridlines every `step`, optionally logarithmic and reversed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    /// Logarithmic base (2..=1000); `None` is linear.
    pub log: Option<f64>,
    /// Values run from high to low (`orientation maxMin`).
    pub reversed: bool,
}

impl Scale {
    /// Tick values from `min` to `max` (at most 51): powers of the base on a log axis.
    pub fn ticks(&self) -> Vec<f64> {
        if let Some(base) = self.log {
            return self.log_ticks(base);
        }
        let span = self.max - self.min;
        if !(span.is_finite() && self.step.is_finite() && self.step > 0.0 && span > 0.0) {
            return vec![self.min];
        }
        let n = ((span / self.step).round() as i64).clamp(1, 50);
        (0..=n)
            .map(|i| {
                let off = i as f64 * self.step;
                // Snap away accumulated float error, keeping a bound that isn't a multiple of the
                // step (Excel's fixed minimum) where the options put it.
                let snapped = self.min + (off / self.step).round() * self.step;
                if snapped.abs() < self.step * 1e-9 { 0.0 } else { snapped }
            })
            .collect()
    }

    /// Powers of `base` between `min` and `max`, at most 51 of them.
    fn log_ticks(&self, base: f64) -> Vec<f64> {
        if !(base > 1.0 && base.is_finite() && self.min.is_finite() && self.max.is_finite() && self.min > 0.0 && self.max > self.min) {
            return vec![self.min];
        }
        let (lo, hi) = (self.min.log(base).floor(), self.max.log(base).ceil());
        if !(lo.is_finite() && hi.is_finite()) {
            return vec![self.min];
        }
        let decades = (hi - lo).clamp(0.0, 300.0);
        // A major unit on a log axis is how many powers of the base sit between ticks.
        let every = if self.step.is_finite() && self.step > 1.0 { self.step.min(300.0) } else { (decades / 50.0).ceil().max(1.0) };
        let mut out = Vec::new();
        let mut e = lo;
        while e <= hi + 1e-9 && out.len() < 52 {
            let v = base.powf(e);
            if v.is_finite() && v > 0.0 && v >= self.min * (1.0 - 1e-9) && v <= self.max * (1.0 + 1e-9) {
                out.push(v);
            }
            e += every;
        }
        if out.is_empty() { vec![self.min] } else { out }
    }

    /// Position of `v` along the axis, 0 at `min`, 1 at `max` (clamped to a sane band).
    pub fn frac(&self, v: f64) -> f32 {
        let f = match self.log {
            Some(base) if base > 1.0 => {
                if !(v.is_finite() && v > 0.0 && self.min > 0.0 && self.max > self.min) {
                    // A value a log axis cannot show (zero, negative, a broken scale) sits at the
                    // low end.
                    0.0
                } else {
                    let (lo, hi) = (self.min.log(base), self.max.log(base));
                    ((v.log(base) - lo) / (hi - lo)).clamp(-0.5, 1.5)
                }
            }
            _ => {
                let span = self.max - self.min;
                if !(span.is_finite() && span > 0.0 && v.is_finite()) {
                    return 0.0;
                }
                ((v - self.min) / span).clamp(-0.5, 1.5)
            }
        };
        let f = if self.reversed { 1.0 - f } else { f };
        f as f32
    }
}

pub(crate) fn clean(v: f64) -> f64 {
    if v.is_finite() { v.clamp(-MAX_ABS, MAX_ABS) } else { 0.0 }
}

/// Picks a "nice" scale (steps of 1, 2 or 5 × 10ⁿ, 4–9 gridlines) covering `lo..=hi`.
///
/// `force_zero` always includes 0 (columns, bars, areas). Otherwise 0 is still included when the
/// data sits reasonably close to it (min below 5/6 of max), like common spreadsheet behaviour.
/// A little headroom is added past the data so the extreme value doesn't touch the frame.
pub fn nice_scale(lo: f64, hi: f64, force_zero: bool) -> Scale {
    let (mut lo, mut hi) = (clean(lo), clean(hi));
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    if force_zero || (lo > 0.0 && lo < hi * 5.0 / 6.0) || lo == hi {
        lo = lo.min(0.0);
    }
    if force_zero || (hi < 0.0 && hi > lo * 5.0 / 6.0) || lo == hi {
        hi = hi.max(0.0);
    }
    if lo == hi {
        // Both zero.
        return Scale { min: 0.0, max: 1.0, step: 0.2, log: None, reversed: false };
    }
    let range = hi - lo;
    if hi > 0.0 {
        hi += range * 0.05;
    }
    if lo < 0.0 {
        lo -= range * 0.05;
    }
    let range = hi - lo;
    if !range.is_finite() || range <= 0.0 {
        return Scale { min: 0.0, max: 1.0, step: 0.2, log: None, reversed: false };
    }
    let e = (range / 8.0).log10().floor();
    let mut chosen = None;
    'outer: for k in [e - 1.0, e, e + 1.0, e + 2.0] {
        let p = 10f64.powf(k);
        for m in [1.0, 2.0, 5.0] {
            let s = m * p;
            if !(s.is_finite() && s > 0.0) {
                continue;
            }
            let intervals = (hi / s - 1e-9).ceil() - (lo / s + 1e-9).floor();
            if intervals <= 8.0 {
                chosen = Some(s);
                break 'outer;
            }
        }
    }
    let step = chosen.unwrap_or(range);
    let mut min = (lo / step + 1e-9).floor() * step;
    let mut max = (hi / step - 1e-9).ceil() * step;
    if min.abs() < step * 1e-9 {
        min = 0.0;
    }
    if max.abs() < step * 1e-9 {
        max = 0.0;
    }
    if !(min.is_finite() && max.is_finite()) || max <= min {
        return Scale { min: lo, max: hi, step: range, log: None, reversed: false };
    }
    Scale { min, max, step, log: None, reversed: false }
}

/// A logarithmic scale: bounds rounded out to powers of `base`, at most four decades below data
/// that sits at or below zero (a log axis cannot show it).
fn log_scale(lo: f64, hi: f64, base: f64) -> Scale {
    let fallback = Scale { min: 1.0, max: base.max(10.0), step: 1.0, log: Some(base), reversed: false };
    let (mut lo, mut hi) = (clean(lo), clean(hi));
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    if hi <= 0.0 {
        return Scale { min: 1.0, max: base.powi(4), step: 1.0, log: Some(base), reversed: false };
    }
    if lo <= 0.0 || !lo.is_finite() {
        lo = hi / base.powi(3);
    }
    let e_lo = lo.log(base).floor().clamp(-300.0, 299.0);
    let e_hi = hi.log(base).ceil().clamp(e_lo + 1.0, 300.0);
    let (min, max) = (base.powf(e_lo), base.powf(e_hi));
    if !(min.is_finite() && max.is_finite() && min > 0.0 && max > min) {
        return fallback;
    }
    Scale { min, max, step: 1.0, log: Some(base), reversed: false }
}

/// Applies Format Axis options (bounds, major unit, log base, reverse) to an automatic scale.
/// Hostile values are ignored: a non-finite bound, a bound that leaves no range, a log base
/// outside 2..=1000, a non-positive log bound or a non-positive major unit.
pub(crate) fn axis_scale(lo: f64, hi: f64, force_zero: bool, opts: &AxisOptions) -> Scale {
    let base = opts.log_base.filter(|b| b.is_finite() && (2.0..=1000.0).contains(b));
    let mut s = match base {
        Some(b) => log_scale(lo, hi, b),
        None => nice_scale(lo, hi, force_zero),
    };
    let automatic = s;
    if let Some(m) = opts.min.filter(|v| v.is_finite()) {
        s.min = m;
    }
    if let Some(m) = opts.max.filter(|v| v.is_finite()) {
        s.max = m;
    }
    // A log axis only shows positive values; a bound on the wrong side is dropped.
    if s.log.is_some() {
        if s.min <= 0.0 {
            s.min = automatic.min;
        }
        if s.max <= 0.0 {
            s.max = automatic.max;
        }
    }
    if !(s.min.is_finite() && s.max.is_finite()) || s.max <= s.min {
        s = automatic;
    }
    if let Some(u) = opts.major_unit.filter(|u| u.is_finite() && *u > 0.0) {
        // On a log axis the unit is powers of the base; on a linear one it is a data step. The
        // renderer holds at most 51 ticks, so a crumb-sized unit can't explode the layout.
        s.step = if s.log.is_some() { u.clamp(1.0, 300.0) } else { u.max((s.max - s.min) / 50.0) };
    }
    s.reversed = opts.reversed;
    s
}

/// Exact fixed scale (100% stacked axes).
pub(crate) fn fixed_scale(min: f64, max: f64, step: f64) -> Scale {
    Scale { min, max, step, log: None, reversed: false }
}

/// A number format prepared once and reused for many labels.
pub(crate) struct Fmt {
    general: bool,
    fmt: NumberFormat,
}

impl Fmt {
    pub fn new(code: &str) -> Fmt {
        let t = code.trim();
        let general = t.is_empty() || t.eq_ignore_ascii_case("general");
        Fmt { general, fmt: NumberFormat::parse_cached(if general { "General" } else { t }) }
    }
    /// Formats `v`; `step` (axis labels) fixes the decimals for General.
    pub fn format(&self, v: f64, step: Option<f64>) -> String {
        let mut v = clean(v);
        if let Some(s) = step
            && s > 0.0
            && (v / s).abs() < 1e-9
        {
            v = 0.0;
        }
        if self.general {
            return general_text(v, step);
        }
        let mut t = format_value(&Value::Number(v), &self.fmt, DateSystem::D1900).text;
        if t.chars().count() > 40 {
            t = t.chars().take(40).collect();
        }
        t
    }
}

fn general_text(v: f64, step: Option<f64>) -> String {
    if v == 0.0 {
        return "0".into();
    }
    match step {
        Some(s) if s.is_finite() && s > 0.0 && v.abs() < 1e11 && v.abs() >= 1e-9 => {
            let d = (-s.log10().floor()).clamp(0.0, 10.0) as usize;
            let t = format!("{:.*}", d, v);
            if t.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') { "0".into() } else { t }
        }
        _ => number_to_text(v),
    }
}

/// Formats a number with a format code (General shows up to the precision implied by `step`).
pub fn format_number(v: f64, code: &str, step: Option<f64>) -> String {
    Fmt::new(code).format(v, step)
}

/// Formats a date serial with a format code in the workbook's own date system: what a date axis's
/// tick labels use (a 1904 workbook's serials are 1462 days from a 1900 one's).
pub(crate) fn format_serial(v: f64, code: &str, sys: DateSystem) -> String {
    if !v.is_finite() {
        return String::new();
    }
    let t = format_value(&Value::Number(v), &NumberFormat::parse_cached(code), sys).text;
    t.chars().take(40).collect()
}

// ---------------------------------------------------------------- date axes

/// A **date axis**: the plotted serials run `min..=max` and each point sits at its own date rather
/// than in a slot. Built from the category cells' numbers; `None` when they cannot make a span.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DateAxis {
    pub min: f64,
    pub max: f64,
    /// Values run from high to low (`orientation maxMin`).
    pub reversed: bool,
}

impl DateAxis {
    /// The axis for `values` under `options`: explicit serial bounds win (Excel's Format Axis
    /// bounds on a date axis are dates), otherwise the data's own first and last date.
    pub fn of(values: impl Iterator<Item = f64>, options: &AxisOptions) -> Option<Self> {
        let (lo, hi) = match (options.min, options.max) {
            (Some(a), Some(b)) if a.is_finite() && b.is_finite() && a < b => (a, b),
            _ => {
                let mut lo = f64::INFINITY;
                let mut hi = f64::NEG_INFINITY;
                for v in values.filter(|v| v.is_finite()) {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
                if !(lo.is_finite() && hi.is_finite()) || lo >= hi {
                    return None;
                }
                (lo, hi)
            }
        };
        Some(Self { min: lo, max: hi, reversed: options.reversed })
    }

    /// Position of serial `v` along the axis: 0 at `min`, 1 at `max`, mirrored when reversed.
    pub fn frac(&self, v: f64) -> f32 {
        if !v.is_finite() || !self.min.is_finite() || !self.max.is_finite() || self.max <= self.min {
            return 0.0;
        }
        let f = ((v - self.min) / (self.max - self.min)).clamp(0.0, 1.0);
        (if self.reversed { 1.0 - f } else { f }) as f32
    }

    /// Whether `v` falls inside the plotted window (an explicit bound clips the data to it).
    pub fn holds(&self, v: f64) -> bool {
        v.is_finite() && v >= self.min && v <= self.max
    }

    /// Tick serials from `min` to `max`, one every `step` of `unit` (`None` picks a step from the
    /// span), at most 64. The first tick is the axis's own minimum, as Excel puts it under the
    /// first point.
    pub fn ticks(&self, unit: AxisTimeUnit, step: Option<f64>, sys: DateSystem) -> Vec<f64> {
        let step = step.filter(|s| s.is_finite() && *s >= 1.0).unwrap_or_else(|| auto_date_step(self.max - self.min, unit));
        let mut out = Vec::new();
        let mut v = self.min;
        for _ in 0..4096 {
            if !(v.is_finite() && v <= self.max + 1e-9) || out.len() >= 64 {
                break;
            }
            out.push(v);
            let Some(next) = step_date(v, unit, step, sys) else { break };
            if next <= v {
                break;
            }
            v = next;
        }
        out
    }
}

/// The step an unset major unit picks: the smallest 1/2/5-style step that keeps the axis under
/// about eight ticks, or the largest one when the span is wider than that.
fn auto_date_step(span: f64, unit: AxisTimeUnit) -> f64 {
    const DAYS: [f64; 9] = [1.0, 2.0, 7.0, 14.0, 30.0, 91.0, 182.0, 365.0, 730.0];
    const MONTHS: [f64; 7] = [1.0, 2.0, 3.0, 6.0, 12.0, 24.0, 60.0];
    const YEARS: [f64; 6] = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0];
    let (candidates, count): (&[f64], f64) = match unit {
        AxisTimeUnit::Days => (&DAYS, span.max(1.0)),
        AxisTimeUnit::Months => (&MONTHS, (span / 30.4375).max(1.0)),
        AxisTimeUnit::Years => (&YEARS, (span / 365.25).max(1.0)),
    };
    for c in candidates {
        if count / c <= 8.0 {
            return *c;
        }
    }
    candidates.last().copied().unwrap_or(1.0)
}

/// The serial `step` units after `v`. Months and years are calendar steps, so a month tick keeps
/// the day of the month (clamped to the shorter month's last day) and a year tick survives
/// 29 February.
fn step_date(v: f64, unit: AxisTimeUnit, step: f64, sys: DateSystem) -> Option<f64> {
    match unit {
        AxisTimeUnit::Days => Some(v + step),
        AxisTimeUnit::Months | AxisTimeUnit::Years => {
            let dt = datetime_from_serial(sys, v)?;
            let add = if unit == AxisTimeUnit::Months { step } else { step * 12.0 };
            let add = add.round();
            if !add.is_finite() || add.abs() > 12_000.0 {
                return None;
            }
            let months = i64::from(dt.year) * 12 + i64::from(dt.month) - 1 + add as i64;
            let year = months.div_euclid(12);
            let month = months.rem_euclid(12) + 1;
            if !(1900..=9999).contains(&year) {
                return None;
            }
            let last = days_in_month_in(sys, year as i32, month as u32).max(1);
            serial_from_ymd(sys, year, month, i64::from(dt.day.min(last)))
        }
    }
}
