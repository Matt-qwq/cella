use crate::SheetApp;

/// Automate ▸ Agent Control: how an agent drives this application.
///
/// Cella has no in-app assistant on purpose (decision 11-14): a model inside the window would
/// have to ship a network client, a key store and a second way to run a command, and it would be
/// absent from the web build — while an agent outside the window already reaches **every** command
/// through the same registry the menus use. This dialog is that story's front door: where to
/// connect, what to send, and what it can reach.
pub(super) fn agent_control(app: &mut SheetApp, ui: &mut egui::Ui) {
    let port = app.control_port.unwrap_or(7979);
    let listening = app.control_rx.is_some();
    let commands = cella_engine::command_specs().len();
    // The dialog frame is at most 520 points and clamps to a narrow window (show.rs); a
    // pasted command line is longer than the frame, so lines wrap inside it and stay fully
    // readable where they sit. Widening the dialog to fit the longest command would put it
    // over half the sheet.
    // Never wider than the frame the dialog actually got: `set_max_width` replaces the
    // constraint, so a bare 500 would *widen* a narrow-window dialog back past the edge.
    ui.set_max_width(500.0_f32.min(ui.available_width()));
    let t = crate::theme::Tokens::get(ui.ctx());
    let status = if listening {
        egui::RichText::new(crate::widgets::tr(ui, "Listening on 127.0.0.1:{port}.").replace("{port}", &port.to_string()))
            .strong()
            .color(status_color(true, &t))
    } else {
        egui::RichText::new(
            crate::widgets::tr(ui, "Not listening. Start Cella with --control {port} to let agents in.").replace("{port}", &port.to_string()),
        )
        .color(status_color(false, &t))
    };
    ui.add(egui::Label::new(status).wrap());
    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new(crate::widgets::tr(
                ui,
                "Every menu item, button and gesture is a command, so an agent drives the same engine this window does. Three ways in:",
            ))
            .color(t.text),
        )
        .wrap(),
    );
    for (what, line) in [
        ("MCP (this window)", format!("cella-cli mcp --connect {port}")),
        ("MCP (headless)", "cella-cli mcp".to_string()),
        ("CLI, one command", "cella-cli run --in book.xlsx --cmd 'home.bold={\"range\":\"A1:C1\"}' --out book.xlsx".to_string()),
        ("CLI, the catalogue", "cella-cli commands".to_string()),
    ] {
        ui.add_space(8.0);
        command_row(ui, what, &line);
    }
    ui.add_space(10.0);
    let request =
        "{\"id\":1,\"method\":\"engine.execute\",\"params\":{\"command\":\"cell.set\",\"params\":{\"cell\":\"B2\",\"input\":\"=SUM(A1:A9)\"}}}}"
            .to_string();
    command_row(ui, "A control-channel request and its answer:", &request);
    ui.add_space(2.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new("{\"id\":1,\"ok\":true,\"result\":{...}}").monospace().size(11.0).color(crate::theme::Tokens::get(ui.ctx()).text_dim),
        )
        .wrap(),
    );
    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new(
                crate::widgets::tr(ui, "{n} commands are reachable this way, with the same parameters the menus pass. A command with empty params uses its defaults; it never opens a dialog.")
                    .replace("{n}", &commands.to_string()),
            )
            .color(t.text),
        )
        .wrap(),
    );
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new(crate::widgets::tr(
                ui,
                "Methods: docs/control-protocol.md; tools: docs/mcp.md. To see what an agent did, the Action Journal lists every command; inspect.whatChanged answers cell by cell.",
            ))
            .size(11.0)
            .color(crate::theme::Tokens::get(ui.ctx()).text_dim),
        )
        .wrap(),
    );
}

/// The status line's ink on the dialog's own surface (`Tokens::menu_bg`). It used to be
/// `warning_ink`, which is the ink meant to sit *on* `warning_fill` (the yellow diamond's
/// "!"): black in every palette, so on the dark dialog fill the not-listening line was
/// black on near-black. `danger` is the palette's text ink for "needs action" and reads at
/// body-text contrast on the light, dark and high-contrast fills alike.
fn status_color(listening: bool, t: &crate::theme::Tokens) -> egui::Color32 {
    if listening { t.text } else { t.danger }
}

/// One connect method: its name at the left, the shared compact Copy button at the right,
/// and the whole command wrapped underneath, readable in place and copyable in full.
fn command_row(ui: &mut egui::Ui, title: &str, line: &str) {
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(crate::widgets::tr(ui, title)).size(12.0).strong().color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::widgets::text_button_compact(ui, "Copy", false, true).clicked() {
                ui.ctx().copy_text(line.to_string());
            }
        });
    });
    ui.add(egui::Label::new(egui::RichText::new(line).monospace().size(11.0).color(t.text)).wrap()).on_hover_text(line);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Tokens;

    fn luminance(c: egui::Color32) -> f64 {
        let lin = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast(a: egui::Color32, b: egui::Color32) -> f64 {
        let (hi, lo) = {
            let (x, y) = (luminance(a), luminance(b));
            if x >= y { (x, y) } else { (y, x) }
        };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn status_ink_reads_on_the_dialog_surface_in_every_palette_ribbon1226() {
        // The dialog fill is `menu_bg` (dialogs/show.rs), so the status ink must clear
        // body-text contrast against it in the light, dark and high-contrast palettes,
        // in both states. The old `warning_ink` (black) failed this on dark by a wide
        // margin: black on #2D333E is about 1.6:1.
        for t in [Tokens::light(), Tokens::dark(), Tokens::high_contrast()] {
            for listening in [true, false] {
                let ink = status_color(listening, &t);
                assert!(contrast(ink, t.menu_bg) >= 4.5, "listening={listening} on menu_bg {:?}: ink {ink:?} is under 4.5:1", t.menu_bg);
            }
        }
    }
}
