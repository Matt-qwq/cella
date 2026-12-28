//! P1 feel probes (edit-safety-feel stage, `docs/feel.md` F1/F2/F4): behaviours the landed
//! slices assert only partly — Enter/Tab while a composition is up, Esc cancelling the
//! composition text (not just the key), commit-at-caret inside existing text, mixed
//! CJK+Latin commits and caret motion inside the editor, consecutive-cell compositions,
//! and an IME commit that carries a formula. All events are simulated `egui::Event`s
//! injected into `SheetApp` frames (the same pattern as `ime_composition.rs`); no real
//! IME service is involved.
use cella_engine::Session;
use cella_engine::core::CellRef;
use cella_engine::core::Value;
use cella_ui_egui::SheetApp;
use cella_ui_egui::grid::Geo;
use egui::{Context, Event, ImeEvent, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use serde_json::json;

fn frame(ctx: &Context, app: &mut SheetApp, time: f64, events: Vec<Event>) {
    let mut output = ctx.run_ui(
        RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0))), time: Some(time), events, ..Default::default() },
        |ui| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
    );
    output.textures_delta.clear();
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

fn preedit(text: &str) -> Event {
    Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None })
}

fn commit(text: &str) -> Event {
    Event::Ime(ImeEvent::Commit(text.into()))
}

fn typed(app: &SheetApp) -> &str {
    app.editor.as_ref().map(|e| e.text.as_str()).unwrap_or("<no editor>")
}

fn caret(app: &SheetApp) -> usize {
    app.editor.as_ref().expect("editor open").caret
}

fn cell_val(app: &SheetApp, a1: &str) -> Value {
    app.session.active().expect("document").wb.active().expect("sheet").value(cella_engine::core::CellRef::parse(a1).expect("cell"))
}

fn app() -> (Context, SheetApp) {
    let ctx = Context::default();
    let mut session = Session::new();
    session.new_workbook();
    let mut app = SheetApp::new(session, Default::default());
    for t in 0..4 {
        frame(&ctx, &mut app, f64::from(t) * 0.01, vec![]);
    }
    (ctx, app)
}

/// An editor opened on A1's existing text ("ab"), F2-style (arrows move the caret).
fn app_with_ab() -> (Context, SheetApp) {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "A1", "input": "ab"})).unwrap();
    app.begin_edit(None, false);
    frame(&ctx, &mut app, 0.05, vec![]);
    frame(&ctx, &mut app, 0.06, vec![]);
    assert_eq!(typed(&app), "ab", "the edit opened on the cell text");
    (ctx, app)
}

/// F2 acceptance: while a composition is up, Enter belongs to the candidate window — it
/// must not commit the cell. After the commit lands, the next Enter commits normally.
/// (The first preedit only opens the empty edit; the composing text arrives with the
/// IME's next cumulative update, as on a real platform.)
#[test]
fn enter_while_composing_does_not_commit_the_cell() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    assert!(app.editor.is_some(), "the composition opened the edit");
    frame(&ctx, &mut app, 0.06, vec![preedit("ni")]);
    assert_eq!(typed(&app), "ni", "the composing text is in the edit");
    frame(&ctx, &mut app, 0.07, vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(app.editor.is_some(), "Enter during composition kept the edit open");
    assert_eq!(typed(&app), "ni", "the preedit is untouched by Enter");
    assert_eq!(cell_val(&app, "A1"), Value::Empty, "nothing reached the cell");
    frame(&ctx, &mut app, 0.08, vec![commit("你好")]);
    assert_eq!(typed(&app), "你好");
    frame(&ctx, &mut app, 0.09, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Text("你好".into()), "the next Enter commits the cell");
}

/// The Enter that confirms a candidate arrives batched with its Commit (key first):
/// that press belongs to the IME — the edit stays open with the committed text, and
/// only the next Enter commits the cell.
#[test]
fn enter_and_commit_in_one_frame_confirm_the_candidate() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    frame(&ctx, &mut app, 0.06, vec![preedit("ni")]);
    frame(&ctx, &mut app, 0.07, vec![key(Key::Enter, Modifiers::NONE), commit("你好")]);
    assert!(app.editor.is_some(), "the confirming Enter kept the edit open");
    assert_eq!(typed(&app), "你好");
    assert_eq!(cell_val(&app, "A1"), Value::Empty, "nothing reached the cell yet");
    frame(&ctx, &mut app, 0.08, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Text("你好".into()));
}

/// Commit first, Enter second in one batch: the Enter lands after the composition
/// ended, so it commits the cell in that same pass (the landed F2 rule).
#[test]
fn commit_and_enter_in_one_frame_commit_the_cell() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    frame(&ctx, &mut app, 0.06, vec![preedit("ni")]);
    frame(&ctx, &mut app, 0.07, vec![commit("你好"), key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Text("你好".into()), "the post-commit Enter commits");
    assert!(app.editor.is_none(), "the edit closed after committing");
}

