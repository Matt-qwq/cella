//! The Automate tab on the band: macros, the command palette, and the windows about the app.

use super::band::{Band, Cell};
use super::controls::invoke;

use egui::Ui;
use serde_json::json;

use crate::SheetApp;
use crate::icons::Icon;

pub(super) fn automate(app: &mut SheetApp, ui: &mut Ui) {
    let lang = app.ui.language;
    let prefix = app.keytips.prefix().unwrap_or_default().to_string();
    let mut band = Band::new(ui, &prefix);

    band.group(|g| {
        let macros = g.cell(Cell::new(Icon::Script, "dialog:macros").label(lang.tr("Macros")).primary().tip("Macros (Alt+F8)"));
        if macros.clicked() {
            app.open_dialog("macros", json!({}));
        }
        let palette = g.cell(Cell::new(Icon::Search, "commandSearch").row(1).label(lang.tr("Command Palette")).tip("Search and run any command"));
        if invoke(app, "commandSearch") || palette.clicked() {
            app.open_dialog("commandSearch", json!({}));
        }
    });

    band.group(|g| {
        let agent = g.cell(Cell::new(Icon::Script, "agents").label(lang.tr("Agent Control")).tip("How agents drive Cella (MCP / control channel)"));
        if agent.clicked() {
            app.open_dialog("agents", json!({}));
        }
        let journal =
            g.cell(Cell::new(Icon::Script, "journal").row(1).label(lang.tr("Action Journal")).tip("Every command run in this session (replayable)"));
        if journal.clicked() {
            app.open_dialog("journal", json!({}));
        }
        let about =
            g.cell(Cell::new(Icon::Script, "about").row(1).label(lang.tr("About")).tip("Version, contributors and the AI models that helped"));
        if about.clicked() {
            app.open_dialog("about", json!({}));
        }
    });

    band.finish();
}
