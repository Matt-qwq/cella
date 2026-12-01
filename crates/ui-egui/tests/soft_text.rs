//! Smooth text rendering (File ▸ Options ▸ Editing): the switch turns epaint's hinting off and
//! takes effect on the next pass, so a user can trade the crisper stems for the rounder outlines
//! macOS and Linux draw.
use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::vec2;
use serde_json::json;

fn harness() -> egui_kittest::Harness<'static, SheetApp> {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(3);
    h
}

fn hinting(h: &egui_kittest::Harness<'_, SheetApp>) -> bool {
    h.ctx.style_of(egui::Theme::Light).visuals.text_options.font_hinting
}

fn gamma(h: &egui_kittest::Harness<'_, SheetApp>) -> f32 {
    match h.ctx.style_of(egui::Theme::Light).visuals.text_options.color_transfer_function {
        egui::epaint::image::FontColorTransferFunction::Gamma(g) => g,
        other => panic!("the light theme uses a gamma curve, not {other:?}"),
    }
}

#[test]
fn the_switch_turns_hinting_off_and_back_on() {
    let mut h = harness();
    assert!(hinting(&h), "hinted by default: the crisper setting");
    assert_eq!(h.state_mut().run("options.softText", json!({})), Ok(json!({"on": true})), "no params: it toggles");
    h.step();
    assert!(!hinting(&h), "smooth text draws the outlines");
    assert!(h.state().ui.soft_text);
    assert_eq!(h.state_mut().run("options.softText", json!({"on": false})), Ok(json!({"on": false})));
    h.step();
    assert!(hinting(&h), "and back to hinted stems");
}

#[test]
fn the_heavier_text_switch_changes_the_curve() {
    let mut h = harness();
    let crisp = gamma(&h);
    assert_eq!(h.state_mut().run("options.boldText", json!({})), Ok(json!({"on": true})));
    h.step();
    let heavy = gamma(&h);
    assert!(heavy < crisp, "a heavier setting is a smaller exponent: {crisp} then {heavy}");
    assert!(h.state().ui.bold_text);
    assert_eq!(h.state_mut().run("options.boldText", json!({"on": false})), Ok(json!({"on": false})));
    h.step();
    assert_eq!(gamma(&h), crisp);
}

/// The two switches compose: smooth text with heavier strokes is an exponent below one, not the
/// sharp curve back again.
#[test]
fn the_two_switches_compose() {
    let mut h = harness();
    assert_eq!(h.state_mut().run("options.softText", json!({"on": true})), Ok(json!({"on": true})));
    assert_eq!(h.state_mut().run("options.boldText", json!({"on": true})), Ok(json!({"on": true})));
    h.step();
    assert!(!hinting(&h), "smooth: outlines");
    assert!(gamma(&h) < 1.0, "heavier on top of the outlines: {}", gamma(&h));
}

/// The preference is a preference: it survives the saved interface state, and a file written
/// before it existed reads as the default (crisp).
#[test]
fn the_preference_is_saved_and_read_back() {
    let mut ui = cella_ui_egui::UiState::default();
    assert!(!ui.soft_text);
    ui.soft_text = true;
    let text = serde_json::to_string(&ui).expect("serialize");
    let back: cella_ui_egui::UiState = serde_json::from_str(&text).expect("deserialize");
    assert!(back.soft_text);
    let old: cella_ui_egui::UiState = serde_json::from_str(r#"{"dark": true}"#).expect("old prefs");
    assert!(!old.soft_text, "a file written before the switch existed is crisp");
}

/// The Options page carries the switch, and clicking it runs the command.
#[test]
fn the_options_page_carries_the_switch() {
    let mut h = harness();
    h.state_mut().open_backstage(cella_ui_egui::backstage::Page::Options);
    h.run_steps(3);
    use egui_kittest::kittest::Queryable as _;
    let node = h.get_by_label("Smooth text rendering (no hinting)");
    node.click();
    h.run_steps(2);
    assert!(h.state().ui.soft_text, "the checkbox runs options.softText");
    assert!(!hinting(&h));
}
