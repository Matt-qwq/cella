//! Product scope (docs/product-scope.md): eleven Excel features are hidden from every
//! user-facing UI surface but stay in the catalog; the three of them that have engine
//! commands keep working programmatically. Three features are removed outright: no
//! catalog entry, no registration. The add-in store does not exist as a surface;
//! `home.addIns` is local extension management and stays, with the `ext.*` commands.

use std::collections::HashSet;

use cella_engine::Session;
use serde_json::json;

/// Hidden from the UI, catalog retained. Only the three marked registered have an
/// engine command today; the other eight never had one.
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

/// Removed outright: catalog, registration and UI all gone.
const REMOVED: [&str; 3] = ["insert.screenshot", "insert.signatureLine", "draw.inkToShape"];

fn session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s
}

fn registered(s: &Session, id: &str) -> bool {
    s.commands().iter().any(|c| c.id == id)
}

#[test]
fn catalog_keeps_hidden_ids_and_drops_removed_ids() {
    let ids: HashSet<&str> = cella_engine::catalog::CATALOG.iter().map(|e| e.0).collect();
    for id in HIDDEN {
        assert!(ids.contains(id), "hidden id {id} stays in the catalog (the checklist measures the engine)");
    }
    for id in REMOVED {
        assert!(!ids.contains(id), "removed id {id} must leave the catalog");
    }
    assert!(ids.contains("home.addIns"), "local extension management stays in the catalog");
}

#[test]
fn hidden_registered_commands_still_execute_programmatically() {
    let mut s = session();
    // Thesaurus: registered, returns an array of related words.
    let r = s.execute("review.thesaurus", json!({"word": "happy"})).unwrap();
    assert!(r.is_array(), "thesaurus still answers: {r}");

    // Recommended charts: registered, inserts a chart for numeric data.
    s.execute("range.setValues", json!({"range": "D1", "values": [[1, 2], [2, 4.5], [3, 5.5], [4, 9]]})).unwrap();
    s.execute("insert.recommendedCharts", json!({"range": "D1:E4"})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().charts.len(), 1);

    // Recommended pivots: registered (covered by the pivot module tests end to end).
    assert!(registered(&s, "insert.recommendedPivotTables"), "recommended pivots stay registered");

    // The auxiliary recommendation query stays in the engine (programmatic callers only;
    // the UI hides it because it shares the Recommended Charts displayed name).
    let recs = s.execute("insert.chartRecommendations", json!({"range": "D1:E4"})).unwrap();
    let list = recs.as_array().expect("recommendations answer as a list");
    assert_eq!(list.first().and_then(|r| r["type"].as_str()), Some("scatter"));
}

#[test]
fn removed_commands_are_gone_and_local_extensions_stay() {
    let mut s = session();
    for id in REMOVED {
        assert!(!registered(&s, id), "removed id {id} must not be registered");
    }
    assert!(s.execute("draw.inkToShape", json!({})).is_err(), "ink-to-shape is unknown now");

    // Local extension management is not a store and stays: home.addIns lists what the
    // workbook carries, ext.list/add/run manage it.
    let managed = s.execute("home.addIns", json!({})).unwrap();
    assert!(managed.is_array(), "home.addIns still lists local extensions: {managed}");
    for id in ["ext.list", "ext.add", "ext.remove", "ext.run"] {
        assert!(registered(&s, id), "local extension command {id} stays");
    }
    let listed = s.execute("ext.list", json!({})).unwrap();
    assert!(listed.is_array(), "local extensions still list: {listed}");
}
