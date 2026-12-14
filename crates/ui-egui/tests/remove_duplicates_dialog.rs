//! The Remove Duplicates dialog: it lists the range's columns, compares only the ones still
//! ticked, and says what it removed.
//!
//! The dialog used to offer a text box ("Columns (blank = all, e.g. A,C)") and nothing after OK:
//! every user who left it blank compared whole rows, so a sheet with a unique column (an id, a
//! timestamp, a note) could never lose a duplicate, and a run that removed nothing looked exactly
//! like one that removed forty rows.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui_kittest::kittest::Queryable as _;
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
    // The cursor inside the block: the dialog finds the current region by itself.
    h.state_mut().run("selection.set", json!({"cell": "B3"})).unwrap();
    h.state_mut().open_dialog("removeDuplicates", json!({}));
    h.run_steps(4);
    assert_eq!(h.state().dialog.as_ref().and_then(|d| d.values.get("range")).and_then(|v| v.as_str()), Some("A1:C7"));
    h.get_by_label("B   City").click();
    h.get_by_label("C   Sales").click();
    h.run_steps(2);
    h.get_by_label("OK").click();
    h.run_steps(4);
    assert!(h.state().dialog.is_none(), "the dialog closes on OK");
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
    h.state_mut().run("selection.set", json!({"cell": "B3"})).unwrap();
    h.state_mut().open_dialog("removeDuplicates", json!({}));
    h.run_steps(4);
    h.get_by_label("OK").click();
    h.run_steps(4);
    let (text, _) = h.state().toast.clone().expect("a run that removed rows says how many");
    // Whole rows: North three times (two go), East twice (one goes), South once.
    assert_eq!(text, "Removed 3 duplicate rows, kept 3");

    // Nothing left to remove: the same dialog, the other sentence.
    h.state_mut().open_dialog("removeDuplicates", json!({}));
    h.run_steps(4);
    h.get_by_label("OK").click();
    h.run_steps(4);
    let (text, _) = h.state().toast.clone().expect("a run that found nothing says so");
    assert_eq!(text, "No duplicate rows found");
}
