//! End-to-end workbook benchmark: one synthetic XLSX through its whole life —
//! open, cell edit, full recalculation, save, reopen-and-verify — at 100,000 and
//! 1,000,000 rows, each phase timed separately in its own process.
//!
//! The fixture is the reference perf workload (`crates/engine/examples/bench.rs`:
//! six value columns, `G = B*C+D` down the sheet, `H` a chained running sum).
//! Generate it once (this is fixture generation, not a measurement):
//!
//! ```text
//! scripts/build.sh run --release -p cella-engine --example bench -- 100000 plan/perf-e2e/bench-100000.xlsx
//! scripts/build.sh run --release -p cella-engine --example bench -- 1000000 plan/perf-e2e/bench-1000000.xlsx
//! ```
//!
//! Then measure (release, through `scripts/build.sh` so the run stays inside the
//! repo's memory/CPU budget — a 1M-row workbook needs real RAM):
//!
//! ```text
//! scripts/build.sh run --release -p cella-engine --example bench_e2e
//! ```
//!
//! Each child process runs the whole sequence once and reports, per phase:
//! `open_ms` (file.open), `edit_manual_ms` (one B-cell edit with calculation set
//! to manual, so no recalc rides along — verified by the old G/H values still
//! standing), `full_recalc_ms` (`formulas.calculateNow` over the dirty chain),
//! `edit_autocalc_ms` (the same cell edited again with automatic calculation,
//! so the dependent G row and H suffix recalculate inside the edit),
//! `save_ms` (file.saveAs to a copy path — the fixture is never the target, and
//! the parent hashes it before and after to prove it), `reopen_ms` (open of the saved file in a fresh
//! session), plus VmHWM peak RSS after open / after recalc / after save. The
//! parent discards one warmup child per size, keeps 5 timed children, and
//! prints per-phase medians (and minima). Reopening verifies row count, sample
//! values at rows 1/2/mid/last against an independently recomputed pattern
//! (including both edits), and that G/H formulas survived the save — the same
//! samples are printed for comparison against another spreadsheet opening the
//! same fixture file.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use cella_core::CellRef;
use cella_engine::Session;
use serde_json::json;

const ROWS: [usize; 2] = [100_000, 1_000_000];
const REPS: usize = 5;
const EDIT1: f64 = 424_242.0;
const EDIT2: f64 = 987_654.0;
const PHASES: [&str; 6] = ["open_ms", "edit_manual_ms", "full_recalc_ms", "edit_autocalc_ms", "save_ms", "reopen_ms"];

/// A monotonic reading for the report. The workspace lint that forbids `Instant`
/// elsewhere exists so timings go through one auditable call site; mirror that.
fn now() -> Instant {
    Instant::now()
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join("plan/perf-e2e")
}

fn fixture_path(rows: usize) -> PathBuf {
    fixture_dir().join(format!("bench-{rows}.xlsx"))
}

fn out_path(rows: usize) -> PathBuf {
    fixture_dir().join(format!("out-{rows}.xlsx"))
}

fn exec(session: &mut Session, id: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
    session.execute(id, params).map_err(|e| e.to_string())
}

fn vmhwm_kb() -> u64 {
    let Ok(s) = std::fs::read_to_string("/proc/self/status") else {
        return 0;
    };
    s.lines().find_map(|l| l.strip_prefix("VmHWM:")).and_then(|r| r.split_whitespace().next()).and_then(|n| n.parse().ok()).unwrap_or(0)
}

fn active_sheet(s: &Session) -> Result<&cella_model::Sheet, String> {
    let doc = s.doc().map_err(|e| e.to_string())?;
    doc.wb.active().ok_or_else(|| "no active sheet".to_string())
}

fn num_at(s: &Session, row1: u32, col: u32) -> Result<f64, String> {
    let at = CellRef::new(row1 - 1, col);
    active_sheet(s)?.value(at).as_f64().ok_or_else(|| format!("{at} is not a number"))
}

fn formula_at(s: &Session, row1: u32, col: u32) -> Result<String, String> {
    let at = CellRef::new(row1 - 1, col);
    active_sheet(s)?.cell(at).and_then(|c| c.formula).and_then(|f| f.text_at(at)).ok_or_else(|| format!("no formula at {}", at.a1()))
}

fn used_rows(s: &Session) -> Result<usize, String> {
    active_sheet(s)?.used_range().map(|r| r.end.row as usize + 1).ok_or_else(|| "sheet has no used range".to_string())
}

