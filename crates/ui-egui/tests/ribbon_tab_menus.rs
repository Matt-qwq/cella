//! The ribbon tabs' dropdowns, row by row.
//!
//! Every dropdown in these tabs draws its rows with the shared menu renderer (`widgets.rs`), so a
//! ribbon menu and a right-click menu are the same rows: `MENU_ROW_HEIGHT` tall, touching, each
//! row named for assistive technology, each row answering to its own letter. Each test opens the
//! menus of one tab, measures the rows against a right-click menu's own rows, and types every
//! row's letter to see it run. A cell that carries a label is wider than the 25 px an icon alone
//! takes, which is what the second half of each test checks.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use cella_ui_egui::i18n::Language;
use cella_ui_egui::widgets::{MENU_ROW_HEIGHT, menu_letters};
use egui::{Event, Key, Modifiers, Rect};
use egui_kittest::kittest::Queryable;
use serde_json::json;

type Harness = egui_kittest::Harness<'static, SheetApp>;

/// An icon-only band cell is this wide (band.rs); a caret adds 11 px.
const BARE_ICON: f32 = 25.0;
const BARE_ICON_CARET: f32 = 36.0;

fn harness_with(tab: &str, session: Session, setup: impl FnOnce(&mut SheetApp)) -> Harness {
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1800.0, 1125.0)).build_ui_state(
        |ui, app: &mut SheetApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        {
            let mut app = SheetApp::new(session, Default::default());
            app.ui.ribbon_tab = tab.to_string();
            setup(&mut app);
            app
        },
    );
    h.ctx.set_fonts(cella_ui_egui::theme::font_definitions());
    h.run_steps(4);
    h
}

fn harness(tab: &str) -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    harness_with(tab, session, |_| {})
}

fn key(h: &mut Harness, k: Key, m: Modifiers) {
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
    h.input_mut().events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
    h.run_steps(2);
}

fn type_letter(h: &mut Harness, c: char) {
    h.input_mut().events.push(Event::Text(c.to_string()));
    h.run_steps(2);
}

/// The height of a right-click menu's row `label`: the reference every dropdown row is measured
/// against. The cell menu has a "Cut"; a chart's object menu has a "Delete".
fn context_row_height(h: &mut Harness, label: &str) -> f32 {
    key(h, Key::F10, Modifiers::SHIFT);
    let height = h.get_by_label(label).rect().height();
    key(h, Key::Escape, Modifiers::NONE);
    height
}

/// Click the `nth` control named `label` (a split button's caret half is its second node) and
/// return where it is, so the rows it opened can be told from the band's own cells.
fn open(h: &mut Harness, label: &str, nth: usize) -> Rect {
    let node = h.query_all_by_label(label).nth(nth).unwrap_or_else(|| panic!("{label}: no such control"));
    let rect = node.rect();
    node.click();
    h.run_steps(3);
    rect
}

/// The menu row named `label`: the lowest node of that name below the control that opened the
/// menu. The band can hold a cell of the same name — Insert's "Text Box" is both a cell and the
/// last row of the Shapes menu — and the menu is always the lower of the two.
fn row_rect(h: &Harness, control: Rect, label: &str) -> Rect {
    // A label can also name something elsewhere in the window: take the row of the shared height
    // that sits closest under the control, which is the menu's.
    let row = h
        .query_all_by_label(label)
        .map(|n| n.rect())
        .filter(|r| r.top() > control.bottom() && (r.height() - MENU_ROW_HEIGHT).abs() < 0.5)
        .min_by(|a, b| a.top().total_cmp(&b.top()));
    row.unwrap_or_else(|| panic!("{label}: no menu row below the control"))
}

/// Every row of the open menu, in order: `(English label, what it runs)`, with `("-", "")` for a
/// separator. Each is named, is a row of the shared height, sits in the menu's one column, and
/// touches the row above it.
fn assert_rows(h: &Harness, control: Rect, rows: &[(&str, &str)], reference: f32, menu: &str) {
    let mut column: Option<(f32, f32)> = None;
    let mut above: Option<(f32, bool)> = None;
    for (label, _) in rows {
        if *label == "-" {
            if let Some(above) = &mut above {
                above.1 = true;
            }
            continue;
        }
        let rect = row_rect(h, control, label);
        assert_eq!(rect.height(), reference, "{menu} > {label}: not a row of the shared menu renderer");
        match column {
            None => column = Some((rect.left(), rect.width())),
            Some((left, width)) => {
                assert_eq!((rect.left(), rect.width()), (left, width), "{menu} > {label}: the rows are not one column");
            }
        }
        if let Some((top, separated)) = above {
            let step = if separated { 2.0 } else { 1.0 } * MENU_ROW_HEIGHT;
            assert_eq!(rect.top() - top, step, "{menu} > {label}: the rows must touch");
        }
        above = Some((rect.top(), false));
    }
}

