//! The Comments pane: one Show Comments button, a pane that keeps its width (#710), flat comment
//! rows, reply drafts and the address jump.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use egui::accesskit::Role;
use egui::{Event, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

const WIDTH: f32 = 1200.0;

fn harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    let mut h = egui_kittest::Harness::builder().with_step_dt(1.0 / 60.0).with_size(vec2(WIDTH, 800.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SheetApp::new(session, Default::default()),
    );
    h.run_steps(4);
    h
}

fn grid_right(h: &Harness) -> f32 {
    h.state().grid.rect.unwrap().right()
}

/// The centre of the task pane's own resize handle: egui publishes it as the "Resize panel"
/// splitter. Dragging the grid's right edge is not the same point — the grid's scroll-bar strip
/// sits between the two, and the window frame can add its own offset.
fn resize_handle(h: &Harness) -> Pos2 {
    h.get_all_by_role_and_label(Role::Splitter, "Resize panel").next().expect("the task pane's resize handle").rect().center()
}

/// A comment whose author line and reply row are wide enough to push the pane if they don't wrap.
fn open_pane_on_long_comment(h: &mut Harness) {
    let text = "A long comment that should wrap inside the pane instead of pushing it wider. ".repeat(6);
    let author = "Someone With A Rather Long Display Name, Finance Department, Head Office";
    h.state_mut().run("review.newComment", json!({"cell": "B2", "text": text, "author": author})).unwrap();
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(3);
}

fn drag(h: &mut Harness, from: Pos2, to: Pos2) {
    let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.input_mut().events.extend([Event::PointerMoved(from), press(from, true)]);
    h.step();
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        h.input_mut().events.push(Event::PointerMoved(from + (to - from) * t));
        h.step();
    }
    h.input_mut().events.push(press(to, false));
    h.run_steps(3);
}

/// The rectangle of the node labelled `label` that sits in the Comments pane. The ribbon and the
/// grid share some labels (Delete, Send, Reply…), so the pane is the region right of the grid's
/// edge rather than the whole window.
fn pane_rect(h: &Harness, label: &str) -> egui::Rect {
    let left = grid_right(h);
    h.get_all_by_label(label)
        .map(|node| node.rect())
        .find(|rect| rect.center().x > left)
        .unwrap_or_else(|| panic!("no node labelled {label:?} in the Comments pane"))
}

fn pane_role_rect(h: &Harness, role: Role, label: &str) -> egui::Rect {
    let left = grid_right(h);
    h.get_all_by_role_and_label(role, label)
        .map(|node| node.rect())
        .find(|rect| rect.center().x > left)
        .unwrap_or_else(|| panic!("no {role:?} named {label:?} in the Comments pane"))
}

fn pane_disabled(h: &Harness, label: &str) -> bool {
    let left = grid_right(h);
    h.get_all_by_label(label)
        .find(|node| node.rect().center().x > left)
        .unwrap_or_else(|| panic!("no node labelled {label:?} in the Comments pane"))
        .accesskit_node()
        .is_disabled()
}

fn click_in_pane(h: &mut Harness, label: &str) {
    let left = grid_right(h);
    {
        let node = h
            .get_all_by_label(label)
            .find(|node| node.rect().center().x > left)
            .unwrap_or_else(|| panic!("no node labelled {label:?} in the Comments pane"));
        node.click();
    }
    h.run_steps(2);
}

fn click_role_in_pane(h: &mut Harness, role: Role, label: &str) {
    let left = grid_right(h);
    {
        let node = h
            .get_all_by_role_and_label(role, label)
            .find(|node| node.rect().center().x > left)
            .unwrap_or_else(|| panic!("no {role:?} named {label:?} in the Comments pane"));
        node.click();
    }
    h.run_steps(2);
}

fn close_comments_pane(h: &mut Harness) {
    let grid = h.state().grid.rect.unwrap();
    {
        let close = h
            .get_all_by_role_and_label(Role::Button, "Close")
            .find(|node| {
                let rect = node.rect();
                rect.center().x > grid.right() && rect.center().y > grid.top() && rect.center().y < grid.top() + 40.0
            })
            .expect("the pane's Close button in its title row");
        close.click();
    }
    h.run_steps(3);
}