/// F2 acceptance, Tab twin: Tab during composition neither commits nor moves the cell.
#[test]
fn tab_while_composing_does_not_commit_or_move() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    frame(&ctx, &mut app, 0.06, vec![preedit("ni")]);
    assert_eq!(typed(&app), "ni");
    frame(&ctx, &mut app, 0.07, vec![key(Key::Tab, Modifiers::NONE)]);
    assert!(app.editor.is_some(), "Tab during composition kept the edit open");
    assert_eq!(typed(&app), "ni");
    assert_eq!(cell_val(&app, "A1"), Value::Empty);
    frame(&ctx, &mut app, 0.08, vec![commit("你好")]);
    frame(&ctx, &mut app, 0.09, vec![key(Key::Tab, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Text("你好".into()), "Tab after the commit commits and moves");
}

/// Esc while composing, in the order a platform delivers it: the Esc keypress (which the
/// editor must ignore while composing), then the IME's empty-preedit cancellation. The
/// preedit characters leave the buffer, the prior text stays, typing continues there.
#[test]
fn esc_then_empty_preedit_withdraws_the_preedit() {
    let (ctx, mut app) = app_with_ab();
    frame(&ctx, &mut app, 0.07, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    assert_eq!(caret(&app), 1, "caret sits after 'a'");
    frame(&ctx, &mut app, 0.08, vec![preedit("ni")]);
    assert_eq!(typed(&app), "anib", "the preedit composes at the caret");
    frame(&ctx, &mut app, 0.09, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.editor.is_some(), "Esc cancelled the composition, not the edit");
    frame(&ctx, &mut app, 0.10, vec![preedit("")]);
    assert_eq!(typed(&app), "ab", "the cancelled preedit leaves the buffer");
    frame(&ctx, &mut app, 0.11, vec![Event::Text("X".into())]);
    assert_eq!(typed(&app), "aXb", "typing continues where the caret was");
    frame(&ctx, &mut app, 0.12, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Text("aXb".into()));
}

/// The same Esc press with its cancellation batched into the same frame, in causal order
/// (the press first, the IME's empty-preedit right behind it): one press cancels the
/// composition only — the edit and its prior text survive. (An Esc delivered after the
/// empty preedit in a batch is a fresh press on a finished composition and cancels the
/// edit as usual; that ordering is not pinned here.)
#[test]
fn esc_and_empty_preedit_in_one_frame_keeps_the_edit() {
    let (ctx, mut app) = app_with_ab();
    frame(&ctx, &mut app, 0.07, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.08, vec![preedit("ni")]);
    assert_eq!(typed(&app), "anib");
    frame(&ctx, &mut app, 0.09, vec![key(Key::Escape, Modifiers::NONE), preedit("")]);
    assert!(app.editor.is_some(), "the cancel press must not cancel the edit");
    assert_eq!(typed(&app), "ab", "only the preedit leaves");
}

/// A commit inside existing text replaces only the composing segment; the caret lands
/// right after the committed characters.
#[test]
fn commit_replaces_only_the_preedit_at_the_caret() {
    let (ctx, mut app) = app_with_ab();
    frame(&ctx, &mut app, 0.07, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.08, vec![preedit("ni")]);
    frame(&ctx, &mut app, 0.09, vec![preedit("nih")]);
    assert_eq!(typed(&app), "anihb", "preedit updates replace the composing segment only");
    frame(&ctx, &mut app, 0.10, vec![commit("你")]);
    assert_eq!(typed(&app), "a你b", "the commit replaces the preedit at the caret");
    assert_eq!(caret(&app), 2, "caret after the committed character");
    frame(&ctx, &mut app, 0.11, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Text("a你b".into()));
}

/// Mixed CJK+Latin in one commit lands intact with a character-counted caret. (Arrows
/// commit a typing-started edit by design, so caret motion is probed after an F2 reopen,
/// where arrows move the caret.)
#[test]
fn mixed_cjk_latin_commit_then_typing_and_caret() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![commit("a中b文1")]);
    assert_eq!(typed(&app), "a中b文1");
    assert_eq!(caret(&app), 5, "caret counts characters");
    frame(&ctx, &mut app, 0.06, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Text("a中b文1".into()));
    // Enter moved the selection to A2; put it back on A1 before the F2-style reopen.
    app.run("selection.set", json!({"cell": "A1"})).unwrap();
    app.begin_edit(None, false);
    frame(&ctx, &mut app, 0.07, vec![]);
    frame(&ctx, &mut app, 0.08, vec![Event::Text("x".into())]);
    assert_eq!(typed(&app), "a中b文1x");
    frame(&ctx, &mut app, 0.09, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.10, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    assert_eq!(caret(&app), 4, "two lefts from the end");
    frame(&ctx, &mut app, 0.11, vec![Event::Text("Y".into())]);
    assert_eq!(typed(&app), "a中b文Y1x");
    frame(&ctx, &mut app, 0.12, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Text("a中b文Y1x".into()));
}

/// Two compositions in consecutive cells: Enter commits and moves down, the next
/// composition starts fresh there, and each cell is its own undo step.
#[test]
fn consecutive_cell_compositions_commit_separately() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![commit("你好")]);
    frame(&ctx, &mut app, 0.06, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Text("你好".into()));
    assert!(app.editor.is_none(), "Enter closed the first edit");
    frame(&ctx, &mut app, 0.07, vec![preedit("sh")]);
    assert!(app.editor.is_some(), "the second composition opened the next cell's edit");
    frame(&ctx, &mut app, 0.08, vec![commit("世界")]);
    assert_eq!(typed(&app), "世界", "the second composition starts from empty, not from the first cell's text");
    frame(&ctx, &mut app, 0.09, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A2"), Value::Text("世界".into()));
    app.run("edit.undo", json!({})).unwrap();
    assert_eq!(cell_val(&app, "A2"), Value::Empty, "first undo only takes the second cell");
    assert_eq!(cell_val(&app, "A1"), Value::Text("你好".into()));
    app.run("edit.undo", json!({})).unwrap();
    assert_eq!(cell_val(&app, "A1"), Value::Empty);
}