/// Whether the row that runs `id` ran: an open dialog of that name for a `dialog:` id; otherwise
/// the engine's journal grew, or the app answered (a message box, for a command that wants more
/// than the menu gives it), or the menu closed. The popup closes only when a row was chosen, so a
/// letter that matched nothing would leave `witness` — a row name nothing else on screen carries
/// — where it was. A query or a no-undo command leaves no journal entry, which is why the closed
/// menu counts.
fn ran(h: &Harness, id: &str, journal: usize, witness: Option<&str>) -> bool {
    if let Some(name) = id.strip_prefix("dialog:") {
        return h.state().dialog.as_ref().is_some_and(|d| d.name() == name);
    }
    h.state().session.journal.len() > journal || h.state().message.is_some() || witness.is_some_and(|w| h.query_by_label(w).is_none())
}

/// Open the menu on `control` in `tab` and check every row of it, then type every row's letter.
fn check_menu(tab: &str, control: &str, nth: usize, rows: &[(&str, &str)]) {
    let menu = format!("{tab} > {control}");
    let mut h = harness(tab);
    let reference = context_row_height(&mut h, "Cut");
    assert_eq!(reference, MENU_ROW_HEIGHT, "the cell menu's rows are the reference");
    let at = open(&mut h, control, nth);
    assert_rows(&h, at, rows, reference, &menu);
    drop(h);

    // Every letter that exists runs its row, and the grid behind never sees the key.
    let keys: Vec<&str> = rows.iter().map(|(label, _)| *label).collect();
    for (i, letter) in menu_letters(&keys).into_iter().enumerate() {
        let Some(c) = letter else { continue };
        let mut h = harness(tab);
        open(&mut h, control, nth);
        let witness = keys.iter().copied().find(|label| *label != "-" && h.query_all_by_label(label).count() == 1);
        let journal = h.state().session.journal.len();
        type_letter(&mut h, c);
        assert!(ran(&h, rows[i].1, journal, witness), "{menu} > {}: '{c}' did not run {}", rows[i].0, rows[i].1);
        assert!(h.state().editor.is_none(), "{menu} > {}: '{c}' reached the grid", rows[i].0);
    }
}

/// A labelled band cell is wider than the icon alone: its label is painted beside the glyph.
fn assert_labelled(tab: &str, tips: &[(&str, f32)]) {
    let h = harness(tab);
    for (tip, bare) in tips {
        let w = h.get_by_label(tip).rect().width();
        assert!(w > bare + 20.0, "{tab} > {tip}: {w} px wide, which is still a bare icon");
    }
}

#[test]
fn insert_menus_draw_the_shared_rows() {
    let tab = "Insert";
    check_menu(tab, "Pictures", 0, &[("Place in Cell", "dialog:insertPicture"), ("Place over Cells", "dialog:insertPicture")]);
    check_menu(
        tab,
        "Shapes",
        0,
        &[
            ("Rectangle", "insert.shape"),
            ("Rounded Rectangle", "insert.shape"),
            ("Oval", "insert.shape"),
            ("Triangle", "insert.shape"),
            ("Line", "insert.shape"),
            ("Arrow", "insert.shape"),
            ("Text Box", "insert.shape"),
        ],
    );
    check_menu(
        tab,
        "Column or Bar",
        0,
        &[
            ("Clustered Column", "insert.chart"),
            ("Stacked Column", "insert.chart"),
            ("100% Stacked Column", "insert.chart"),
            ("Clustered Bar", "insert.chart"),
            ("Stacked Bar", "insert.chart"),
        ],
    );
    check_menu(tab, "Sparklines", 0, &[("Line", "dialog:sparkline"), ("Column", "dialog:sparkline"), ("Win/Loss", "dialog:sparkline")]);
}

