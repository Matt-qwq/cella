//! The AutoFilter's criteria, evaluated against a sheet: which rows of a filter's range it hides.
//!
//! This lives in the model because two layers ask the same question: the engine when a filter is
//! applied, and the XLSX reader when a file says a row is hidden — one `hidden` attribute cannot
//! say whether the filter or a person hid it, so the reader keeps a row the filter would have
//! shown as a hand-hidden one (`heal_filter_hidden`). A second copy of the rules would drift.

use std::cmp::Ordering;

use cella_core::{CellRef, Value};

use crate::display::cell_text;
use crate::{AutoFilter, FilterCriterion, Sheet, Workbook};

fn custom_ok(v: &Value, text: &str, op: &str, crit: &str) -> bool {
    let num = cella_core::parse::parse_number_text(crit);
    let cmp = match (v.as_f64(), num) {
        (Some(a), Some(b)) => a.partial_cmp(&b),
        // A numeric ordering comparison only matches numbers; blanks and text never do.
        (None, Some(_)) if matches!(op, "<" | "<=" | ">" | ">=") => None,
        _ => Some(cella_core::compare_text(text, crit)),
    };
    let wild = || wildcard(&text.to_lowercase(), &crit.to_lowercase());
    match op {
        "=" => {
            if crit.contains(['*', '?']) {
                wild()
            } else {
                cmp == Some(Ordering::Equal)
            }
        }
        "<>" => {
            if crit.contains(['*', '?']) {
                !wild()
            } else {
                cmp != Some(Ordering::Equal)
            }
        }
        ">" => cmp == Some(Ordering::Greater),
        "<" => cmp == Some(Ordering::Less),
        ">=" => matches!(cmp, Some(Ordering::Greater | Ordering::Equal)),
        "<=" => matches!(cmp, Some(Ordering::Less | Ordering::Equal)),
        "beginsWith" => text.to_lowercase().starts_with(&crit.to_lowercase()),
        "endsWith" => text.to_lowercase().ends_with(&crit.to_lowercase()),
        "contains" => text.to_lowercase().contains(&crit.to_lowercase()),
        "notContains" => !text.to_lowercase().contains(&crit.to_lowercase()),
        _ => true,
    }
}

pub fn filter_blank(v: &Value) -> bool {
    v.is_empty() || matches!(v, Value::Text(t) if t.is_empty())
}

struct CriterionPlan {
    /// A value filter compares against a set. Comparing one value at a time cost a comparison per
    /// selected value per row: a 500-value selection over a million rows was half a billion.
    sets: Vec<Option<std::collections::HashSet<String>>>,
}

impl CriterionPlan {
    fn new(af: &AutoFilter) -> CriterionPlan {
        CriterionPlan {
            sets: af
                .criteria
                .iter()
                .map(|(_, c)| match c {
                    FilterCriterion::Values { values, .. } => Some(values.iter().map(|v| v.to_ascii_lowercase()).collect()),
                    _ => None,
                })
                .collect(),
        }
    }
}

/// Whether a number format is Excel's General (what a value shows as itself).
fn is_general(code: &str) -> bool {
    code.trim().eq_ignore_ascii_case("general")
}

/// ASCII-lowercase `s` into `buf`: the comparison is `eq_ignore_ascii_case`, which folds ASCII only.
fn lower_into<'a>(buf: &'a mut String, s: &str) -> &'a str {
    buf.clear();
    buf.extend(s.chars().map(|c| c.to_ascii_lowercase()));
    buf.as_str()
}

