//! Print exclusion for the focus crosshair (G): the same workbook must produce the same PDF
//! bytes with `focus_crosshair` off and on, and toggling the view command must not touch the
//! workbook, selection, undo history or journal.
//!
//! The document state is read directly from the live `Session` / `DocState` (never through
//! `unwrap_or_default`, which would turn a missing field into "unchanged") and is kept separate
//! from the sidebar-free PDF export: `file.print` is itself a journaled command, so every export
//! is checked to add exactly one journal entry named `file.print` and the view toggle is compared
//! on pure state alone. PDF evidence is compared byte-for-byte, never by looking at a screenshot.
//! When `CELLA_G_EVIDENCE_DIR` names a directory, the PDFs and a small comparison note are written
//! there; with the variable unset nothing is left behind.

use cella_engine::Session;
use cella_ui_egui::{Services, SheetApp};
use serde_json::json;

/// The document state that a view toggle must leave alone, read directly from the live session.
/// Pure: it never runs a command, so comparing two snapshots isolates the toggle's effect.
#[derive(Debug, PartialEq, Eq)]
struct DocSnapshot {
    selection: String,
    active: String,
    undo: usize,
    redo: usize,
    dirty: bool,
    journal: usize,
    journal_last: Option<String>,
}

fn pdf_bytes(app: &mut SheetApp) -> Vec<u8> {
    let out = app.run("file.print", json!({"sheets": "active"})).expect("file.print returns the PDF");
    let encoded = out.get("base64").and_then(serde_json::Value::as_str).unwrap_or_else(|| panic!("file.print returns a base64 PDF: {out}"));
    let bytes = cella_engine::io::base64_decode(encoded).unwrap_or_else(|| panic!("the PDF base64 decodes ({} chars)", encoded.len()));
    assert!(bytes.starts_with(b"%PDF-"), "file.print returns a real PDF header, got {:?}", &bytes[..bytes.len().min(8)]);
    assert!(bytes.len() > 1024, "the PDF has real content, got {} bytes", bytes.len());
    bytes
}

fn snapshot(app: &SheetApp) -> DocSnapshot {
    let doc = app.session.active().expect("a document is open");
    DocSnapshot {
        selection: doc.selection.a1(),
        active: doc.selection.active.a1(),
        undo: doc.undo.len(),
        redo: doc.redo.len(),
        dirty: doc.is_dirty(),
        journal: app.session.journal.len(),
        journal_last: app.session.journal.last().map(|(id, _)| id.clone()),
    }
}

/// One export with its side effect accounted for: `file.print` is a journaled command, so the
/// journal must grow by exactly one entry whose command name is `file.print`, and nothing else
/// in the pure document state may move. Returns the PDF bytes.
fn export_pdf(app: &mut SheetApp, label: &str, expected_on: bool) -> Vec<u8> {
    assert_eq!(app.focus_crosshair, expected_on, "{label}: the export runs with the focus crosshair expected state");
    let before = snapshot(app);
    let pdf = pdf_bytes(app);
    let after = snapshot(app);
    assert_eq!(after.journal, before.journal + 1, "{label}: `file.print` adds exactly one journal entry");
    assert_eq!(after.journal_last.as_deref(), Some("file.print"), "{label}: the added journal entry is `file.print`");
    assert_eq!(after.selection, before.selection, "{label}: exporting moved the selection");
    assert_eq!(after.active, before.active, "{label}: exporting moved the active cell");
    assert_eq!(after.undo, before.undo, "{label}: exporting added an undo step");
    assert_eq!(after.redo, before.redo, "{label}: exporting added a redo step");
    assert_eq!(after.dirty, before.dirty, "{label}: exporting changed the dirty flag");
    pdf
}

fn workbook() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    // The engine's edit commands are the same ones the UI sends; each is one undoable step and
    // is recorded in the journal, so the snapshot counts are non-zero before the view toggle.
    s.run("cell.set", json!({"cell": "A1", "input": "地区"})).expect("set A1");
    s.run("cell.set", json!({"cell": "B1", "input": "城市"})).expect("set B1");
    s.run("cell.set", json!({"cell": "B2", "input": 12800})).expect("set B2");
    s.run("selection.set", json!({"range": "A1", "active": "A1"})).expect("select A1");
    s
}

