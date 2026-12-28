//! Benchmark probe: two-pair `COUNTIFS(A:A,">0",B:B,"ok")`, whole columns vs
//! equivalent finite ranges, sparse vs dense sheets, 100,000 and 1,048,576 rows.
//! Fixed matrix (8 cases, 7 timed reps, median), one child process per case so
//! peak RSS is per-case. Each rep is a fresh `evaluate_expr` (no cached answer),
//! verified against a count tallied independently during generation. Timings and
//! `eval_delta_kb` (peak VmHWM minus VmHWM right after build) are printed per
//! case; sparse sheets store one row in 100, plus the last row. Release only:
//!   cargo run --release -p cella-calc --example perf_countifs

use std::process::ExitCode;
use std::time::Instant;

use cella_calc::recalc::evaluate_expr;
use cella_core::{CellRef, Value};
use cella_model::{Cell, Workbook};

const ROWS: [u32; 2] = [100_000, 1_048_576];
const REPS: usize = 7;
const SPARSE_STEP: u32 = 100;
const AT: CellRef = CellRef::new(0, 3); // D1; never stored, so it extends no used range

/// Case index 0..8: rows outer, then dense|sparse, then whole|finite.
fn case_at(idx: usize) -> (u32, bool, bool) {
    (ROWS[idx / 4], idx / 2 % 2 == 1, idx.is_multiple_of(2)) // (rows, sparse, whole)
}

fn vmhwm_kb() -> u64 {
    let Ok(s) = std::fs::read_to_string("/proc/self/status") else {
        return 0;
    };
    s.lines().find_map(|l| l.strip_prefix("VmHWM:")).and_then(|r| r.split_whitespace().next()).and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// Fixed pattern (no RNG), by stored ordinal n: A cycles (n%7)-2, B is "ok" for
/// even n. Returns workbook, independently tallied expected count, stored count.
fn build(rows: u32, sparse: bool) -> (Workbook, u64, u64) {
    let mut wb = Workbook::new();
    let sh = wb.sheet_mut(0).expect("first sheet");
    let (mut expected, mut stored) = (0u64, 0u64);
    for r in 0..rows {
        if sparse && (r + 1) % SPARSE_STEP != 0 && r + 1 != rows {
            continue;
        }
        let n = stored / 2; // ordinal, not row: sparse rows are all odd-rowed, B never "ok" there
        let a = (n % 7) as f64 - 2.0;
        let ok = n % 2 == 0;
        if a > 0.0 && ok {
            expected += 1;
        }
        sh.cells.set(CellRef::new(r, 0), Cell::value(Value::number(a)));
        let b = if ok { "ok" } else { "no" };
        sh.cells.set(CellRef::new(r, 1), Cell::value(Value::text(b)));
        stored += 2;
    }
    (wb, expected, stored)
}

fn run_case(idx: usize) -> Result<(), String> {
    let (rows, sparse, whole) = case_at(idx);
    let density = if sparse { "sparse" } else { "dense" };
    let shape = if whole { "whole" } else { "finite" };
    let formula = if whole { "COUNTIFS(A:A,\">0\",B:B,\"ok\")".to_string() } else { format!("COUNTIFS(A1:A{rows},\">0\",B1:B{rows},\"ok\")") };
    let expr = cella_formula::parse(&formula).map_err(|e| format!("parse `{formula}`: {e:?}"))?;
    let t = Instant::now();
    let (wb, expected, stored) = build(rows, sparse);
    let gen_ms = t.elapsed().as_secs_f64() * 1e3;
    let rss_after_build_kb = vmhwm_kb();
    let check = || -> Result<(), String> {
        let v = evaluate_expr(&wb, 0, AT, &expr);
        std::hint::black_box(&v);
        if v.as_f64() == Some(expected as f64) {
            Ok(())
        } else {
            Err(format!("shape={shape} density={density} rows={rows}: got {v:?}, want {expected}"))
        }
    };
    check()?; // untimed warmup, still verified
    let mut reps = Vec::with_capacity(REPS);
    for _ in 0..REPS {
        let t = Instant::now();
        check()?;
        reps.push(t.elapsed().as_secs_f64() * 1e3);
    }
    reps.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let peak_rss_kb = vmhwm_kb();
    println!("case={idx} shape={shape} density={density} rows={rows} stored={stored} expected={expected}");
    println!("gen_ms={gen_ms:.3} rep_ms={reps:?} median_ms={:.3}", reps[REPS / 2]);
    println!("rss_after_build_kb={rss_after_build_kb} peak_rss_kb={peak_rss_kb} eval_delta_kb={}", peak_rss_kb.saturating_sub(rss_after_build_kb));
    println!("verify=ok");
    Ok(())
}

fn main() -> ExitCode {
    if let Err(e) = run() {
        eprintln!("perf_countifs: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<(), String> {
    if let Some(a) = std::env::args().nth(1) {
        let idx: usize = a.strip_prefix("--one=").and_then(|v| v.parse().ok()).ok_or_else(|| format!("bad argument `{a}`; run with no arguments"))?;
        if idx >= 8 {
            return Err(format!("case index {idx} out of range 0..8"));
        }
        return run_case(idx);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut failed = 0usize;
    for idx in 0..8 {
        let (rows, sparse, whole) = case_at(idx);
        println!(
            "== case={idx} rows={rows} density={} shape={} (separate process)",
            if sparse { "sparse" } else { "dense" },
            if whole { "whole" } else { "finite" }
        );
        let ok = std::process::Command::new(&exe).arg(format!("--one={idx}")).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            failed += 1;
            eprintln!("perf_countifs: case {idx} failed");
        }
    }
    if failed > 0 {
        return Err(format!("{failed} case(s) failed"));
    }
    Ok(())
}