fn reply_value(h: &Harness) -> String {
    h.get_by_role_and_label(Role::TextInput, "Reply…").value().unwrap_or_default()
}

fn active_cell(h: &Harness) -> String {
    h.state().session.active().map(|d| d.selection.active.a1()).unwrap_or_default()
}

fn cell_input(h: &Harness, cell: &str) -> String {
    let at = cella_engine::core::CellRef::parse(cell).expect("a cell address");
    h.state().session.active().and_then(|d| d.wb.active().map(|sh| sh.input_text(at))).unwrap_or_default()
}

fn comment_at(h: &Harness, cell: &str) -> Option<cella_engine::model::Comment> {
    let d = h.state().session.active()?;
    let sh = d.wb.active()?;
    sh.comments.iter().find(|(c, _)| c.a1() == cell).map(|(_, m)| m.clone())
}

#[test]
fn the_pane_does_not_grow_on_its_own_and_keeps_a_manual_resize() {
    let mut h = harness();
    open_pane_on_long_comment(&mut h);
    let opened = grid_right(&h);
    // The strip between the grid's edge and the pane's handle is the grid's scroll-bar column;
    // measure it from the real handle rather than from a pre-open frame.
    let gutter = resize_handle(&h).x - opened;
    assert!(WIDTH - opened < WIDTH / 2.0, "the pane opens at its default width, got {}", WIDTH - opened);
    h.run_steps(60);
    assert_eq!(grid_right(&h), opened, "the pane must not widen itself frame after frame");

    // Drag the pane's own handle 150px to the left: the new width stays. The handle straddles the
    // pane boundary; the grid's vertical scroll-bar track is drawn after the panel and covers the
    // grid-side half, so the drag starts on the pane-side half — still the real handle.
    let handle = resize_handle(&h);
    let edge = handle + vec2(2.0, 0.0);
    drag(&mut h, edge, edge - vec2(150.0, 0.0));
    let resized = grid_right(&h);
    // The grab point is on the handle itself; allow some slack on the 150px.
    assert!(opened - resized > 120.0, "the drag widens the pane, grid edge {opened} -> {resized}");
    h.run_steps(60);
    assert_eq!(grid_right(&h), resized, "a manual resize must hold");

    // Dragged almost to the window's left edge, the pane stops at half the window.
    let edge = resize_handle(&h) + vec2(2.0, 0.0);
    drag(&mut h, edge, pos2(60.0, 450.0));
    assert!(grid_right(&h) > WIDTH / 2.0 - gutter - 30.0, "the pane is capped at half the window, grid edge {}", grid_right(&h));
}

/// How many separate ribbon buttons show `tip` when hovered, scanning the band's top row.
fn buttons_with_tip(h: &mut Harness, tip: &str) -> usize {
    h.ctx.all_styles_mut(|s| s.interaction.tooltip_delay = 0.0);
    let (mut count, mut inside) = (0, false);
    let mut x = 2.0;
    while x < WIDTH {
        h.input_mut().events.push(Event::PointerMoved(pos2(x, 97.0)));
        h.run_steps(6);
        let shown = h.query_all_by_value(tip).next().is_some();
        if shown && !inside {
            count += 1;
        }
        inside = shown;
        x += 8.0;
    }
    count
}

#[test]
fn review_has_a_single_show_comments_button() {
    let mut h = harness();
    h.state_mut().ui.ribbon_tab = "Review".into();
    h.run_steps(2);
    // The scan has to find a known single button, or a count of one below would prove nothing.
    assert_eq!(buttons_with_tip(&mut h, "New Comment"), 1);
    assert_eq!(buttons_with_tip(&mut h, "Comments pane"), 1);
}

