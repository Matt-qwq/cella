use super::Dialog;

/// Help ▸ About Cella: the app, its contributors and the AI models that helped. The credits
/// are compiled in (`crate::credits`, docs/contributors.md).
pub(super) fn about(ui: &mut egui::Ui, d: &mut Dialog) {
    {
        let entries = [
            ("About", crate::widgets::tr(ui, "About")),
            ("Contributors", crate::widgets::tr(ui, "Contributors")),
            ("Models", crate::widgets::tr(ui, "Models")),
        ];
        let entries: Vec<(&str, &str)> = entries.iter().map(|(k, l)| (*k, *l)).collect();
        super::show::tabs(ui, &mut d.tab, &entries);
    }
    ui.separator();
    match d.tab.as_str() {
        "Contributors" => crate::credits::contributors_ui(ui),
        "Models" => crate::credits::models_ui(ui),
        _ => {
            let t = crate::theme::Tokens::get(ui.ctx());
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Cella").font(crate::theme::ui_bold(17.0)).color(t.text));
            // The version is metadata: small and quiet above the two sentences that describe what
            // this is.
            ui.label(
                egui::RichText::new(crate::widgets::tr(ui, "Version {version}").replace("{version}", env!("CARGO_PKG_VERSION")))
                    .font(crate::theme::ui_font(12.0))
                    .color(t.text_dim),
            );
            ui.add_space(10.0);
            ui.label(egui::RichText::new(crate::widgets::tr(ui, "A clean-room, open-source, Rust-native spreadsheet.")).color(t.text));
            ui.label(egui::RichText::new(crate::widgets::tr(ui, "Based on GridCraft by the ArtCraft team.")).color(t.text_dim));
        }
    }
}
