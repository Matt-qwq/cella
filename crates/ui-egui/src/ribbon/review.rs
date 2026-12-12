//! The Review tab on the band: proofing, comments and protection.

use super::band::{Band, Cell};
use super::controls::{act, menu_items};

use egui::Ui;
use serde_json::json;

use crate::SheetApp;
use crate::icons::Icon;

pub(super) fn review(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    let prefix = app.keytips.prefix().unwrap_or_default().to_string();
    let mut band = Band::new(ui, &prefix);

    // Proofing: spelling, what the workbook holds, and the accessibility check.
    band.group(|g| {
        let spell = g.cell(Cell::new(Icon::Spell, "dialog:spelling").label(lang.tr("Spelling")).primary().tip("Spelling (F7)"));
        if spell.clicked() {
            app.open_dialog("spelling", json!({}));
        }
        let stats = g.cell(Cell::new(Icon::Calc, "statistics").row(1).label(lang.tr("Workbook Statistics")).tip("Workbook Statistics"));
        if stats.clicked() {
            app.open_dialog("statistics", json!({}));
        }
        let a11y =
            g.cell(Cell::new(Icon::Validation, "dialog:accessibility").row(1).label(lang.tr("Check Accessibility")).tip("Check Accessibility"));
        if a11y.clicked() {
            app.open_dialog("accessibility", json!({}));
        }
    });

    // Comments and the notes they grew out of.
    band.group(|g| {
        let comment = g.cell(Cell::new(Icon::Comment, "dialog:comment").label(lang.tr("New Comment")).tip("New Comment"));
        if comment.clicked() {
            app.open_dialog("comment", json!({"threaded": true}));
        }
        let delete = g.cell(Cell::new(Icon::Delete, "review.deleteComment").label(lang.tr("Delete Comment")).tip("Delete Comment"));
        if delete.clicked() {
            act(app, "review.deleteComment", json!({}));
        }
        let shown = app.session.comments_pane;
        let show = g.cell(Cell::new(Icon::Comment, "review.showComments").label(lang.tr("Show Comments")).on(shown).tip("Comments pane"));
        if show.clicked() {
            act(app, "review.showComments", json!({"on": !shown}));
            if app.session.comments_pane {
                app.grid.pane = None;
            }
        }
        for (icon, id, tip) in [(Icon::Left, "review.previousComment", "Previous Comment"), (Icon::Right, "review.nextComment", "Next Comment")] {
            let cell = g.cell(Cell::new(icon, id).row(1).label(lang.tr(tip)).tip(tip));
            if cell.clicked() {
                act(app, id, json!({}));
                app.grid.ensure_visible = true;
            }
        }
        let notes = g.cell(Cell::new(Icon::Note, "review.showNote").row(1).label(lang.tr("Notes")).caret().tip("Notes"));
        egui::Popup::menu(&notes).show(|ui| {
            menu_items(
                app,
                ui,
                &[
                    ("New Note", "dialog:comment", json!({"threaded": false})),
                    ("Show/Hide Note", "review.showNote", json!({})),
                    ("Show All Notes", "review.showAllNotes", json!({})),
                    ("-", "", json!({})),
                    ("Convert to Comments", "review.convertToComments", json!({})),
                ],
            );
        });
    });

    // Protection.
    band.group(|g| {
        let protected = app.session.active().and_then(|d| d.wb.active().map(|s| s.is_protected())).unwrap_or(false);
        let label = lang.tr(if protected { "Unprotect Sheet" } else { "Protect Sheet" });
        let sheet = g.cell(Cell::new(Icon::Lock, "dialog:protectSheet").label(label).tip("Protect Sheet"));
        if sheet.clicked() {
            app.open_dialog("protectSheet", json!({}));
        }
        let workbook = g.cell(Cell::new(Icon::Book, "review.protectWorkbook").label(lang.tr("Protect Workbook")).tip("Protect Workbook"));
        if workbook.clicked() {
            crate::backstage::protect_workbook(app);
        }
        let ranges =
            g.cell(Cell::new(Icon::Validation, "dialog:allowEditRanges").row(1).label(lang.tr("Allow Edit Ranges")).tip("Allow Edit Ranges"));
        if ranges.clicked() {
            app.open_dialog("allowEditRanges", json!({}));
        }
    });

    band.finish();
}