#[test]
fn opening_and_closing_the_pane_leaves_the_selected_cell_where_it_was() {
    let mut h = harness();
    h.state_mut().run("review.newNote", json!({"cell": "H4", "text": "Q4 vs Q1 growth for each region.", "author": "Cella User"})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "C5"})).unwrap();
    h.run_steps(2);
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(3);
    assert!(h.state().session.comments_pane, "the Comments command opens the pane");
    assert!(pane_role_rect(&h, Role::Link, "H4").center().x > grid_right(&h), "the note is listed in the pane");
    assert_eq!(active_cell(&h), "C5", "opening the pane must not select the comment");
    // The pane's own Close button, not the window's: a button in the pane's title row, i.e. the
    // first strip below the grid's top. The window's Close lives above the grid.
    close_comments_pane(&mut h);
    assert!(!h.state().session.comments_pane, "Close closes the Comments pane");
    assert_eq!(active_cell(&h), "C5", "closing the pane must not select the comment either");
}

#[test]
fn only_the_address_link_jumps_to_the_comment() {
    let mut h = harness();
    h.state_mut().run("review.newNote", json!({"cell": "H4", "text": "Q4 vs Q1 growth for each region.", "author": "Cella User"})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "C5"})).unwrap();
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(3);
    click_in_pane(&mut h, "Q4 vs Q1 growth for each region.");
    assert_eq!(active_cell(&h), "C5", "clicking the comment body does not jump");
    click_in_pane(&mut h, "Cella User");
    assert_eq!(active_cell(&h), "C5", "clicking the author does not jump");
    click_role_in_pane(&mut h, Role::Link, "H4");
    assert_eq!(active_cell(&h), "H4", "clicking the address link is what jumps");
}

#[test]
fn a_blank_reply_cannot_be_sent_and_typing_stays_in_the_reply_field() {
    let mut h = harness();
    h.state_mut().run("review.newNote", json!({"cell": "B2", "text": "Check the East figure.", "author": "Cella User"})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "A1"})).unwrap();
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(3);
    assert!(h.query_by_role_and_label(Role::TextInput, "Reply…").is_some(), "the shared reply field publishes its accessible name");
    assert_eq!(reply_value(&h), "", "the reply field starts empty");
    assert!(pane_disabled(&h, "Send"), "an empty reply cannot be sent");
    click_role_in_pane(&mut h, Role::TextInput, "Reply…");
    h.input_mut().events.push(Event::Text("   ".into()));
    h.run_steps(2);
    assert_eq!(reply_value(&h), "   ", "the field keeps what was typed in it");
    assert!(pane_disabled(&h, "Send"), "whitespace alone cannot be sent");
    h.input_mut().events.push(Event::Text("East checks out".into()));
    h.run_steps(2);
    assert!(!pane_disabled(&h, "Send"), "text makes Send available");
    assert!(h.state().editor.is_none(), "typing a reply does not start a cell edit");
    assert_eq!(cell_input(&h, "A1"), "", "typing a reply does not write the grid");
    assert_eq!(active_cell(&h), "A1", "typing a reply does not move the selection");
    assert!(comment_at(&h, "B2").is_some_and(|c| c.replies.is_empty()), "typing a reply does not send it");
}