fn evaluate(wb: &Workbook, sh: &Sheet, af: &AutoFilter, stats: &std::collections::HashMap<usize, (Option<f64>, f64)>) -> Vec<(u32, bool)> {
    let from = af.range.start.row + 1;
    let to = af.range.end.row;
    if to < from {
        return Vec::new();
    }
    let plan = CriterionPlan::new(af);

    {
        // A filter over a big range is a scan of read-only data: split it across threads.
        const PAR_MIN_ROWS: u32 = 100_000;
        const CHUNK: u32 = 16_384;
        if to - from >= PAR_MIN_ROWS {
            use rayon::prelude::*;
            let chunks: Vec<(u32, u32)> = (from..=to).step_by(CHUNK as usize).map(|f| (f, to.min(f + CHUNK - 1))).collect();
            let parts: Vec<Vec<(u32, bool)>> = chunks.par_iter().map(|(f, t)| evaluate_rows(wb, sh, af, stats, &plan, *f, *t)).collect();
            return parts.into_iter().flatten().collect();
        }
    }
    evaluate_rows(wb, sh, af, stats, &plan, from, to)
}

/// One pass over `from..=to`, deciding row by row.
fn evaluate_rows(
    wb: &Workbook,
    sh: &Sheet,
    af: &AutoFilter,
    col_stats: &std::collections::HashMap<usize, (Option<f64>, f64)>,
    plan: &CriterionPlan,
    from: u32,
    to: u32,
) -> Vec<(u32, bool)> {
    let mut hide = Vec::with_capacity(to.saturating_sub(from).saturating_add(1) as usize);
    let mut lower = String::new();
    let mut plain = String::new();
    for row in from..=to {
        let visible = row_visible(wb, sh, af, col_stats, plan, &mut lower, &mut plain, row);
        hide.push((row, !visible));
    }
    hide
}

/// Whether `row` passes every criterion of `af`: the row's visibility, not its hidden bit.
///
/// `lower` and `plain` are scratch strings the caller keeps across rows: a scan of a million rows
/// must not allocate one per row, and the two cases that compare text both need a folded copy.
#[allow(clippy::too_many_arguments)]
fn row_visible(
    wb: &Workbook,
    sh: &Sheet,
    af: &AutoFilter,
    col_stats: &std::collections::HashMap<usize, (Option<f64>, f64)>,
    plan: &CriterionPlan,
    lower: &mut String,
    plain: &mut String,
    row: u32,
) -> bool {
    for (i, (off, crit)) in af.criteria.iter().enumerate() {
        let c = CellRef::new(row, af.range.start.col + off);
        let v = sh.value(c);
        let ok = match crit {
            FilterCriterion::Values { blanks, .. } => {
                if filter_blank(&v) {
                    *blanks
                } else {
                    let text = cell_text(wb, sh, c);
                    let hit = plan.sets.get(i).and_then(Option::as_ref).is_some_and(|set| set.contains(lower_into(lower, &text)));
                    // A criterion may give the value as typed rather than as displayed ("1000"
                    // for a cell shown as "1,000"), so the value's own text counts too. A
                    // General cell shows exactly that text, so only a formatted cell can
                    // match here and the second formatting is not paid per row.
                    hit || (!is_general(wb.styles.get(sh.style_id(c)).num_fmt.as_str()) && {
                        let plain_text = v.display();
                        plan.sets.get(i).and_then(Option::as_ref).is_some_and(|set| set.contains(lower_into(plain, &plain_text)))
                    })
                }
            }
            FilterCriterion::Custom { a, b, and } => {
                let text = cell_text(wb, sh, c);
                let x = custom_ok(&v, &text, &a.0, &a.1);
                match b {
                    Some(b) => {
                        let y = custom_ok(&v, &text, &b.0, &b.1);
                        if *and { x && y } else { x || y }
                    }
                    None => x,
                }
            }
            FilterCriterion::Top10 { bottom, .. } => match (v.as_f64(), col_stats.get(&i)) {
                (Some(n), Some((thr, _))) => {
                    let thr = thr.unwrap_or(n);
                    if *bottom { n <= thr } else { n >= thr }
                }
                _ => false,
            },
            FilterCriterion::AboveAverage(above) => match (v.as_f64(), col_stats.get(&i)) {
                (Some(n), Some((_, avg))) => {
                    if *above {
                        n > *avg
                    } else {
                        n < *avg
                    }
                }
                _ => false,
            },
            FilterCriterion::FillColor(col) => wb.styles.get(sh.style_id(c)).fill.fg == *col,
            FilterCriterion::FontColor(col) => wb.styles.get(sh.style_id(c)).font.color == *col,
            // Icons are not evaluated here: the row keeps its current visibility.
            FilterCriterion::Icon { .. } => !sh.is_row_hidden(row),
        };
        if !ok {
            return false;
        }
    }
    true
}

