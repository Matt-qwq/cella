//! Product scope at the UI surface (docs/product-scope.md): the eleven UI-hidden Excel
//! features and the four removed ones have no ribbon button, menu entry, dialog page or
//! keytip. The ordinary chart and pivot entries they lived beside stay.

use std::path::PathBuf;

const HIDDEN: [&str; 11] = [
    "review.translate",
    "review.smartLookup",
    "data.analyzeData",
    "review.thesaurus",
    "insert.smartArt",
    "insert.recommendedCharts",
    "insert.recommendedPivotTables",
    "data.stocks",
    "data.geography",
    "insert.map",
    "insert.object",
];

const REMOVED: [&str; 3] = ["insert.screenshot", "insert.signatureLine", "draw.inkToShape"];

/// Auxiliary recommendation query: not an Excel catalog feature, but its displayed name
/// is the hidden Recommended Charts name in both languages, so it stays out of the UI too.
const AUX_HIDDEN: [&str; 1] = ["insert.chartRecommendations"];

fn src(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn keytips_carry_no_hidden_or_removed_command() {
    let json = src("keytips/keytips.json");
    for id in HIDDEN.iter().chain(REMOVED.iter()).chain(AUX_HIDDEN.iter()) {
        assert!(!json.contains(id), "keytips.json still targets scoped-out {id}");
    }
    // The ordinary chart entry keeps its keytip.
    assert!(json.contains("\"insert.chart\""), "insert.chart keeps its keytip entry");
}

#[test]
fn ribbon_and_dialogs_carry_no_hidden_or_removed_command() {
    // command_search.rs is excluded on purpose: it owns the filter list that keeps the
    // hidden ids out of search results, and its own unit test pins that list.
    for rel in ["ribbon/insert.rs", "ribbon/draw.rs", "ribbon/home.rs", "lib.rs", "dialogs.rs", "dialogs/charts.rs", "dialogs/show.rs"] {
        let text = src(rel);
        for id in HIDDEN.iter().chain(REMOVED.iter()).chain(AUX_HIDDEN.iter()) {
            assert!(!text.contains(id), "{rel} still references scoped-out {id}");
        }
    }
}

#[test]
fn ordinary_chart_and_pivot_entries_remain() {
    let mut ribbon = String::new();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/ribbon");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "rs") {
            ribbon.push_str(&std::fs::read_to_string(&path).unwrap());
        }
    }
    assert!(ribbon.contains("insert.chart"), "ordinary chart insertion stays on the ribbon");
    assert!(ribbon.contains("insert.pivotTable"), "ordinary pivot insertion stays on the ribbon");
}