#[test]
fn insert_chart_families_are_labelled() {
    assert_labelled(
        "Insert",
        &[
            ("Column or Bar", BARE_ICON_CARET),
            ("Line or Area", BARE_ICON_CARET),
            ("Pie or Doughnut", BARE_ICON_CARET),
            ("Scatter or Bubble", BARE_ICON_CARET),
            ("Statistic", BARE_ICON_CARET),
            ("Hierarchy & more", BARE_ICON_CARET),
        ],
    );
}

#[test]
fn formulas_menus_draw_the_shared_rows() {
    let tab = "Formulas";
    check_menu(
        tab,
        "Calculation Options",
        0,
        &[
            ("Automatic", "formulas.calculationOptions"),
            ("Automatic Except for Data Tables", "formulas.calculationOptions"),
            ("Manual", "formulas.calculationOptions"),
        ],
    );

    // The function lists: the catalog's own functions of one category, each named as a row and
    // each answering to its letter (the first unused letter of its name).
    let mut h = harness(tab);
    let reference = context_row_height(&mut h, "Cut");
    let at = open(&mut h, "Financial", 0);
    let functions: Vec<String> = cella_engine::cmd::formulas::function_list()
        .iter()
        .filter(|f| f["category"].as_str() == Some("Financial"))
        .filter_map(|f| f["name"].as_str().map(str::to_string))
        .collect();
    assert!(functions.len() > 20, "the Financial category is the catalog's, not a hand-written list");
    let rows: Vec<(&str, &str)> = functions.iter().map(|n| (n.as_str(), "formulas.insertFunction")).collect();
    assert_rows(&h, at, &rows, reference, "Formulas > Financial");
    drop(h);
    let keys: Vec<&str> = functions.iter().map(String::as_str).collect();
    for (i, letter) in menu_letters(&keys).into_iter().enumerate().take(8) {
        let Some(c) = letter else { continue };
        let mut h = harness(tab);
        open(&mut h, "Financial", 0);
        type_letter(&mut h, c);
        let inserted = h
            .state()
            .session
            .journal
            .iter()
            .any(|(id, p)| id == "formulas.insertFunction" && p.get("name").and_then(|n| n.as_str()) == Some(functions[i].as_str()));
        assert!(inserted, "Financial > {}: '{c}' did not insert the function", functions[i]);
    }

    // Use in Formula: the workbook's defined names.
    let named = || {
        let mut session = Session::new();
        session.new_workbook();
        session.execute("formulas.defineName", json!({"name": "Sales", "refersTo": "=Sheet1!$A$1"})).unwrap();
        harness_with(tab, session, |_| {})
    };
    let mut h = named();
    let reference = context_row_height(&mut h, "Cut");
    let at = open(&mut h, "Use in Formula", 0);
    assert_rows(&h, at, &[("Sales", "formulas.useInFormula")], reference, "Formulas > Use in Formula");
    drop(h);
    let mut h = named();
    open(&mut h, "Use in Formula", 0);
    type_letter(&mut h, 's');
    assert_eq!(h.state().editor.as_ref().map(|e| e.text.as_str()), Some("=Sales"), "Use in Formula > Sales: 's' did not write the name");
}

#[test]
fn formulas_auditing_calculation_and_names_are_labelled() {
    assert_labelled(
        "Formulas",
        &[
            ("Trace Precedents", BARE_ICON),
            ("Trace Dependents", BARE_ICON),
            ("Remove Arrows", BARE_ICON),
            ("Error Checking", BARE_ICON),
            ("Watch Window", BARE_ICON),
            ("Calculate Now (F9)", BARE_ICON),
            ("Calculate Sheet (Shift+F9)", BARE_ICON),
            ("Create from Selection", BARE_ICON),
        ],
    );
}

#[test]
fn view_window_and_review_are_labelled() {
    // The three window commands keep their sentence tips, so they are named by those.
    assert_labelled(
        "View",
        &[
            ("Hide this window; the document stays open", BARE_ICON),
            ("Show a hidden window again", BARE_ICON),
            ("Close this window (its document closes with the last one)", BARE_ICON),
        ],
    );
    assert_labelled(
        "Review",
        &[("Check Accessibility", BARE_ICON), ("Delete Comment", BARE_ICON), ("Previous Comment", BARE_ICON), ("Next Comment", BARE_ICON)],
    );
}

/// A workbook with the active cell in a table, so the Table Design tab is on the band.
fn table_harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("insert.table", json!({"range": "A1:B3", "header": true})).unwrap();
    session.execute("selection.set", json!({"range": "A1"})).unwrap();
    harness_with("Table Design", session, |_| {})
}