/// An IME commit carrying a formula opens the edit with it and Enter evaluates it like
/// typed input (the commit path must not flatten `=` into literal text).
#[test]
fn ime_commit_carrying_a_formula_evaluates_on_enter() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![commit("=1+2")]);
    assert_eq!(typed(&app), "=1+2");
    frame(&ctx, &mut app, 0.06, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Number(3.0));
}

/// In-editor caret and selection (F4): Home/End go to the text ends (not to column A /
/// the sheet edge), Shift+Left extends the editor selection, and typing replaces it.
/// Ctrl+A selects the editor text, and typing over that replaces everything.
#[test]
fn editor_home_end_and_selection_replace() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "A1", "input": "abcd"})).unwrap();
    app.begin_edit(None, false);
    frame(&ctx, &mut app, 0.05, vec![]);
    frame(&ctx, &mut app, 0.06, vec![key(Key::Home, Modifiers::NONE)]);
    assert_eq!(caret(&app), 0, "Home goes to the start of the text");
    frame(&ctx, &mut app, 0.07, vec![Event::Text("X".into())]);
    assert_eq!(typed(&app), "Xabcd");
    frame(&ctx, &mut app, 0.08, vec![key(Key::End, Modifiers::NONE)]);
    assert_eq!(caret(&app), 5, "End goes to the end of the text");
    frame(&ctx, &mut app, 0.09, vec![key(Key::ArrowLeft, Modifiers::SHIFT)]);
    frame(&ctx, &mut app, 0.10, vec![key(Key::ArrowLeft, Modifiers::SHIFT)]);
    frame(&ctx, &mut app, 0.11, vec![Event::Text("Y".into())]);
    assert_eq!(typed(&app), "XabY", "typing replaces the extended selection");
    frame(&ctx, &mut app, 0.12, vec![key(Key::A, Modifiers::COMMAND)]);
    frame(&ctx, &mut app, 0.13, vec![Event::Text("z".into())]);
    assert_eq!(typed(&app), "z", "select-all then typing replaces the whole edit");
    frame(&ctx, &mut app, 0.14, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Text("z".into()));
}

/// Same-frame precision: in [Enter, Commit, Tab] the Enter confirms the candidate and
/// the Commit lands it, but the Tab after the Commit is a real navigation press — it
/// commits the cell and moves right in the same pass.
#[test]
fn enter_commit_tab_one_frame_tab_still_moves() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    frame(&ctx, &mut app, 0.06, vec![preedit("ni")]);
    assert_eq!(typed(&app), "ni");
    frame(&ctx, &mut app, 0.07, vec![key(Key::Enter, Modifiers::NONE), commit("你好"), key(Key::Tab, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Text("你好".into()), "the post-commit Tab commits the cell");
    assert!(app.editor.is_none(), "the edit closed");
    assert_eq!(app.session.active().unwrap().selection.active.a1(), "B1", "and the selection moved right");
}

/// Some platforms clear the preedit before confirming: [empty Preedit, Enter, Commit]
/// in one batch must neither lose the candidate nor let that Enter commit the cell —
/// the edit stays open with the committed text.
#[test]
fn empty_preedit_then_enter_then_commit_keeps_the_candidate() {
    let (ctx, mut app) = app();
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    frame(&ctx, &mut app, 0.06, vec![preedit("ni")]);
    assert_eq!(typed(&app), "ni");
    frame(&ctx, &mut app, 0.07, vec![preedit(""), key(Key::Enter, Modifiers::NONE), commit("你好")]);
    assert!(app.editor.is_some(), "the confirming Enter kept the edit open");
    assert_eq!(typed(&app), "你好", "the candidate landed in the edit");
    assert_eq!(cell_val(&app, "A1"), Value::Empty, "nothing reached the cell yet");
}

/// A message box over the editor owns Enter/Esc: while it is up, the editor's IME
/// shielding must not take the Enter the box dismisses itself with, and the editor
/// must not commit the cell either. The modal owning the IME abandons the opening
/// composition back to the original cell text (only the uncommitted segment is
/// dropped), so the edit that stays open holds the original value, never the
/// preedit and never an empty submittable shell.
#[test]
fn message_box_keeps_its_enter_while_composing() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "A1", "input": "orig"})).expect("cell.set");
    frame(&ctx, &mut app, 0.05, vec![preedit("n")]);
    frame(&ctx, &mut app, 0.06, vec![preedit("ni")]);
    app.message = Some(("Cella".into(), "heads up".into()));
    // The box's first drawn frame is this one: an Enter arriving with it must
    // not dismiss it unseen (the born-box guard in widgets::message_box keeps
    // a dialog's own refusing Enter from closing the alert it just raised).
    // The editor still must not commit on that Enter.
    frame(&ctx, &mut app, 0.07, vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(app.message.is_some(), "the birth-frame Enter does not dismiss the message box");
    frame(&ctx, &mut app, 0.08, vec![Event::Key { key: Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE }]);
    frame(&ctx, &mut app, 0.09, vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(app.message.is_none(), "the message box got its Enter and dismissed");
    assert!(app.editor.is_some(), "the edit itself stayed open");
    assert_eq!(typed(&app), "orig", "the Enter did not commit the cell, and the abandoned composition restored the original text");
    assert_eq!(cell_val(&app, "A1"), Value::Text("orig".into()));
}

/// Consecutive rightward compositions (commit + Tab per cell): three cells in a row,
/// each its own undo step.
#[test]
fn consecutive_tab_compositions_commit_each_cell() {
    let (ctx, mut app) = app();
    for (t, word) in [(0.05_f64, "你好"), (0.09, "世界"), (0.13, "中文")] {
        frame(&ctx, &mut app, t, vec![commit(word)]);
        assert_eq!(typed(&app), word);
        frame(&ctx, &mut app, t + 0.01, vec![key(Key::Tab, Modifiers::NONE)]);
        assert!(app.editor.is_none(), "Tab committed and closed the edit");
    }
    assert_eq!(cell_val(&app, "A1"), Value::Text("你好".into()));
    assert_eq!(cell_val(&app, "B1"), Value::Text("世界".into()));
    assert_eq!(cell_val(&app, "C1"), Value::Text("中文".into()));
    app.run("edit.undo", json!({})).unwrap();
    assert_eq!(cell_val(&app, "C1"), Value::Empty, "one undo takes only the last cell");
    assert_eq!(cell_val(&app, "B1"), Value::Text("世界".into()));
}

/// F2 opens the editor with the caret at the end; Esc cancels it. Grid Shift+Tab/Tab
/// move the selection across cells when no editor is open.
#[test]
fn f2_open_and_shift_tab_navigation() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "A1", "input": "ab"})).unwrap();
    app.run("cell.set", json!({"cell": "B1", "input": "cd"})).unwrap();
    app.run("selection.set", json!({"cell": "B1"})).unwrap();
    frame(&ctx, &mut app, 0.05, vec![key(Key::F2, Modifiers::NONE)]);
    assert!(app.editor.is_some(), "F2 opened the editor");
    assert_eq!(typed(&app), "cd");
    assert_eq!(caret(&app), 2, "F2 places the caret at the end");
    frame(&ctx, &mut app, 0.06, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.editor.is_none(), "Esc cancels the F2 edit");
    assert_eq!(cell_val(&app, "B1"), Value::Text("cd".into()));
    // Refocus the grid by clicking B1 (after Esc the focus chain would eat Tab).
    let b1c = cell_rect(&app, "B1").center();
    press(&ctx, &mut app, 0.065, b1c);
    release(&ctx, &mut app, 0.066, b1c);
    frame(&ctx, &mut app, 0.067, vec![]);
    frame(&ctx, &mut app, 0.07, vec![Event::ModifiersChanged(Modifiers::SHIFT), key(Key::Tab, Modifiers::SHIFT)]);
    assert_eq!(app.session.active().unwrap().selection.a1(), "A1", "Shift+Tab moves back to A1");
    frame(&ctx, &mut app, 0.08, vec![Event::ModifiersChanged(Modifiers::NONE), key(Key::Tab, Modifiers::NONE)]);
    assert_eq!(app.session.active().unwrap().selection.a1(), "B1", "Tab moves forward to B1");
}