#[test]
fn focus_crosshair_does_not_change_printed_pdf_bytes() {
    let mut app = SheetApp::new(workbook(), Services::default());
    let initial = app.session.active_mut().expect("a document is open");
    assert_eq!((initial.selection.a1().as_str(), initial.selection.active.a1().as_str()), ("A1", "A1"), "the fixture selects A1");
    assert!(initial.is_dirty(), "the four fixture edits leave the workbook dirty after new_workbook");
    assert!(initial.undo.len() >= 3, "the fixture edits are real undo steps, got {}", initial.undo.len());
    assert!(app.session.journal.len() >= 3, "the fixture edits are in the journal, got {}", app.session.journal.len());

    assert!(!app.focus_crosshair, "the highlight starts off by default");
    assert!(!app.session.active().expect("doc").undo.is_empty(), "undo count is measured against a non-zero baseline");

    // Off first: export with the highlight off, with its single `file.print` journal entry
    // accounted for. The pure state read before the command is compared right after it, so the
    // toggle is checked without the export's own journal growth.
    assert!(!app.focus_crosshair, "before the first export the highlight is off");
    let off_pdf = export_pdf(&mut app, "off", false);

    // Off -> on: pure state unchanged by the toggle.
    let before_on = snapshot(&app);
    let on_result = app.run("view.focusCrosshair", json!({})).expect("view.focusCrosshair toggles the highlight");
    assert!(app.focus_crosshair, "view.focusCrosshair switches the highlight on: {on_result}");
    if let Some(on_field) = on_result.pointer("/on").and_then(serde_json::Value::as_bool) {
        assert!(on_field, "the command reports the highlight on: {on_result}");
    }
    let after_on = snapshot(&app);
    assert_eq!(before_on, after_on, "turning the highlight on leaves selection, active cell, undo, redo, dirty and journal unchanged");
    assert!(after_on.undo > 0, "undo is not 0-vs-0 vacuous");
    assert!(after_on.journal >= 3, "journal is not 0-vs-0 vacuous");
    let on_pdf = export_pdf(&mut app, "on", true);

    // On -> off: pure state unchanged by the toggle again, then the third export.
    let before_off_again = snapshot(&app);
    let off_again = app.run("view.focusCrosshair", json!({"on": false})).expect("view.focusCrosshair turns the highlight off");
    assert!(!app.focus_crosshair, "view.focusCrosshair switches the highlight off: {off_again}");
    let after_off_again = snapshot(&app);
    assert_eq!(before_off_again, after_off_again, "switching back off leaves selection, active cell, undo, redo, dirty and journal unchanged");
    let off_again_pdf = export_pdf(&mut app, "off-again", false);

    assert_eq!(off_pdf, on_pdf, "turning the focus highlight on must not change the printed PDF bytes");
    assert_eq!(off_pdf, off_again_pdf, "turning it back off keeps the same PDF bytes");
    assert_eq!(on_pdf, off_again_pdf, "all three exports are byte-identical");

    if let Some(dir) = std::env::var_os("CELLA_G_EVIDENCE_DIR") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("evidence directory is writable");
        std::fs::write(dir.join("focus-crosshair-off.pdf"), &off_pdf).expect("write off PDF");
        std::fs::write(dir.join("focus-crosshair-on.pdf"), &on_pdf).expect("write on PDF");
        std::fs::write(dir.join("focus-crosshair-off-again.pdf"), &off_again_pdf).expect("write off-again PDF");
        std::fs::write(
            dir.join("focus-crosshair-print.txt"),
            format!(
                "off_bytes={} on_bytes={} off_again_bytes={} all_identical={} selection={} active={} undo={} redo={} dirty={} journal_after_fixture={}\n",
                off_pdf.len(),
                on_pdf.len(),
                off_again_pdf.len(),
                off_pdf == on_pdf && off_pdf == off_again_pdf,
                before_on.selection,
                before_on.active,
                before_on.undo,
                before_on.redo,
                before_on.dirty,
                before_on.journal
            ),
        )
        .expect("write comparison note");
    }
}