#[test]
fn table_design_is_labelled() {
    let h = table_harness();
    for tip in ["Remove Duplicates", "Insert Slicer"] {
        let w = h.get_by_label(tip).rect().width();
        assert!(w > BARE_ICON + 20.0, "Table Design > {tip}: {w} px wide, which is still a bare icon");
    }
}

#[test]
fn page_layout_theme_names_follow_the_language_but_serialize_in_english_ribbon1226() {
    // The seven built-in theme names are display text: in Chinese the menu reads the
    // translations, but the command still carries the serialized English name, so a
    // workbook saved from a Chinese menu keeps `theme.name = "Ocean"`.
    let mut session = Session::new();
    session.new_workbook();
    let mut h = harness_with("Page Layout", session, |app| app.ui.language = Language::Zh);
    let at = open(&mut h, "主题", 0);
    let ocean_row = row_rect(&h, at, "海洋");
    for shown in ["工艺", "板岩", "草甸", "余烬", "兰花", "石墨"] {
        let _ = row_rect(&h, at, shown);
    }
    let node = h.query_all_by_label("海洋").find(|n| (n.rect().top() - ocean_row.top()).abs() < 0.5).expect("the Ocean row is a clickable node");
    node.click();
    h.run_steps(3);
    let applied = h.state().session.journal.iter().rev().find(|(id, _)| id == "pageLayout.theme").expect("choosing the row ran pageLayout.theme");
    assert_eq!(applied.1.get("name").and_then(|n| n.as_str()), Some("Ocean"), "the serialized theme name stays English");
}

#[test]
fn data_pivot_group_is_two_labelled_aligned_rows_ribbon1226() {
    // The Data tab's report group used to be one tall PivotTable cell over three bare
    // icons in the bottom row only: no words, and nothing in the top row to align with.
    // All four now carry their verb and sit in two pair columns inside the same band
    // height, so both rows share edges the way the Data tools group does.
    let h = harness("Data");
    for tip in ["PivotTable", "Queries & Connections", "Refresh All", "Edit Links"] {
        let w = h.get_by_label(tip).rect().width();
        assert!(w > BARE_ICON + 20.0, "Data > {tip}: {w} px wide, which is still a bare icon");
    }
    let pivot = h.get_by_label("PivotTable").rect();
    let refresh = h.get_by_label("Refresh All").rect();
    let queries = h.get_by_label("Queries & Connections").rect();
    let links = h.get_by_label("Edit Links").rect();
    assert_eq!(pivot.top(), refresh.top(), "the top row is level");
    assert_eq!(queries.top(), links.top(), "the bottom row is level");
    assert!(queries.top() > pivot.bottom() - 0.5, "the second row sits under the first, inside the band");
    assert_eq!((pivot.left(), pivot.width()), (queries.left(), queries.width()), "the first column shares one edge");
    assert_eq!((refresh.left(), refresh.width()), (links.left(), links.width()), "the second column shares one edge");
}

#[test]
fn page_layout_menus_draw_the_shared_rows() {
    let tab = "Page Layout";
    check_menu(
        tab,
        "Themes",
        0,
        &[
            ("Craft", "pageLayout.theme"),
            ("Slate", "pageLayout.theme"),
            ("Meadow", "pageLayout.theme"),
            ("Ember", "pageLayout.theme"),
            ("Ocean", "pageLayout.theme"),
            ("Orchid", "pageLayout.theme"),
            ("Graphite", "pageLayout.theme"),
        ],
    );
    check_menu(
        tab,
        "Margins",
        0,
        &[
            ("Normal", "pageLayout.margins"),
            ("Wide", "pageLayout.margins"),
            ("Narrow", "pageLayout.margins"),
            ("Custom Margins…", "dialog:pageSetup"),
        ],
    );
    check_menu(tab, "Orientation", 0, &[("Portrait", "pageLayout.orientation"), ("Landscape", "pageLayout.orientation")]);
    check_menu(
        tab,
        "Paper Size",
        0,
        &[
            ("Letter", "pageLayout.size"),
            ("Legal", "pageLayout.size"),
            ("Tabloid", "pageLayout.size"),
            ("Executive", "pageLayout.size"),
            ("A3", "pageLayout.size"),
            ("A4", "pageLayout.size"),
            ("A5", "pageLayout.size"),
            ("A6", "pageLayout.size"),
            ("B4", "pageLayout.size"),
            ("B5", "pageLayout.size"),
            ("B6", "pageLayout.size"),
            ("Japanese Postcard", "pageLayout.size"),
            ("Japanese Double Postcard", "pageLayout.size"),
            ("Japanese Envelope #3", "pageLayout.size"),
            ("Japanese Envelope #4", "pageLayout.size"),
            ("Japanese Envelope Kaku #2", "pageLayout.size"),
            ("Japanese Envelope Kaku #3", "pageLayout.size"),
            ("B4 (ISO)", "pageLayout.size"),
            ("B5 (ISO)", "pageLayout.size"),
            ("B6 (ISO)", "pageLayout.size"),
        ],
    );
    check_menu(tab, "Print Area", 0, &[("Set Print Area", "pageLayout.printArea"), ("Clear Print Area", "pageLayout.printArea")]);
    check_menu(
        tab,
        "Page Breaks",
        0,
        &[("Insert Page Break", "pageLayout.breaks"), ("Remove Page Break", "pageLayout.breaks"), ("Reset All Page Breaks", "pageLayout.breaks")],
    );
}