/// Formula text without the leading `=` and without whitespace, for exact
/// comparison against the pattern the fixture was generated with.
fn normalize_formula(f: &str) -> String {
    let f = f.trim();
    let f = f.strip_prefix('=').unwrap_or(f);
    f.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Expected (row, G, H) at the sampled rows, recomputed from the fixture pattern
/// (`bench.rs`: B=n, C=n%97, D=(n%13)*1.5, G=B*C+D, H running sum of G) with the
/// mid-row B cell holding `edit`. Independent of the workbook under test.
fn expected(rows: usize, mid: u32, edit: f64) -> Vec<(u32, f64, f64)> {
    let wanted = [1u32, 2, mid, rows as u32];
    let mut h = 0.0f64;
    let mut out = Vec::new();
    for n in 0..rows {
        let row = (n + 1) as u32;
        let b = if row == mid { edit } else { n as f64 };
        let g = b * ((n % 97) as f64) + ((n % 13) as f64) * 1.5;
        h += g;
        if wanted.contains(&row) {
            out.push((row, g, h));
        }
    }
    out
}

fn verify_samples(s: &Session, rows: usize, mid: u32, edit: f64, phase: &str) -> Result<(), String> {
    if used_rows(s)? != rows {
        return Err(format!("{phase}: used rows != {rows}"));
    }
    for (row, g, h) in expected(rows, mid, edit) {
        let gv = num_at(s, row, 6)?;
        let hv = num_at(s, row, 7)?;
        // Exact: every value is an integer or a multiple of 0.5 and the running
        // sum stays well inside 2^52, so sequential f64 addition is exact here
        // and a tolerance would only hide real drift at the last row.
        if gv != g || hv != h {
            return Err(format!("{phase} row {row}: G={gv} want {g}, H={hv} want {h}"));
        }
    }
    let gf = formula_at(s, mid, 6)?;
    if normalize_formula(&gf) != format!("B{mid}*C{mid}+D{mid}") {
        return Err(format!("{phase}: G{mid} formula is `{gf}`"));
    }
    let last = rows as u32;
    let hf = formula_at(s, last, 7)?;
    if normalize_formula(&hf) != format!("H{}+G{last}", last - 1) {
        return Err(format!("{phase}: H{last} formula is `{hf}`"));
    }
    let h1 = formula_at(s, 1, 7)?;
    if normalize_formula(&h1) != "G1" {
        return Err(format!("{phase}: H1 formula is `{h1}`"));
    }
    Ok(())
}

fn sample_line(s: &Session, rows: usize, mid: u32) -> String {
    let mut parts = Vec::new();
    for row in [1u32, 2, 1000, mid, rows as u32] {
        let b = num_at(s, row, 1).unwrap_or(f64::NAN);
        let g = num_at(s, row, 6).unwrap_or(f64::NAN);
        let h = num_at(s, row, 7).unwrap_or(f64::NAN);
        parts.push(format!("r{row}:B={b} G={g} H={h}"));
    }
    parts.join("; ")
}

fn run_one(rows: usize) -> Result<(), String> {
    let mid = (rows / 2 + 1) as u32; // 1-based edited row
    let fixture = fixture_path(rows);
    if !fixture.exists() {
        return Err(format!("fixture missing: {} (generate it with the bench example first, see header)", fixture.display()));
    }
    let before_edit = f64::from(mid - 1); // B at the mid row before any edit (n = mid-1)
    let mut s = Session::new();
    s.new_workbook();
    let t = now();
    exec(&mut s, "file.open", json!({"path": fixture.to_string_lossy().into_owned()}))?;
    let open_ms = t.elapsed().as_secs_f64() * 1e3;
    let rss_after_open_kb = vmhwm_kb();
    verify_samples(&s, rows, mid, before_edit, "open")?;

    exec(&mut s, "formulas.calculationOptions", json!({"mode": "manual"}))?;
    let t = now();
    exec(&mut s, "cell.set", json!({"cell": format!("B{mid}"), "input": EDIT1.to_string()}))?;
    let edit_manual_ms = t.elapsed().as_secs_f64() * 1e3;
    if num_at(&s, mid, 1)? != EDIT1 {
        return Err(format!("manual edit did not land in B{mid}"));
    }
    // Manual: the edit stands, nothing recalculated yet.
    verify_samples(&s, rows, mid, before_edit, "manual edit")?;

    let t = now();
    let recalc = exec(&mut s, "formulas.calculateNow", json!({}))?;
    let full_recalc_ms = t.elapsed().as_secs_f64() * 1e3;
    let recalc_cells = recalc.get("cells").and_then(serde_json::Value::as_u64).unwrap_or(0);
    verify_samples(&s, rows, mid, EDIT1, "calculateNow")?;
    let rss_after_recalc_kb = vmhwm_kb();

    // Back to automatic (nothing dirty, so the switch itself recalculates nothing).
    exec(&mut s, "formulas.calculationOptions", json!({"mode": "automatic"}))?;
    let t = now();
    exec(&mut s, "cell.set", json!({"cell": format!("B{mid}"), "input": EDIT2.to_string()}))?;
    let edit_autocalc_ms = t.elapsed().as_secs_f64() * 1e3;
    if num_at(&s, mid, 1)? != EDIT2 {
        return Err(format!("auto edit did not land in B{mid}"));
    }
    verify_samples(&s, rows, mid, EDIT2, "auto edit")?;

    let out = out_path(rows);
    let t = now();
    exec(&mut s, "file.saveAs", json!({"path": out.to_string_lossy().into_owned()}))?;
    let save_ms = t.elapsed().as_secs_f64() * 1e3;
    let rss_after_save_kb = vmhwm_kb();
    drop(s);

    let mut s2 = Session::new();
    s2.new_workbook();
    let t = now();
    exec(&mut s2, "file.open", json!({"path": out.to_string_lossy().into_owned()}))?;
    let reopen_ms = t.elapsed().as_secs_f64() * 1e3;
    verify_samples(&s2, rows, mid, EDIT2, "reopen")?;
    let peak_rss_kb = vmhwm_kb();

    println!("case rows={rows} mid={mid}");
    println!(
        "times open_ms={open_ms:.3} edit_manual_ms={edit_manual_ms:.3} full_recalc_ms={full_recalc_ms:.3} edit_autocalc_ms={edit_autocalc_ms:.3} save_ms={save_ms:.3} reopen_ms={reopen_ms:.3}"
    );
    println!("recalc_cells={recalc_cells}");
    println!(
        "rss_after_open_kb={rss_after_open_kb} rss_after_recalc_kb={rss_after_recalc_kb} rss_after_save_kb={rss_after_save_kb} peak_rss_kb={peak_rss_kb}"
    );
    println!("samples {}", sample_line(&s2, rows, mid));
    println!("verify=ok");
    Ok(())
}

fn parse_times(stdout: &str) -> Option<[f64; 6]> {
    let line = stdout.lines().find(|l| l.starts_with("times "))?;
    let mut out = [0.0f64; 6];
    for (i, phase) in PHASES.iter().enumerate() {
        let token = line.split_whitespace().find(|t| t.starts_with(&format!("{phase}=")))?;
        out[i] = token.split('=').nth(1)?.parse().ok()?;
    }
    Some(out)
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = values.len();
    if n.is_multiple_of(2) && n > 0 { (values[n / 2 - 1] + values[n / 2]) / 2.0 } else { values[n / 2] }
}

fn sha256_of(path: &std::path::Path) -> Result<String, String> {
    let out = std::process::Command::new("sha256sum").arg(path).output().map_err(|e| format!("sha256sum {}: {e}", path.display()))?;
    if !out.status.success() {
        return Err(format!("sha256sum {} failed", path.display()));
    }
    String::from_utf8_lossy(&out.stdout).split_whitespace().next().map(str::to_string).ok_or_else(|| "empty sha256sum output".to_string())
}

fn run_parent() -> Result<(), String> {
    if let Ok(avg) = std::fs::read_to_string("/proc/loadavg") {
        println!("loadavg_before: {}", avg.trim());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    for rows in ROWS {
        let fixture = fixture_path(rows);
        let sha_before = sha256_of(&fixture)?;
        println!("fixture rows={rows} sha256_before={sha_before}");
        let mut phases: [Vec<f64>; 6] = Default::default();
        for rep in 0..=REPS {
            let out = std::process::Command::new(&exe).arg(rows.to_string()).output().map_err(|e| format!("spawn child: {e}"))?;
            print!("{}", String::from_utf8_lossy(&out.stdout));
            if !out.status.success() {
                eprint!("{}", String::from_utf8_lossy(&out.stderr));
                return Err(format!("child rows={rows} rep={rep} failed with {}", out.status));
            }
            if rep == 0 {
                continue; // warmup child, discarded
            }
            if let Some(times) = parse_times(&String::from_utf8_lossy(&out.stdout)) {
                for (i, v) in times.iter().enumerate() {
                    phases[i].push(*v);
                }
            }
        }
        let fields = |pick: fn(Vec<f64>) -> f64| {
            PHASES.iter().enumerate().map(|(i, p)| format!("{p}={:.3}", pick(phases[i].clone()))).collect::<Vec<_>>().join(" ")
        };
        let sha_after = sha256_of(&fixture)?;
        println!("fixture rows={rows} sha256_after={sha_after}");
        if sha_after != sha_before {
            return Err(format!("fixture changed during the run: {sha_before} -> {sha_after}"));
        }
        println!("median rows={rows} {}", fields(median));
        println!("min rows={rows} {}", fields(|v| v.iter().copied().reduce(f64::min).unwrap_or(f64::NAN)));
    }
    Ok(())
}

fn run() -> Result<(), String> {
    match std::env::args().nth(1) {
        None => run_parent(),
        Some(a) => {
            let rows: usize = a.parse().map_err(|_| format!("bad argument `{a}`; run with no arguments, or one row count"))?;
            if !ROWS.contains(&rows) {
                return Err(format!("rows={rows} not in {ROWS:?}"));
            }
            run_one(rows)
        }
    }
}

fn main() -> ExitCode {
    if let Err(e) = run() {
        eprintln!("bench_e2e: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
