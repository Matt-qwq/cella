//! Automate > Agent Control reads Chinese and says what it is: where an agent connects, not a chat
//! box. Cella has no in-app assistant on purpose (decision 11-14).

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use cella_ui_egui::i18n::Language;
use egui_kittest::kittest::Queryable as _;

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// "listening" gives the app a control-channel receiver, which is what the desktop app holds once
/// --control started the server. Nothing is read from it; the dialog only asks whether it exists.
fn harness(language: Language, listening: bool) -> Harness {
    let keep = std::sync::mpsc::channel();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        {
            let mut session = Session::new();
            session.new_workbook();
            let mut app = SheetApp::new(session, Default::default());
            app.ui.language = language;
            app.control_port = Some(7979);
            if listening {
                app.control_rx = Some(keep.1);
            }
            app.open_dialog("agents", serde_json::json!({}));
            app
        },
    );
    h.run_steps(4);
    h
}

#[test]
fn the_agent_dialog_says_where_to_connect_and_what_to_send() {
    let h = harness(Language::En, true);
    for label in [
        "Listening on 127.0.0.1:7979.",
        "MCP (this window)",
        "cella-cli mcp --connect 7979",
        "MCP (headless)",
        "CLI, one command",
        "A control-channel request and its answer:",
    ] {
        assert!(h.query_by_label(label).is_some(), "the dialog should show {label}");
    }
}

#[test]
fn a_window_without_a_control_channel_says_how_to_start_one() {
    let h = harness(Language::En, false);
    assert!(h.query_by_label("Not listening. Start Cella with --control 7979 to let agents in.").is_some(), "the hint");
}

#[test]
fn the_agent_dialog_speaks_chinese() {
    let h = harness(Language::Zh, true);
    for label in ["正在 127.0.0.1:7979 上监听。", "MCP（本窗口）", "MCP（无窗口）", "CLI，单条命令", "一条控制通道请求及其应答："]
    {
        assert!(h.query_by_label(label).is_some(), "the agent dialog should show {label}");
    }
    // The dialog's five copy buttons read Chinese. The ribbon's Copy button is named from its
    // tooltip now, so it is in the tree too and also reads 复制: count the dialog's own.
    assert_eq!(h.query_all_by_label("复制").count(), 6, "the dialog's copy buttons and the ribbon's Copy read Chinese");
}

#[test]
fn the_agent_dialog_wraps_long_commands_on_a_narrow_window_ribbon1226() {
    // At 430 px wide the dialog itself must shrink (its frame used to stay 520 px), and
    // the long command lines must wrap onto several lines inside it instead of being
    // truncated behind a hover tooltip: the full text has to be readable where it sits.
    let keep = std::sync::mpsc::channel();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(430.0, 900.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        {
            let mut session = Session::new();
            session.new_workbook();
            let mut app = SheetApp::new(session, Default::default());
            app.control_port = Some(7979);
            app.control_rx = Some(keep.1);
            app.open_dialog("agents", serde_json::json!({}));
            app
        },
    );
    h.run_steps(4);
    for line in [
        "cella-cli run --in book.xlsx --cmd 'home.bold={\"range\":\"A1:C1\"}' --out book.xlsx",
        "{\"id\":1,\"method\":\"engine.execute\",\"params\":{\"command\":\"cell.set\",\"params\":{\"cell\":\"B2\",\"input\":\"=SUM(A1:A9)\"}}}}",
    ] {
        let rect = h.query_by_label(line).unwrap_or_else(|| panic!("the dialog should show {line}")).rect();
        assert!(rect.height() > 20.0, "{line}: one truncated line tall, not wrapped: {rect:?}");
        assert!(rect.right() <= 430.0, "{line}: runs past the narrow window: {rect:?}");
    }
}