/// The per-criterion Top 10 threshold and average, computed once per filter rather than per row.
fn col_stats(sh: &Sheet, af: &AutoFilter) -> std::collections::HashMap<usize, (Option<f64>, f64)> {
    let r = af.range;
    let mut stats: std::collections::HashMap<usize, (Option<f64>, f64)> = std::collections::HashMap::new();
    for (i, (off, c)) in af.criteria.iter().enumerate() {
        if matches!(c, FilterCriterion::Top10 { .. } | FilterCriterion::AboveAverage(_)) {
            let col = r.start.col + off;
            let mut nums: Vec<f64> = (r.start.row + 1..=r.end.row).filter_map(|row| sh.value(CellRef::new(row, col)).as_f64()).collect();
            let avg = if nums.is_empty() { 0.0 } else { nums.iter().sum::<f64>() / nums.len() as f64 };
            let thr = match c {
                FilterCriterion::Top10 { bottom, percent, count } => {
                    nums.sort_by(|a, b| if *bottom { a.partial_cmp(b) } else { b.partial_cmp(a) }.unwrap_or(Ordering::Equal));
                    let k = if *percent { ((nums.len() as f64) * (*count as f64) / 100.0).ceil() as usize } else { *count as usize };
                    let k = k.clamp(1, nums.len().max(1));
                    nums.get(k - 1).copied()
                }
                _ => None,
            };
            stats.insert(i, (thr, avg));
        }
    }
    stats
}

/// The rows of `af`'s range that fail its criteria, `(row, hidden)`, in order.
pub fn hidden_rows(wb: &Workbook, sh: &Sheet, af: &AutoFilter) -> Vec<(u32, bool)> {
    evaluate(wb, sh, af, &col_stats(sh, af))
}

/// Which of `rows` the filter hides — the same answer [`hidden_rows`] gives, for a handful of
/// rows instead of the whole range. A reader that has a file's hidden rows asks this: the range
/// can be a million rows long and only the hidden ones need an answer.
pub fn hidden_among(wb: &Workbook, sh: &Sheet, af: &AutoFilter, rows: &[u32]) -> Vec<u32> {
    let stats = col_stats(sh, af);
    let plan = CriterionPlan::new(af);
    let (mut lower, mut plain) = (String::new(), String::new());
    rows.iter().copied().filter(|row| !row_visible(wb, sh, af, &stats, &plan, &mut lower, &mut plain, *row)).collect()
}

/// Excel's `*`/`?` wildcard match, with `~` escaping either; `text` is already lowercased when the
/// comparison ignores case.
pub fn wildcard(text: &str, pat: &str) -> bool {
    wildcard_chars(text, &parse_pattern(pat))
}

/// The pattern of [`wildcard`], parsed once: each entry is a character and whether `~` escaped it.
pub fn parse_pattern(pat: &str) -> Vec<(char, bool)> {
    let mut p = Vec::new();
    let mut it = pat.chars();
    while let Some(c) = it.next() {
        if c == '~' {
            if let Some(n) = it.next() {
                p.push((n, true));
            }
        } else {
            p.push((c, false));
        }
    }
    p
}

/// [`wildcard`] against a pattern that was already parsed.
pub fn wildcard_chars(text: &str, p: &[(char, bool)]) -> bool {
    let t: Vec<char> = text.chars().collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let (mut star, mut mark) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == ('?', false) || (p[pi].0 == t[ti] && p[pi] != ('*', false))) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == ('*', false) {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(sp) = star {
            pi = sp + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == ('*', false) {
        pi += 1;
    }
    pi == p.len()
}