/// Undo inside the editor walks back only the editing steps (the cell value is untouched
/// until Enter); redo walks forward again. Two undos always land back on the opened text.
#[test]
fn editor_internal_undo_redo_never_touches_the_cell() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "A1", "input": "ab"})).unwrap();
    frame(&ctx, &mut app, 0.05, vec![key(Key::F2, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.06, vec![]);
    frame(&ctx, &mut app, 0.07, vec![Event::Text("c".into())]);
    frame(&ctx, &mut app, 0.08, vec![Event::Text("d".into())]);
    assert_eq!(typed(&app), "abcd");
    assert_eq!(cell_val(&app, "A1"), Value::Text("ab".into()), "typing has not reached the cell");
    // Let the typing go stable so the undoer records a point for it (feed_state
    // only saves once typing pauses past its stable window). COMMAND (not CTRL)
    // mirrors the command bit egui-winit sets for the physical Ctrl key.
    frame(&ctx, &mut app, 10.0, vec![]);
    frame(&ctx, &mut app, 10.01, vec![Event::ModifiersChanged(Modifiers::COMMAND), key(Key::Z, Modifiers::COMMAND)]);
    assert_ne!(typed(&app), "abcd", "one undo reverted at least the last typing step");
    assert_eq!(cell_val(&app, "A1"), Value::Text("ab".into()));
    frame(&ctx, &mut app, 10.02, vec![key(Key::Z, Modifiers::COMMAND)]);
    assert_eq!(typed(&app), "ab", "undo walks back to the opened text");
    assert_eq!(cell_val(&app, "A1"), Value::Text("ab".into()), "a second editor-undo must not cross into workbook undo");
    frame(
        &ctx,
        &mut app,
        10.03,
        vec![Event::ModifiersChanged(Modifiers::COMMAND | Modifiers::SHIFT), key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT)],
    );
    frame(&ctx, &mut app, 10.04, vec![key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT)]);
    assert_eq!(typed(&app), "abcd", "redo restores the exact typed text (one redo if the inputs merged, two if split)");
    assert_eq!(cell_val(&app, "A1"), Value::Text("ab".into()), "the cell is still untouched");
    frame(&ctx, &mut app, 10.05, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.editor.is_none());
    assert_eq!(cell_val(&app, "A1"), Value::Text("ab".into()));
}