#[test]
fn enter_sends_the_reply_without_the_grid_taking_the_key() {
    let mut h = harness();
    h.state_mut().run("review.newNote", json!({"cell": "B2", "text": "Check the East figure.", "author": "Cella User"})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "A1"})).unwrap();
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(3);
    click_role_in_pane(&mut h, Role::TextInput, "Reply…");
    h.input_mut().events.push(Event::Text("Approved".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    let comment = comment_at(&h, "B2").expect("the note is still there");
    assert_eq!(comment.replies, vec![("Cella User".to_string(), "Approved".to_string())], "Enter sends the reply");
    assert!(!comment.threaded, "replying to a note keeps it a note");
    assert_eq!(reply_value(&h), "", "the sent reply empties the field");
    assert!(pane_disabled(&h, "Send"), "the field is blank again");
    assert!(h.state().editor.is_none(), "Enter in the reply field does not start a cell edit");
    assert_eq!(active_cell(&h), "A1", "Enter in the reply field does not move the grid selection");
    assert_eq!(cell_input(&h, "A1"), "", "Enter in the reply field does not write the grid");
}

#[test]
fn a_long_author_wraps_under_the_address_and_the_actions_keep_their_row() {
    let mut h = harness();
    let text = "A long comment that should wrap inside the pane instead of pushing it wider. ".repeat(6);
    let text = text.trim().to_string();
    let author = "Someone With A Rather Long Display Name, Finance Department, Head Office";
    h.state_mut().run("review.newComment", json!({"cell": "B2", "text": text, "author": author})).unwrap();
    h.state_mut().run("selection.set", json!({"range": "C5"})).unwrap();
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(4);
    let pane_left = grid_right(&h);
    assert!(WIDTH - pane_left < WIDTH / 2.0, "the pane stays within half the window");
    let address = pane_role_rect(&h, Role::Link, "B2");
    let author_rect = pane_rect(&h, author);
    let delete = pane_rect(&h, "Delete");
    let resolve = pane_rect(&h, "Resolve");
    let body = pane_rect(&h, &text);
    let field = pane_role_rect(&h, Role::TextInput, "Reply…");
    let send = pane_rect(&h, "Send");
    let right = WIDTH - 10.0 + 0.5;
    assert!(delete.left() >= address.right(), "Delete stays right of the address: {delete:?} vs {address:?}");
    assert!(resolve.left() >= address.right(), "Resolve stays right of the address: {resolve:?} vs {address:?}");
    assert!(delete.right() <= right && resolve.right() <= right, "the row actions stay inside the pane");
    assert!(delete.top() < field.top() && resolve.top() < field.top(), "Resolve/Delete are in the item's header row");
    assert!(author_rect.top() >= address.bottom() - 0.5, "the long author takes its own line: {author_rect:?} vs {address:?}");
    assert!(author_rect.right() <= right, "the author wraps inside the pane: {author_rect:?}");
    assert!(author_rect.height() > 20.0, "the long author wrapped over several lines: {author_rect:?}");
    assert!(body.right() <= right, "the body wraps inside the pane: {body:?}");
    let header_gap = body.top() - author_rect.bottom();
    assert!((-0.5..=12.0).contains(&header_gap), "a wrapped header stays close to its body: {header_gap}px");
    let body_gap = field.top() - body.bottom();
    assert!((-0.5..=12.0).contains(&body_gap), "a multi-line body stays close to its field: {body_gap}px");
    assert!(field.width() > 100.0, "the reply field keeps its row: {field:?}");
    assert!(send.top() >= field.bottom() - 0.5, "Send is on its own line below the reply field: {send:?} vs {field:?}");
    assert!(send.top() - field.bottom() <= 12.0, "Send sits close under the field, not centred in the leftover pane: {send:?} vs {field:?}");
    assert!(send.height() <= 24.0, "Send keeps the compact control height: {send:?}");
    assert!(send.right() <= right, "Send stays inside the pane");
    assert_eq!(active_cell(&h), "C5", "listing the comment does not move the selection");
}

#[test]
fn a_resolved_comment_shows_its_state_and_reopens_from_the_header() {
    let mut h = harness();
    h.state_mut().run("review.newComment", json!({"cell": "B2", "text": "Settled.", "author": "Cella User"})).unwrap();
    h.state_mut().run("review.resolveComment", json!({"cell": "B2", "resolved": true})).unwrap();
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(3);
    assert!(h.get_all_by_label("Resolved").any(|node| node.rect().center().x > grid_right(&h)), "the resolved state is shown");
    let field = pane_role_rect(&h, Role::TextInput, "Reply…");
    assert!(pane_rect(&h, "Reopen").bottom() <= field.top(), "Reopen is in the item's header, apart from the reply row");
    click_in_pane(&mut h, "Reopen");
    assert!(comment_at(&h, "B2").is_some_and(|c| !c.resolved), "Reopen clears the resolved state");
    assert!(h.query_all_by_label("Resolved").next().is_none(), "the resolved state is gone");
}

#[test]
fn reply_drafts_stay_on_their_sheet_and_die_with_their_comment() {
    let mut h = harness();
    h.state_mut().run("home.insertSheet", json!({"name": "Other"})).unwrap();
    h.state_mut().run("review.newComment", json!({"sheet": "Sheet1", "cell": "B2", "text": "First sheet", "author": "Cella User"})).unwrap();
    h.state_mut().run("review.newComment", json!({"sheet": "Other", "cell": "B2", "text": "Other sheet", "author": "Cella User"})).unwrap();
    h.state_mut().run("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(3);
    click_role_in_pane(&mut h, Role::TextInput, "Reply…");
    h.input_mut().events.push(Event::Text("not sent yet".into()));
    h.run_steps(2);
    assert_eq!(reply_value(&h), "not sent yet");
    // The same address on another sheet is another comment and starts with an empty field.
    h.state_mut().run("sheet.activate", json!({"sheet": "Other"})).unwrap();
    h.run_steps(3);
    assert_eq!(reply_value(&h), "", "a draft does not follow its address to another sheet");
    // Coming back finds the draft still attached to the comment it was typed on.
    h.state_mut().run("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
    h.run_steps(3);
    assert_eq!(reply_value(&h), "not sent yet");
    // Deleting the comment discards its unsent draft; a new comment in the cell starts clean.
    click_in_pane(&mut h, "Delete");
    h.run_steps(2);
    assert!(comment_at(&h, "B2").is_none(), "Delete removes the comment");
    assert!(h.query_by_label("There are no comments on this sheet.").is_some(), "the pane falls back to its empty state");
    h.state_mut().run("review.newComment", json!({"cell": "B2", "text": "Replacement", "author": "Cella User"})).unwrap();
    h.run_steps(3);
    assert_eq!(reply_value(&h), "", "a deleted comment's draft is not handed to the next comment in the cell");
}

#[test]
fn the_empty_pane_opens_the_real_new_comment_dialog_for_the_active_cell() {
    let mut h = harness();
    h.state_mut().run("selection.set", json!({"range": "C3"})).unwrap();
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(3);
    assert!(h.query_by_label("There are no comments on this sheet.").is_some(), "the empty state says why the list is empty");
    click_in_pane(&mut h, "New Comment…");
    let dialog = h.state().dialog.as_ref().expect("the existing New Comment dialog opens");
    assert_eq!(dialog.name, "comment");
    assert_eq!(dialog.title, "New Comment");
    assert_eq!(dialog.command, Some("review.newComment"));
    assert_eq!(active_cell(&h), "C3", "the dialog applies to the active cell, which did not move");
}

#[test]
fn closing_the_pane_discards_an_unsent_reply() {
    let mut h = harness();
    h.state_mut().run("review.newComment", json!({"cell": "B2", "text": "Check the East figure.", "author": "Cella User"})).unwrap();
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(3);
    click_role_in_pane(&mut h, Role::TextInput, "Reply…");
    h.input_mut().events.push(Event::Text("unsent".into()));
    h.run_steps(2);
    assert_eq!(reply_value(&h), "unsent");
    close_comments_pane(&mut h);
    assert!(!h.state().session.comments_pane, "the pane closed");
    // Reopen the same comment at once: the closing frame must not have written the draft back.
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(3);
    assert_eq!(reply_value(&h), "", "closing the pane discards its unsent reply draft");
    assert!(comment_at(&h, "B2").is_some_and(|c| c.replies.is_empty()), "closing the pane sent nothing");
}

#[test]
fn a_closed_pane_does_not_hand_a_draft_to_a_new_comment_in_the_same_cell() {
    let mut h = harness();
    h.state_mut().run("review.newComment", json!({"cell": "B2", "text": "Old note", "author": "Cella User"})).unwrap();
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(3);
    click_role_in_pane(&mut h, Role::TextInput, "Reply…");
    h.input_mut().events.push(Event::Text("stale".into()));
    h.run_steps(2);
    // Close through the command the ribbon uses, not the Close button.
    h.state_mut().run("review.showComments", json!({"on": false})).unwrap();
    h.run_steps(3);
    assert!(!h.state().session.comments_pane, "the command closes the pane");
    // While the pane is closed the old comment goes and another one takes its cell.
    h.state_mut().run("review.deleteComment", json!({"cell": "B2"})).unwrap();
    h.state_mut().run("review.newComment", json!({"cell": "B2", "text": "New note", "author": "Cella User"})).unwrap();
    h.state_mut().run("review.showComments", json!({"on": true})).unwrap();
    h.run_steps(3);
    assert_eq!(reply_value(&h), "", "a new comment in the same cell starts with an empty reply field");
}
