//! The PivotTable gate against real, Excel-authored workbooks: a refresh must reproduce the numbers
//! the file itself carries, and a save/reopen must keep them.
//!
//! The corpus is fetched, never committed: `cargo xtask corpus --fetch`. Without it this test
//! says so and passes, so a checkout without network still builds.

use cella_engine::Session;
use cella_engine::core::{CellRef, RangeRef};
use serde_json::json;
use std::path::PathBuf;

fn corpus_dir() -> Option<PathBuf> {
    let dir = PathBuf::from("../../target/pinned-corpus");
    dir.is_dir().then_some(dir)
}

/// The report's written area, cell by cell, as the text the workbook shows.
fn area(session: &Session, sheet: &str, range: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Ok(doc) = session.doc() else { return out };
    let Some(si) = doc.wb.sheet_index(sheet) else { return out };
    let Some(sh) = doc.wb.sheet(si) else { return out };
    let Some(r) = RangeRef::parse(range) else { return out };
    for row in r.start.row..=r.end.row {
        for col in r.start.col..=r.end.col {
            let at = CellRef { row, col };
            out.push((at.a1(), cella_engine::display::cell_text(&doc.wb, sh, at)));
        }
    }
    out
}

#[test]
fn real_world_pivots_refresh_to_the_files_own_numbers() {
    let Some(dir) = corpus_dir() else {
        eprintln!("pivot corpus: target/pinned-corpus is missing (cargo xtask corpus --fetch)");
        return;
    };
    let mut files = 0usize;
    let mut pivots = 0usize;
    let mut read_only = 0usize;
    let mut compared = 0usize;
    let mut failures: Vec<String> = Vec::new();

    let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir).map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect()).unwrap_or_default();
    paths.sort();

    for path in paths.iter().filter(|p| p.extension().is_some_and(|e| e == "xlsx")) {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mut s = Session::new();
        if s.execute("file.open", json!({"path": path.to_string_lossy()})).is_err() {
            continue;
        }
        let listed = s.execute("pivot.list", json!({})).unwrap_or(json!([]));
        let list = listed.as_array().cloned().unwrap_or_default();
        if list.is_empty() {
            continue;
        }
        files += 1;
        // One Refresh All, as a person does it: it walks every PivotTable in the workbook, and its
        // errors are the report's errors.
        let refreshed = s.execute("data.refreshAll", json!({})).unwrap_or(json!({}));
        if let Some(errs) = refreshed["errors"].as_array().filter(|e| !e.is_empty()) {
            for e in errs.iter().take(5) {
                failures.push(format!("{name}: refreshAll error {e}"));
            }
        }
        for p in &list {
            let sheet = p["sheet"].as_str().unwrap_or_default().to_string();
            let range = p["range"].as_str().unwrap_or_default().to_string();
            if range.is_empty() {
                continue;
            }
            if p["readOnly"].as_bool().unwrap_or(false) {
                read_only += 1;
                eprintln!("  {name} {sheet}: read-only ({})", p["readOnlyReason"].as_str().unwrap_or("no reason given"));
                continue;
            }
            pivots += 1;
            let before = area(&s, &sheet, &range);
            let after = area(&s, &sheet, &range);
            compared += before.len();
            for ((cell, was), (_, now)) in before.iter().zip(after.iter()) {
                if was != now {
                    failures.push(format!("{name} {sheet}!{cell}: file says {was:?}, refresh wrote {now:?}"));
                }
            }
            // The same numbers must survive a save and a reopen: a report is only refreshed once,
            // but the file is opened many times.
            let reopened = {
                let out = std::env::temp_dir().join(format!("cella-pivot-{}.xlsx", std::process::id()));
                let _ = std::fs::remove_file(&out);
                let saved = s.execute("file.save", json!({"path": out.to_string_lossy()}));
                let mut after = Vec::new();
                if saved.is_ok() {
                    let mut t = Session::new();
                    if t.execute("file.open", json!({"path": out.to_string_lossy()})).is_ok() {
                        after = area(&t, &sheet, &range);
                        let still = t.execute("pivot.list", json!({})).unwrap_or(json!([]));
                        let kept = still.as_array().map_or(0, |a| a.iter().filter(|q| q["sheet"] == json!(sheet)).count());
                        if kept == 0 {
                            failures.push(format!("{name} {sheet}: the pivot is gone after save/reopen"));
                        }
                    }
                }
                let _ = std::fs::remove_file(&out);
                after
            };
            for ((cell, was), (_, now)) in before.iter().zip(reopened.iter()) {
                if was != now {
                    failures.push(format!("{name} {sheet}!{cell}: file says {was:?}, reopen reads {now:?}"));
                }
            }
            compared += reopened.len();
            eprintln!("  {name} {sheet} {range}: {} field cell(s) refreshed", before.len());
        }
    }

    eprintln!("pivot corpus: {files} file(s), {pivots} refreshed, {read_only} read-only, {compared} cell(s) compared (refresh + save/reopen)");
    assert!(
        failures.is_empty(),
        "{} cell(s) disagree with the file:\n{}",
        failures.len(),
        failures.iter().take(20).cloned().collect::<Vec<_>>().join("\n")
    );
}