/// Mixed CJK/Latin caret work: stepping over a Han cluster lands on cluster boundaries,
/// and a commit replaces exactly the selected cluster.
#[test]
fn mixed_cjk_caret_and_selection_replace() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "A1", "input": "a你b好c"})).unwrap();
    frame(&ctx, &mut app, 0.05, vec![key(Key::F2, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.06, vec![]);
    assert_eq!(caret(&app), 5, "F2 caret at the end");
    frame(&ctx, &mut app, 0.07, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.08, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    assert_eq!(caret(&app), 3, "two steps land between b and the Han cluster");
    frame(&ctx, &mut app, 0.09, vec![key(Key::ArrowRight, Modifiers::SHIFT)]);
    frame(&ctx, &mut app, 0.10, vec![commit("X")]);
    assert_eq!(typed(&app), "a你bXc", "the commit replaced exactly the selected Han cluster");
}

/// Commit paths after editing: Enter commits and moves the selection down (ordinary
/// Enter on the grid only navigates — F2 is what opens an edit, grid.rs Key::Enter vs
/// Key::F2 arms); Shift+Tab inside the editor commits and moves left; F2 on an empty
/// cell plus Esc preserves it; workbook Undo/Redo restore the exact old/new values.
/// (Workbook undo/redo exact restoration itself is also pinned at
/// ime_composition.rs:397-402 and the consecutive-cell undo at feel_probes.rs:338.)
#[test]
fn post_commit_navigation_and_workbook_undo_redo_exact() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "A1", "input": "orig"})).unwrap();
    app.run("cell.set", json!({"cell": "B1", "input": "bval"})).unwrap();
    app.run("selection.set", json!({"cell": "B1"})).unwrap();
    frame(&ctx, &mut app, 0.05, vec![key(Key::F2, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.06, vec![]);
    frame(&ctx, &mut app, 0.07, vec![Event::Text("X".into())]);
    assert_eq!(typed(&app), "bvalX");
    frame(&ctx, &mut app, 0.08, vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(app.editor.is_none(), "Enter committed and closed the edit");
    assert_eq!(cell_val(&app, "B1"), Value::Text("bvalX".into()));
    assert_eq!(app.session.active().unwrap().selection.a1(), "B2", "Enter commits and moves the selection down");
    // Back in B1's actual edit state, Shift+Tab commits and moves left to A1.
    app.run("selection.set", json!({"cell": "B1"})).unwrap();
    frame(&ctx, &mut app, 0.09, vec![key(Key::F2, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.10, vec![]);
    frame(&ctx, &mut app, 0.11, vec![Event::Text("Z".into())]);
    assert_eq!(typed(&app), "bvalXZ");
    frame(&ctx, &mut app, 0.12, vec![Event::ModifiersChanged(Modifiers::SHIFT), key(Key::Tab, Modifiers::SHIFT)]);
    assert!(app.editor.is_none(), "Shift+Tab committed and closed the edit");
    assert_eq!(cell_val(&app, "B1"), Value::Text("bvalXZ".into()), "Shift+Tab committed the edited value");
    assert_eq!(app.session.active().unwrap().selection.a1(), "A1", "Shift+Tab commit moves the selection left to A1");
    // Ordinary Enter on the grid only navigates (down); F2 opens the edit, Esc preserves.
    frame(&ctx, &mut app, 0.13, vec![key(Key::Enter, Modifiers::NONE)]);
    assert!(app.editor.is_none(), "grid Enter navigates only, it does not open an edit");
    assert_eq!(app.session.active().unwrap().selection.a1(), "B2", "Enter after a tab run returns to the tab-start column (B) on the next row");
    frame(&ctx, &mut app, 0.14, vec![key(Key::F2, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.15, vec![]);
    assert!(app.editor.is_some(), "F2 opens the edit");
    assert_eq!(typed(&app), "", "the empty cell opens empty");
    frame(&ctx, &mut app, 0.16, vec![Event::Text("Y".into())]);
    assert_eq!(typed(&app), "Y");
    frame(&ctx, &mut app, 0.17, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.editor.is_none());
    assert_eq!(cell_val(&app, "A2"), Value::Empty, "Esc preserved the empty cell");
    app.run("edit.undo", json!({})).unwrap();
    assert_eq!(cell_val(&app, "B1"), Value::Text("bvalX".into()), "workbook undo reverts the Shift+Tab commit exactly");
    assert_eq!(cell_val(&app, "A1"), Value::Text("orig".into()));
    app.run("edit.redo", json!({})).unwrap();
    assert_eq!(cell_val(&app, "B1"), Value::Text("bvalXZ".into()), "workbook redo restores the exact committed value");
}

/// Editor-internal undo must not cross into a previous edit session: the TextEdit
/// undo stack is keyed by widget id and otherwise survives `begin_edit`, so Ctrl+Z
/// in the second edit would resurrect the first edit's text (observed live on X11:
/// a fresh F2 session undid back to the previous cell's typed text). A fresh edit
/// session has nothing to undo.
#[test]
fn editor_undo_starts_fresh_each_edit_session() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "A1", "input": "aa"})).unwrap();
    frame(&ctx, &mut app, 0.05, vec![key(Key::F2, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.06, vec![]);
    frame(&ctx, &mut app, 0.07, vec![Event::Text("b".into())]);
    assert_eq!(typed(&app), "aab");
    frame(&ctx, &mut app, 0.08, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(cell_val(&app, "A1"), Value::Text("aab".into()));
    app.run("cell.set", json!({"cell": "B1", "input": "bb"})).unwrap();
    app.run("selection.set", json!({"cell": "B1"})).unwrap();
    frame(&ctx, &mut app, 0.09, vec![key(Key::F2, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.10, vec![]);
    assert_eq!(typed(&app), "bb");
    frame(&ctx, &mut app, 0.11, vec![Event::ModifiersChanged(Modifiers::COMMAND), key(Key::Z, Modifiers::COMMAND)]);
    assert_eq!(typed(&app), "bb", "a fresh edit session has nothing to undo");
    assert_eq!(cell_val(&app, "B1"), Value::Text("bb".into()));
    assert_eq!(cell_val(&app, "A1"), Value::Text("aab".into()));
    frame(&ctx, &mut app, 0.12, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(app.editor.is_none());
}

fn cell_rect(app: &SheetApp, a1: &str) -> Rect {
    let sheet = app.session.active().unwrap().wb.active().unwrap();
    Geo::new(sheet, app.grid.rect.unwrap(), app.view().scroll).cell_rect(sheet, CellRef::parse(a1).unwrap())
}

fn press(ctx: &Context, app: &mut SheetApp, t: f64, pos: Pos2) {
    frame(
        ctx,
        app,
        t,
        vec![Event::PointerMoved(pos), Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }],
    );
}

fn drag_to(ctx: &Context, app: &mut SheetApp, t: f64, pos: Pos2) {
    frame(ctx, app, t, vec![Event::PointerMoved(pos)]);
}

fn release(ctx: &Context, app: &mut SheetApp, t: f64, pos: Pos2) {
    frame(
        ctx,
        app,
        t,
        vec![Event::PointerMoved(pos), Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }],
    );
}

/// P2 live finding (blank sheet, real mouse): dragging a two-number selection's fill
/// handle extends the +10 series; a single number drag copies it.
#[test]
fn fill_drag_extends_a_two_number_series_and_copies_a_single_number() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "B1", "input": "10"})).unwrap();
    app.run("cell.set", json!({"cell": "B2", "input": "20"})).unwrap();
    app.run("cell.set", json!({"cell": "D1", "input": "7"})).unwrap();
    frame(&ctx, &mut app, 0.05, vec![]);
    frame(&ctx, &mut app, 0.06, vec![]);
    // Select B1:B2 by dragging, then drag B2's fill handle (centred on its corner) to B4.
    let b1 = cell_rect(&app, "B1").center();
    let b2 = cell_rect(&app, "B2").center();
    press(&ctx, &mut app, 0.07, b1);
    drag_to(&ctx, &mut app, 0.08, b2);
    release(&ctx, &mut app, 0.09, b2);
    frame(&ctx, &mut app, 0.10, vec![]);
    let handle = cell_rect(&app, "B2").right_bottom();
    let b3c = cell_rect(&app, "B3").center();
    let b4 = cell_rect(&app, "B4").center();
    press(&ctx, &mut app, 0.11, handle);
    drag_to(&ctx, &mut app, 0.12, b3c);
    drag_to(&ctx, &mut app, 0.13, b4);
    release(&ctx, &mut app, 0.14, b4);
    frame(&ctx, &mut app, 0.15, vec![]);
    assert_eq!(cell_val(&app, "B3"), Value::Number(30.0));
    assert_eq!(cell_val(&app, "B4"), Value::Number(40.0));
    // Single number: drag copies.
    app.run("selection.set", json!({"cell": "D1"})).unwrap();
    frame(&ctx, &mut app, 0.16, vec![]);
    let handle = cell_rect(&app, "D1").right_bottom();
    let d2c = cell_rect(&app, "D2").center();
    let d3 = cell_rect(&app, "D3").center();
    press(&ctx, &mut app, 0.17, handle);
    drag_to(&ctx, &mut app, 0.18, d2c);
    drag_to(&ctx, &mut app, 0.19, d3);
    release(&ctx, &mut app, 0.20, d3);
    frame(&ctx, &mut app, 0.21, vec![]);
    assert_eq!(cell_val(&app, "D2"), Value::Number(7.0));
    assert_eq!(cell_val(&app, "D3"), Value::Number(7.0));
}

/// P2 live finding (rich fixture, freeze at C3): B5's fill handle is centred on the
/// freeze boundary; presses in its right half fell in the scrolling pane and the pane
/// restriction rejected them, although the square is painted whole. The handle now
/// reacts anywhere on its square.
#[test]
fn fill_handle_right_half_works_at_a_freeze_boundary() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "B5", "input": "10"})).unwrap();
    app.run("view.freezePanes", json!({"cell": "C3"})).unwrap();
    app.run("selection.set", json!({"cell": "B5"})).unwrap();
    frame(&ctx, &mut app, 0.05, vec![]);
    frame(&ctx, &mut app, 0.06, vec![]);
    let handle = cell_rect(&app, "B5").right_bottom() + vec2(3.0, 0.0);
    let b6c = cell_rect(&app, "B6").center();
    let b8 = cell_rect(&app, "B8").center();
    press(&ctx, &mut app, 0.07, handle);
    drag_to(&ctx, &mut app, 0.08, b6c);
    drag_to(&ctx, &mut app, 0.09, b8);
    release(&ctx, &mut app, 0.10, b8);
    frame(&ctx, &mut app, 0.11, vec![]);
    assert_eq!(cell_val(&app, "B6"), Value::Number(10.0));
    assert_eq!(cell_val(&app, "B8"), Value::Number(10.0));
}

