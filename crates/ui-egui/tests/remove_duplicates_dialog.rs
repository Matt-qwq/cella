//! The Remove Duplicates dialog: it lists the range's columns, compares only the ones still
//! ticked, and says what it removed.
//!
//! The dialog used to offer a text box ("Columns (blank = all, e.g. A,C)") and nothing after OK:
//! every user who left it blank compared whole rows, so a sheet with a unique column (an id, a
//! timestamp, a note) could never lose a duplicate, and a run that removed nothing looked exactly
//! like one that removed forty rows.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn sheet() -> Session {
    let mut session = Session::new();
    session.new_workbook();
    let rows = [
        ["Region", "City", "Sales"],
        ["North", "Harbin", "120"],
        ["South", "Guangzhou", "90"],
        ["North", "Harbin", "120"],
        ["East", "Shanghai", "150"],
        ["North", "Harbin", "120"],
        ["East", "Shanghai", "150"],
    ];
    session.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    session
}

fn harness(session: Session) -> Harness {
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h
}

fn open(h: &mut Harness, range: &str) {
    // The values are the dialog's own surface: the range is what a user types, so setting it here
    // is the same edit the form makes.
    h.state_mut().open_dialog("removeDuplicates", json!({}));
    if let Some(d) = h.state_mut().dialog.as_mut() {
        d.values.insert("range".into(), json!(range));
    }
    h.run_steps(4);
}

/// Every displayed value in A1:C7, row-major -- the whole fixture footprint.
fn snapshot_all(h: &Harness) -> Vec<String> {
    (0..7)
        .flat_map(|r| (0..3).map(move |c| (r, c)))
        .map(|(r, c)| h.state().session.active().unwrap().wb.active().unwrap().value(cella_engine::core::CellRef::new(r, c)).display())
        .collect()
}

/// The form carries one tick per column, named after the column's header cell.
#[test]
fn the_dialog_lists_the_columns_by_their_headers() {
    let mut h = harness(sheet());
    open(&mut h, "A1:C7");
    let d = h.state().dialog.as_ref().expect("the dialog is open");
    for (key, header) in [("col_A", "Region"), ("col_B", "City"), ("col_C", "Sales")] {
        assert_eq!(d.values.get(key).and_then(|v| v.as_bool()), Some(true), "{key} starts ticked");
        // The header text rides in the field's label, which is how the user tells columns apart.
        assert!(
            d.fields.iter().any(|f| matches!(f, cella_ui_egui::dialogs::Field::ColumnCheck { key: k, label } if k == key && label.contains(header))),
            "{key} is not labelled with its header"
        );
    }
}

/// Ticking one column compares only that column: three North rows become one.
#[test]
fn unticking_columns_compares_only_the_ticked_ones() {
    let mut h = harness(sheet());
    // Make the three North rows whole-row distinct first (one City changed, one
    // Sales changed): they can only merge if comparison really uses Region alone.
    h.state_mut().run("cell.set", json!({"cell": "B4", "input": "Dalian"})).unwrap();
    h.state_mut().run("cell.set", json!({"cell": "C6", "input": "999"})).unwrap();
    let region_before: Vec<String> =
        (0..7).map(|r| h.state().session.active().unwrap().wb.active().unwrap().value(cella_engine::core::CellRef::new(r, 0)).display()).collect();
    // The cursor inside the block: the dialog finds the current region by itself.
    h.state_mut().run("selection.set", json!({"cell": "B3"})).unwrap();
    h.state_mut().open_dialog("removeDuplicates", json!({}));
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().and_then(|d| d.values.get("range")).and_then(|v| v.as_str()), Some("A1:C7"));
    h.get_by_label("B   City").click();
    h.get_by_label("C   Sales").click();
    h.run_steps(2);
    h.get_by_label("Check duplicates").click();
    h.run_steps(4);
    h.get_by_label("Remove duplicates").click();
    h.run_steps(2);
    let region_armed: Vec<String> =
        (0..7).map(|r| h.state().session.active().unwrap().wb.active().unwrap().value(cella_engine::core::CellRef::new(r, 0)).display()).collect();
    assert_eq!(region_armed, region_before, "check and arm must not modify data before confirm");
    // Region-only duplicates in this fixture: North x3 -> 2 go, East x2 -> 1 goes.
    h.get_by_label("Confirm removal of 3").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "the dialog closes on confirm");
    let got: Vec<String> = (1..=6)
        .map(|r| h.state().session.active().unwrap().wb.active().unwrap().value(cella_engine::core::CellRef::new(r - 1, 0)).display())
        .collect();
    assert_eq!(&got[..4], ["Region", "North", "South", "East"], "rows compacted by Region only, got {got:?}");
    assert!(got[4..].iter().all(String::is_empty), "the rows below the kept ones are cleared, got {got:?}");
}

/// A run that removes something says so; a run that finds nothing says that instead.
#[test]
fn the_dialog_reports_what_it_removed() {
    let mut h = harness(sheet());
    let all_before = snapshot_all(&h);
    h.state_mut().run("selection.set", json!({"cell": "B3"})).unwrap();
    h.state_mut().open_dialog("removeDuplicates", json!({}));
    h.run_steps(4);
    h.get_by_label("Check duplicates").click();
    h.run_steps(4);
    h.get_by_label("Remove duplicates").click();
    h.run_steps(2);
    let all_armed = snapshot_all(&h);
    assert_eq!(all_armed, all_before, "check and arm must not modify data before confirm");
    // Whole-row duplicates in this fixture: North three identical rows (two go),
    // East twice (one goes), South once -- confirm count 3, kept 3 data rows.
    h.get_by_label("Confirm removal of 3").click();
    h.run_steps(4);
    let (text, _) = h.state().toast.clone().expect("a run that removed rows says how many");
    assert_eq!(text, "Removed 3 duplicate rows, kept 3");
    let all_after = snapshot_all(&h);

    // Nothing left to remove: checking reports it in the dialog and removal
    // stays unavailable -- pressing it changes nothing and submits nothing.
    h.state_mut().open_dialog("removeDuplicates", json!({}));
    h.run_steps(4);
    h.get_by_label("Check duplicates").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_some(), "a check that finds nothing keeps the dialog open");
    assert!(h.query_by_label_contains("No duplicate rows found in").is_some(), "the dialog itself reports that no duplicates were found");
    assert!(h.get_by_label("Remove duplicates").accesskit_node().is_disabled(), "removal is unavailable after a clean check");
    assert!(h.query_by_label("Confirm removal of 3").is_none(), "no armed confirm button appears after a clean check");
    h.get_by_label("Remove duplicates").click();
    h.run_steps(2);
    assert!(h.state().dialog.is_some(), "unavailable removal does not close or submit the dialog");
    let all_final = snapshot_all(&h);
    assert_eq!(all_final, all_after, "a no-duplicate check removes nothing");
}