#[test]
fn data_menus_draw_the_shared_rows() {
    let tab = "Data";
    // The caret half of each split button is its second node.
    check_menu(tab, "Sort", 1, &[("Sort A to Z", "data.sortAscending"), ("Sort Z to A", "data.sortDescending"), ("Custom Sort…", "dialog:sort")]);
    check_menu(
        tab,
        "Validation",
        1,
        &[
            ("Data Validation…", "dialog:dataValidation"),
            ("Dropdown List…", "data.dropdownList"),
            ("Circle Invalid Data", "data.circleInvalid"),
            ("Clear Validation", "data.validation"),
        ],
    );
    check_menu(
        tab,
        "What-If",
        0,
        &[("Goal Seek…", "dialog:goalSeek"), ("Scenario Manager…", "data.scenarioManager"), ("Data Table…", "data.dataTable")],
    );
}

#[test]
fn view_menus_draw_the_shared_rows() {
    let tab = "View";
    check_menu(
        tab,
        "Freeze Panes",
        0,
        &[
            ("Freeze Panes", "view.freezePanes"),
            ("Freeze Top Row", "view.freezeTopRow"),
            ("Freeze First Column", "view.freezeFirstColumn"),
            ("Unfreeze Panes", "view.unfreezePanes"),
        ],
    );

    // Switch Windows: two windows on one workbook, the current one ticked.
    let with_windows = || {
        let mut session = Session::new();
        session.new_workbook();
        let mut h = harness_with(tab, session, |_| {});
        h.state_mut().run("view.newWindow", json!({})).unwrap();
        h.run_steps(2);
        h
    };
    let mut h = with_windows();
    let reference = context_row_height(&mut h, "Cut");
    let at = open(&mut h, "Switch Windows", 0);
    let names: Vec<String> = {
        let app = h.state();
        app.session.windows().iter().filter(|(_, w)| !w.hidden).map(|(_, w)| app.window_label(w.id)).collect()
    };
    assert_eq!(names.len(), 2, "the second window is open: {names:?}");
    let rows: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "window.activate")).collect();
    assert_rows(&h, at, &rows, reference, "View > Switch Windows");
    drop(h);
    let keys: Vec<&str> = names.iter().map(String::as_str).collect();
    for (i, letter) in menu_letters(&keys).into_iter().enumerate() {
        let Some(c) = letter else { continue };
        let mut h = with_windows();
        open(&mut h, "Switch Windows", 0);
        type_letter(&mut h, c);
        let activated =
            h.state().session.journal.iter().any(|(id, p)| id == "window.activate" && p.get("index").and_then(|n| n.as_u64()) == Some(i as u64));
        assert!(activated, "Switch Windows > {}: '{c}' did not activate the window", names[i]);
    }
}

#[test]
fn draw_menus_draw_the_shared_rows() {
    // The caret half of the Pen split button is its second node.
    check_menu("Draw", "Pen", 1, &[("Pen Blue", "draw.pen"), ("Pen Black", "draw.pen"), ("Pen Red", "draw.pen"), ("Highlighter", "draw.pen")]);
}