/// P2 live finding: Ctrl+Alt+V is bound to the Paste Special dialog (keymap.rs) and
/// its Formats mnemonic is `t`; pasting formats only keeps the destination value and
/// takes the source bold.
#[test]
fn paste_special_formats_only_pastes_bold_and_keeps_the_value() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "B3", "input": "77"})).unwrap();
    app.run("home.bold", json!({"range": "B3"})).unwrap();
    app.run("cell.set", json!({"cell": "E3", "input": "55"})).unwrap();
    app.run("selection.set", json!({"cell": "B3"})).unwrap();
    // egui-winit turns the platform copy chord into an `Event::Copy`, which is
    // what the grid's copy arm consumes (grid.rs keyboard loop).
    frame(&ctx, &mut app, 0.05, vec![Event::Copy]);
    frame(&ctx, &mut app, 0.06, vec![]);
    app.run("selection.set", json!({"cell": "E3"})).unwrap();
    frame(&ctx, &mut app, 0.07, vec![Event::ModifiersChanged(Modifiers::CTRL | Modifiers::ALT), key(Key::V, Modifiers::CTRL | Modifiers::ALT)]);
    frame(&ctx, &mut app, 0.08, vec![]);
    frame(&ctx, &mut app, 0.09, vec![]);
    assert_eq!(app.dialog.as_ref().map(|d| d.name.as_str()), Some("pasteSpecial"));
    frame(&ctx, &mut app, 0.10, vec![key(Key::T, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.11, vec![Event::ModifiersChanged(Modifiers::NONE), key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut app, 0.12, vec![]);
    if app.dialog.is_some() {
        // Enter may not have landed on OK yet (focus is re-requested until it
        // sticks); click the OK button at the dialog's bottom-right instead.
        let rect = ctx.memory(|m| m.area_rect(egui::Id::unique("dialog").with("pasteSpecial"))).unwrap();
        let ok_pos = pos2(rect.right() - 36.0, rect.bottom() - 20.0);
        press(&ctx, &mut app, 0.13, ok_pos);
        release(&ctx, &mut app, 0.14, ok_pos);
    }
    frame(&ctx, &mut app, 0.15, vec![]);
    let got = app.run("cell.get", json!({"cell": "E3"})).unwrap();
    assert_eq!(got.get("input").and_then(|v| v.as_str()), Some("55"));
    assert_eq!(got.pointer("/style/font/bold").and_then(|v| v.as_bool()), Some(true));
    assert!(app.dialog.is_none());
}

/// The ghost-handle negative (P2 freeze retest): with B5 scrolled up under the frozen
/// rows its corner point lies over frozen cells; a drag there must not fill from B5.
#[test]
fn scrolled_under_frozen_selection_does_not_fill_from_its_hidden_corner() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "B5", "input": "10"})).unwrap();
    app.run("view.freezePanes", json!({"cell": "C3"})).unwrap();
    app.run("selection.set", json!({"cell": "B5"})).unwrap();
    frame(&ctx, &mut app, 0.05, vec![]);
    frame(&ctx, &mut app, 0.06, vec![]);
    // Scroll just enough that B5's bottom edge sits 2pt above the freeze split, so
    // its corner point lies geometrically on a frozen-row cell: B2's bottom is the
    // split and does not move when scrolling.
    let split_y = cell_rect(&app, "B2").bottom();
    let dy = cell_rect(&app, "B5").bottom() - split_y + 2.0;
    app.view_mut().unwrap().scroll.y += dy;
    frame(&ctx, &mut app, 0.07, vec![]);
    let corner = cell_rect(&app, "B5").right_bottom() + vec2(3.0, 0.0);
    let b2_top = cell_rect(&app, "B2").top();
    assert!(corner.y > b2_top && corner.y < split_y, "press point is on a frozen-row cell");
    press(&ctx, &mut app, 0.08, corner);
    drag_to(&ctx, &mut app, 0.09, corner + vec2(0.0, 40.0));
    release(&ctx, &mut app, 0.10, corner + vec2(0.0, 40.0));
    frame(&ctx, &mut app, 0.11, vec![]);
    assert_eq!(cell_val(&app, "B6"), Value::Empty);
    assert_eq!(cell_val(&app, "B5"), Value::Number(10.0));
}

