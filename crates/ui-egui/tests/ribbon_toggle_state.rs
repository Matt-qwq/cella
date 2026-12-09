//! The formatting toggles' state: what Bold/Italic/Underline/Strikethrough show, and that a click
//! repaints the grid in the same frame it lands in.

use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_engine::model::Style;
use cella_ui_egui::SheetApp;
use egui::{
    Event, Key, Modifiers, Shape,
    accesskit::{Role, Toggled},
};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use serde_json::json;

/// Ctrl on Windows and Linux sets both ctrl and command.
const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };
const SHIFT: Modifiers = Modifiers { alt: false, ctrl: false, shift: true, mac_cmd: false, command: false };

type Harness = egui_kittest::Harness<'static, SheetApp>;

fn harness(build: impl FnOnce(&mut Session)) -> Harness {
    let mut s = Session::new();
    s.new_workbook();
    s.execute("cell.set", json!({"cell": "A1", "input": "left"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "right"})).unwrap();
    build(&mut s);
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        {
            // This test reads what the grid painted from its text shape; the subpixel path paints
            // quads into its own atlas instead (see `cella_ui_egui::lcd`).
            let mut app = SheetApp::new(s, Default::default());
            app.ui.subpixel_text = false;
            app
        },
    );
    h.run_steps(4);
    h
}

fn style(h: &Harness, a1: &str) -> Style {
    let d = h.state().session.active().unwrap();
    let sh = d.wb.active().unwrap();
    d.wb.styles.get(sh.style_id(CellRef::parse(a1).unwrap())).clone()
}

/// Whether a toggle button reports itself pressed (accesskit calls it toggled).
fn pressed(h: &Harness, label: &str) -> Option<bool> {
    let node = h.get_by_role_and_label(Role::Button, label);
    match node.accesskit_node().toggled() {
        Some(Toggled::True) => Some(true),
        Some(Toggled::False) => Some(false),
        _ => None,
    }
}

/// Asserts the grid paints `text` in `expected` (a family name such as `cell-bold`), or draws it
/// as a synthesised mesh where the machine has no *real* face for that weight: the painter builds
/// one when the family's face has no bold or italic variant, and a mesh carries no galley to read.
/// A Linux image whose fallback family has no bold file takes that path, and the cell still renders
/// bold — as a stroke, not a face. Text with no such variant (the plain family) must always be a
/// galley, so that case stays strict.
fn assert_painted_family(h: &Harness, text: &str, expected: &str) {
    match painted_family(h, text) {
        Some(family) => assert_eq!(family, format!("Name(\"{expected}\")"), "{text} is painted with {family}"),
        None if expected != "cell" => {}
        None => panic!("{text} is not painted in the {expected} family at all"),
    }
}

/// The font family the grid paints a cell's text in.
fn painted_family(h: &Harness, text: &str) -> Option<String> {
    let grid = h.state().grid.rect?;
    h.output().shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.job.text == text && t.pos.y >= grid.top() => {
            t.galley.job.sections.first().map(|section| format!("{:?}", section.format.font_id.family))
        }
        _ => None,
    })
}

fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(2);
}

#[test]
fn bold_applied_by_a_command_renders_the_button_pressed() {
    let h = harness(|s| {
        s.execute("home.bold", json!({"range": "A1", "on": true})).unwrap();
        s.execute("selection.set", json!({"range": "A1"})).unwrap();
    });
    assert!(style(&h, "A1").font.bold, "the command set bold on A1");
    assert_eq!(pressed(&h, "Bold"), Some(true), "the Bold button shows the cell's bold as pressed");
    assert_eq!(pressed(&h, "Italic"), Some(false));
    assert_eq!(pressed(&h, "Strikethrough"), Some(false));
    assert_painted_family(&h, "left", "cell-bold");
}

#[test]
fn clicking_bold_sets_the_style_and_repaints_before_the_next_frame() {
    let mut h = harness(|s| {
        s.execute("selection.set", json!({"range": "A1"})).unwrap();
    });
    assert_painted_family(&h, "left", "cell");

    // A step runs one frame per queued pointer event: the release frame is the one the click lands
    // in. The grid is drawn after the ribbon, so it already paints the new style in that frame —
    // the button's own face is read at the top of the frame, before its click is handled, and
    // catches up on the next one (a single frame; egui requests the repaint).
    h.get_by_role_and_label(Role::Button, "Bold").click();
    h.step();
    assert!(style(&h, "A1").font.bold, "the click reached the engine");
    assert_painted_family(&h, "left", "cell-bold");
    h.step();
    assert_eq!(pressed(&h, "Bold"), Some(true), "and the button shows pressed on the next frame");

    // And off again.
    h.get_by_role_and_label(Role::Button, "Bold").click();
    h.step();
    assert!(!style(&h, "A1").font.bold, "a second click turns it off");
    assert_painted_family(&h, "left", "cell");
    h.step();
    assert_eq!(pressed(&h, "Bold"), Some(false));
}