#[test]
fn the_pens_are_named_in_the_interface_language() {
    // The pens' translations are keyed with a line break ("Pen\nBlue" => "笔\n蓝色"), which a
    // one-line row cannot show: the Chinese menu says 笔 蓝色, not the English "Pen Blue".
    let mut session = Session::new();
    session.new_workbook();
    let mut h = harness_with("Draw", session, |app| app.ui.language = Language::Zh);
    open(&mut h, "笔", 1);
    for name in ["笔 蓝色", "笔 黑色", "笔 红色", "荧光笔"] {
        assert!(h.query_by_label(name).is_some(), "the pen menu has no row named {name}");
    }
}

#[test]
fn review_menus_draw_the_shared_rows() {
    check_menu(
        "Review",
        "Notes",
        0,
        &[
            // A note is the comment dialog opened unthreaded, which is named "note".
            ("New Note", "dialog:note"),
            ("Show/Hide Note", "review.showNote"),
            ("Show All Notes", "review.showAllNotes"),
            ("-", ""),
            ("Convert to Comments", "review.convertToComments"),
        ],
    );
}

/// A workbook with one chart, selected, so the Chart Design tab is on the band.
fn chart_harness() -> Harness {
    let mut session = Session::new();
    session.new_workbook();
    session.execute("insert.chart", json!({"type": "column", "subtype": ""})).unwrap();
    let mut h = harness_with("Chart Design", session, |app| {
        app.selected_chart = app.session.active().and_then(|d| d.wb.active()).and_then(|sh| sh.charts.iter().map(|c| c.id).max());
    });
    h.run_steps(2);
    h
}

#[test]
fn chart_design_menus_draw_the_shared_rows() {
    const TYPES: &[(&str, &str)] = &[
        ("Clustered Column", "chart.set"),
        ("Stacked Column", "chart.set"),
        ("Bar", "chart.set"),
        ("Line", "chart.set"),
        ("Area", "chart.set"),
        ("Pie", "chart.set"),
        ("Doughnut", "chart.set"),
        ("Scatter", "chart.set"),
        ("Radar", "chart.set"),
        ("Waterfall", "chart.set"),
        ("Funnel", "chart.set"),
        ("Treemap", "chart.set"),
    ];
    const ELEMENTS: &[(&str, &str)] = &[
        ("Legend: Bottom", "chart.set"),
        ("Legend: Right", "chart.set"),
        ("Legend: Top", "chart.set"),
        ("Legend: None", "chart.set"),
        ("-", ""),
        ("Data Labels: Show", "chart.set"),
        ("Data Labels: None", "chart.set"),
        ("Gridlines: Show", "chart.set"),
        ("Gridlines: None", "chart.set"),
    ];

    let mut h = chart_harness();
    let at = open(&mut h, "Change Chart Type", 0);
    assert_rows(&h, at, TYPES, MENU_ROW_HEIGHT, "Chart Design > Change Chart Type");
    drop(h);
    let mut h = chart_harness();
    let at = open(&mut h, "Add Chart Element", 0);
    assert_rows(&h, at, ELEMENTS, MENU_ROW_HEIGHT, "Chart Design > Add Chart Element");
    drop(h);
    // With a chart selected, Shift+F10 opens the object's menu, whose first row is "Delete".
    // Measured last: closing that menu drops the chart's selection, and the tab goes with it.
    let mut h = chart_harness();
    assert_eq!(context_row_height(&mut h, "Delete"), MENU_ROW_HEIGHT, "the object menu's rows are the reference");
    drop(h);

    let keys: Vec<&str> = TYPES.iter().map(|(label, _)| *label).collect();
    for (i, letter) in menu_letters(&keys).into_iter().enumerate() {
        let Some(c) = letter else { continue };
        let mut h = chart_harness();
        open(&mut h, "Change Chart Type", 0);
        type_letter(&mut h, c);
        assert!(ran(&h, "chart.set", 0, None), "Chart Design > Change Chart Type > {}: '{c}' did not run chart.set", TYPES[i].0);
    }
}

#[test]
fn chart_design_is_labelled() {
    let h = chart_harness();
    for tip in [
        "Switch Row/Column",
        "Select Data",
        "Edit chart title",
        "Format Chart pane",
        "Move Chart",
        "Save as Template",
        "Apply Chart Template",
        "Delete chart",
    ] {
        let w = h.get_by_label(tip).rect().width();
        assert!(w > BARE_ICON + 20.0, "Chart Design > {tip}: {w} px wide, which is still a bare icon");
    }
}