/// P3: the painted fill-handle square must match the hittable corner across a freeze
/// split (previously its right half was pane-clipped away while still hittable), and
/// must vanish entirely when the corner is scrolled under the frozen rows.
#[test]
fn frozen_fill_handle_paint_rect_crosses_split_and_hides_when_scrolled_under() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "B5", "input": "10"})).unwrap();
    app.run("view.freezePanes", json!({"cell": "C3"})).unwrap();
    app.run("selection.set", json!({"cell": "B5"})).unwrap();
    frame(&ctx, &mut app, 0.05, vec![]);
    frame(&ctx, &mut app, 0.06, vec![]);
    let corner = cell_rect(&app, "B5").right_bottom();
    let rect = {
        let geo = app.grid.geo.as_ref().expect("geo");
        let doc = app.session.active().expect("doc");
        let sh = doc.wb.active().expect("sheet");
        cella_ui_egui::grid::fill_handle_paint_rect(geo, sh, &doc.selection)
    };
    let rect = rect.expect("visible corner paints a handle square");
    assert_eq!(rect.center(), corner, "square centred on the corner");
    assert!(rect.right() > corner.x, "paint extends past the freeze split into the scrolled pane");
    // Scrolled just under the frozen rows: no square at all (no residual).
    let split_y = cell_rect(&app, "B2").bottom();
    let dy = cell_rect(&app, "B5").bottom() - split_y + 2.0;
    app.view_mut().unwrap().scroll.y += dy;
    frame(&ctx, &mut app, 0.07, vec![]);
    let gone = {
        let geo = app.grid.geo.as_ref().expect("geo");
        let doc = app.session.active().expect("doc");
        let sh = doc.wb.active().expect("sheet");
        cella_ui_egui::grid::fill_handle_paint_rect(geo, sh, &doc.selection)
    };
    assert!(gone.is_none(), "scrolled-under corner paints nothing");
}