#[test]
fn italic_underline_and_strikethrough_click_through_to_their_styles() {
    let mut h = harness(|s| {
        s.execute("selection.set", json!({"range": "A1"})).unwrap();
    });

    h.get_by_role_and_label(Role::Button, "Italic").click();
    h.run_steps(3);
    assert!(style(&h, "A1").font.italic, "Italic reaches the engine");
    assert_eq!(pressed(&h, "Italic"), Some(true), "Italic shows pressed");
    assert_painted_family(&h, "left", "cell-italic");

    // Underline is a split button: its main half toggles, its arrow lists the styles.
    let main = h.get_all_by_role_and_label(Role::Button, "Underline").min_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x));
    main.expect("Underline has a main half").click();
    h.run_steps(3);
    assert_eq!(style(&h, "A1").font.underline, cella_engine::model::Underline::Single, "Underline reaches the engine");

    let arrow = h.get_all_by_role_and_label(Role::Button, "Underline").max_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x));
    arrow.expect("Underline has an arrow").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Double Underline").click();
    h.run_steps(3);
    assert_eq!(style(&h, "A1").font.underline, cella_engine::model::Underline::Double, "Double Underline reaches the engine");

    h.get_by_role_and_label(Role::Button, "Strikethrough").click();
    h.run_steps(3);
    assert!(style(&h, "A1").font.strike, "Strikethrough reaches the engine");
    assert_eq!(pressed(&h, "Strikethrough"), Some(true), "Strikethrough shows pressed");
}

#[test]
fn the_toggles_follow_the_active_cell_there_is_no_mixed_state() {
    // The ribbon reads one style: the active (anchor) cell's. Excel shows the same, so a selection
    // of a bold cell and a plain one shows whatever the anchor is, never a third "mixed" look.
    let mut h = harness(|s| {
        s.execute("home.bold", json!({"range": "A1", "on": true})).unwrap();
        s.execute("selection.set", json!({"range": "B1"})).unwrap();
    });
    assert!(!style(&h, "B1").font.bold, "B1 is the plain one");
    assert_eq!(pressed(&h, "Bold"), Some(false), "the anchor B1 is plain, so Bold is not pressed");

    // Shift+Left extends the selection to A1:B1 with B1 still the anchor.
    key(&mut h, Key::ArrowLeft, SHIFT);
    assert_eq!(h.state().session.active().unwrap().selection.current().a1(), "A1:B1");
    assert_eq!(pressed(&h, "Bold"), Some(false), "still the anchor's (B1, plain) bold state");

    // The same two cells with A1 as the anchor: pressed.
    let mut h = harness(|s| {
        s.execute("home.bold", json!({"range": "A1", "on": true})).unwrap();
        s.execute("selection.set", json!({"range": "A1"})).unwrap();
    });
    key(&mut h, Key::ArrowRight, SHIFT);
    assert_eq!(h.state().session.active().unwrap().selection.current().a1(), "A1:B1");
    assert_eq!(pressed(&h, "Bold"), Some(true), "the anchor A1 is bold, so Bold is pressed");

    // Clicking Bold toggles the anchor's state and applies the result to every cell: the anchor is
    // bold, so the click turns bold off for the whole selection (Excel does the same).
    h.get_by_role_and_label(Role::Button, "Bold").click();
    h.run_steps(3);
    assert!(!style(&h, "A1").font.bold && !style(&h, "B1").font.bold, "the click applies the toggled anchor state to the whole selection");
    assert_eq!(pressed(&h, "Bold"), Some(false));
}

#[test]
fn ctrl_b_ctrl_i_and_ctrl_u_reach_the_same_styles() {
    let mut h = harness(|s| {
        s.execute("selection.set", json!({"range": "A1:B1"})).unwrap();
    });

    key(&mut h, Key::B, CTRL);
    assert!(style(&h, "A1").font.bold && style(&h, "B1").font.bold, "Ctrl+B bolds the selection");
    assert_eq!(pressed(&h, "Bold"), Some(true), "and the button shows it");

    key(&mut h, Key::I, CTRL);
    assert!(style(&h, "A1").font.italic && style(&h, "B1").font.italic, "Ctrl+I italicises the selection");
    assert_eq!(pressed(&h, "Italic"), Some(true));

    key(&mut h, Key::U, CTRL);
    assert_eq!(style(&h, "A1").font.underline, cella_engine::model::Underline::Single, "Ctrl+U underlines");

    // Ctrl+B again turns it off, as the button would.
    key(&mut h, Key::B, CTRL);
    assert!(!style(&h, "A1").font.bold, "Ctrl+B toggles back off");
    assert_eq!(pressed(&h, "Bold"), Some(false));
}

#[test]
fn the_number_format_combo_follows_the_cells_format() {
    // The state half of the Number group: the combo's face names the active cell's format kind.
    let h = harness(|s| {
        s.execute("home.percent", json!({"range": "A1"})).unwrap();
        s.execute("selection.set", json!({"range": "A1"})).unwrap();
    });
    assert!(h.query_by_role_and_label(Role::ComboBox, "Percentage").is_some(), "the combo shows Percentage for a percent cell");
    assert!(h.query_by_role_and_label(Role::ComboBox, "General").is_none(), "and no longer shows General");
}