fn frame_shapes(ctx: &Context, app: &mut SheetApp, time: f64, events: Vec<Event>) -> Vec<egui::epaint::ClippedShape> {
    let mut output = ctx.run_ui(
        RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0))), time: Some(time), events, ..Default::default() },
        |ui| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
    );
    output.textures_delta.clear();
    output.shapes
}

fn filled_shapes(shapes: &[egui::Shape], out: &mut Vec<(Rect, egui::Color32)>) {
    for s in shapes {
        match s {
            egui::Shape::Rect(rs) => {
                if rs.fill != egui::Color32::TRANSPARENT {
                    out.push((rs.rect, rs.fill));
                }
            }
            egui::Shape::Vec(v) => filled_shapes(v, out),
            _ => {}
        }
    }
}

fn filled_rects(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<(Rect, egui::Color32)>) {
    for c in shapes {
        filled_shapes(std::slice::from_ref(&c.shape), out);
    }
}

fn handle_square_at(shapes: &[egui::epaint::ClippedShape], corner: Pos2) -> bool {
    let mut rects = Vec::new();
    filled_rects(shapes, &mut rects);
    rects.iter().any(|(r, _)| r.width() > 5.5 && r.width() < 6.5 && r.height() > 5.5 && r.height() < 6.5 && (r.center() - corner).length() < 0.75)
}

/// Real-paint regression (P3 lead review): the Normal-view handle square is actually
/// emitted, vanishes for the copied range and after scrolling the corner under the
/// frozen rows, and returns when the copy is cleared.
#[test]
fn fill_handle_really_paints_in_normal_view_and_hides_when_copied_or_scrolled() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "B5", "input": "10"})).unwrap();
    app.run("view.freezePanes", json!({"cell": "C3"})).unwrap();
    app.run("selection.set", json!({"cell": "B5"})).unwrap();
    frame(&ctx, &mut app, 0.05, vec![]);
    let corner = cell_rect(&app, "B5").right_bottom();
    let shapes = frame_shapes(&ctx, &mut app, 0.06, vec![]);
    assert!(handle_square_at(&shapes, corner), "normal view paints the handle square at the corner");
    app.run("edit.copy", json!({"range": "B5"})).unwrap();
    frame(&ctx, &mut app, 0.07, vec![]);
    let shapes = frame_shapes(&ctx, &mut app, 0.08, vec![]);
    assert!(!handle_square_at(&shapes, corner), "copied range paints no handle square");
    frame(&ctx, &mut app, 0.09, vec![key(Key::Escape, Modifiers::NONE)]);
    let shapes = frame_shapes(&ctx, &mut app, 0.10, vec![]);
    assert!(handle_square_at(&shapes, corner), "clearing the copy restores the handle square");
    let split_y = cell_rect(&app, "B2").bottom();
    let dy = cell_rect(&app, "B5").bottom() - split_y + 2.0;
    app.view_mut().unwrap().scroll.y += dy;
    frame(&ctx, &mut app, 0.11, vec![]);
    let shapes = frame_shapes(&ctx, &mut app, 0.12, vec![]);
    let corner2 = cell_rect(&app, "B5").right_bottom();
    assert!(!handle_square_at(&shapes, corner2), "scrolled-under corner paints no square");
}

/// Real-paint regression: Page Layout paints the handle through paint_selection
/// (paper_view), clipped to the page, and drops it for the copied range.
#[test]
fn fill_handle_really_paints_in_page_layout() {
    let (ctx, mut app) = app();
    app.run("cell.set", json!({"cell": "B5", "input": "10"})).unwrap();
    app.run("view.pageLayout", json!({})).unwrap();
    app.run("selection.set", json!({"cell": "B5"})).unwrap();
    frame(&ctx, &mut app, 0.05, vec![]);
    frame(&ctx, &mut app, 0.06, vec![]);
    let corner = {
        let geo = app.grid.geo.as_ref().expect("geo");
        let doc = app.session.active().expect("doc");
        let sh = doc.wb.active().expect("sheet");
        geo.range_rect(sh, cella_engine::core::RangeRef::cell(CellRef::parse("B5").expect("B5"))).right_bottom()
    };
    let shapes = frame_shapes(&ctx, &mut app, 0.07, vec![]);
    assert!(handle_square_at(&shapes, corner), "page layout paints the handle square at the corner");
    app.run("edit.copy", json!({"range": "B5"})).unwrap();
    frame(&ctx, &mut app, 0.08, vec![]);
    let shapes = frame_shapes(&ctx, &mut app, 0.09, vec![]);
    assert!(!handle_square_at(&shapes, corner), "page layout copied range paints no handle square");
}
