use cella_core::{CellRef, Value};
use serde_json::json;

use crate::Session;

fn s() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s
}

fn v(s: &Session, a: &str) -> Value {
    s.doc().unwrap().wb.active().unwrap().value(CellRef::parse(a).unwrap())
}

/// A new workbook's Normal style is the default font from the preferences: File ▸ Options' "when
/// creating new workbooks", which the desktop app sets from its language (等线 on a Chinese
/// install, as Excel's own Chinese default does).
#[test]
fn a_stale_fold_does_not_skip_a_formula_the_same_pass_computed() {
    // The 200-command soak's seed 134, shrunk to fourteen steps. `edit.autoFill` writes formulas
    // whose values the pass computes; the settled fold read the *store* for the column, which still
    // held the value from before the pass, so `F1048576 =SUM(F1:F1048575)` answered 652.75 while
    // `F16` had become `#DIV/0!`. A fold may only run when the range holds no cell the pass
    // evaluates (see `PassHost::settled_in`).
    let mut s = Session::new();
    s.new_workbook();
    s.run("file.new", json!({"sample": "grades"})).unwrap();
    for (id, p) in [
        ("home.deleteColumns", json!({"cols":"A:A"})),
        ("home.insertSheet", json!({"before":0,"name":"Sheet9"})),
        ("sheet.activate", json!({"sheet":1})),
        ("home.insertColumns", json!({"cols":"A:A"})),
        ("formulas.autoSum", json!({"range":"D:F"})),
        ("cell.set", json!({"cell":"A16","input":"=G18:I20"})),
        ("home.deleteRows", json!({"rows":"20:21"})),
        ("edit.clearComments", json!({"range":"E1"})),
        ("cell.set", json!({"cell":"F45","input":"FALSE"})),
        ("edit.autoFill", json!({"mode":"alternate","source":"G18:I19","target":"G18:J21"})),
        ("sheet.move", json!({"copy":true,"sheet":"Sheet9","to":2})),
        ("edit.undo", json!({"steps":3})),
        ("edit.undo", json!({"steps":3})),
        ("edit.autoFill", json!({"mode":"values","source":"F8:F15","target":"F8:G21"})),
    ] {
        s.execute(id, p).ok();
    }
    let d = s.doc().expect("a document");
    let sh = d.wb.sheet(1).expect("Grades");
    let at = CellRef::parse("F1048576").expect("a cell");
    assert_eq!(sh.cell(at).and_then(|c| c.formula.as_ref().and_then(|f| f.text_at(at))).as_deref(), Some("SUM(F1:F1048575)"));
    assert_eq!(sh.value(at), Value::Error(cella_core::CellError::Div0), "the sum carries the error a formula in its range just became");
}

#[test]
fn a_large_sum_reports_an_error_a_formula_just_became() {
    // A `SUM` over a big column folds the stored values; a formula cell the band cannot price
    // (a fresh #DIV/0!) was skipped and the fold answered 0 instead of the error (the
    // 200-command soak's seed 134).
    let mut s = Session::new();
    s.new_workbook();
    s.execute("cell.set", json!({"cell": "A15", "input": "5"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1048576", "input": "=SUM(A1:A1000000)"})).unwrap();
    assert_eq!(v(&s, "A1048576"), Value::Number(5.0));
    s.execute("cell.set", json!({"cell": "A15", "input": "=1/0"})).unwrap();
    assert_eq!(v(&s, "A1048576"), Value::Error(cella_core::CellError::Div0), "a whole-column SUM carries the error");
}

#[test]
fn a_large_sum_does_not_count_a_settled_cell_twice() {
    // The fold commits only a complete walk: a cell it cannot price falls back to the host walk
    // with the trial thrown away, so the cells before it are not added again (5 + 7, not 17).
    let mut s = Session::new();
    s.new_workbook();
    s.execute("cell.set", json!({"cell": "A1", "input": "=2+3"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1048576", "input": "=SUM(A1:A1000000)"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "=3+4"})).unwrap();
    assert_eq!(v(&s, "A1048576"), Value::Number(12.0));
    s.execute("cell.set", json!({"cell": "A3", "input": "=1+1"})).unwrap();
    assert_eq!(v(&s, "A1048576"), Value::Number(14.0));
}

#[test]
fn a_formula_only_a_dynamic_array_excel_can_write_keeps_its_text() {
    // The soak found `=XLOOKUP(F17,1:20,1:20)` coming back as `=@XLOOKUP(...)` after a save: the
    // legacy-intersection pass rewrote a formula whose function the 2007 format cannot even name.
    let mut s = Session::new();
    s.new_workbook();
    s.execute("range.setValues", json!({"range": "I13", "values": [["=XLOOKUP(F17,1:20,1:20)"]]})).unwrap();
    let (wb, _) = cella_xlsx::read_xlsx(&cella_xlsx::write_xlsx(&s.doc().unwrap().wb).unwrap()).unwrap();
    let at = cella_core::CellRef::parse("I13").unwrap();
    let text = wb.sheet(0).unwrap().cell(at).unwrap().formula.as_ref().unwrap().text_at(at).unwrap_or_default();
    assert_eq!(text, "XLOOKUP(F17,1:20,1:20)", "a dynamic-array-only formula must not gain an implicit intersection");
}

#[test]
fn a_new_workbook_uses_the_default_font_from_the_preferences() {
    let mut s = Session::new();
    s.new_workbook();
    let font = |s: &Session| s.doc().unwrap().wb.styles.get(cella_model::StyleId::DEFAULT).font.clone();
    assert_eq!((font(&s).name.as_str(), font(&s).size), ("Calibri", 11.0));
    s.prefs.default_font = "等线".into();
    s.prefs.default_font_size = 11.0;
    s.execute("file.new", json!({})).unwrap();
    assert_eq!((font(&s).name.as_str(), font(&s).size), ("等线", 11.0), "a new workbook takes the pref's Normal font");
    // A nonsense pref is ignored rather than written into the style.
    s.prefs.default_font = String::new();
    s.prefs.default_font_size = 0.0;
    s.execute("file.new", json!({})).unwrap();
    assert_eq!((font(&s).name.as_str(), font(&s).size), ("Calibri", 11.0));
}

#[test]
fn entering_empty_cells_preserves_whole_sheet_formatting() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "existing"})).unwrap();
    s.execute("selection.set", json!({"range": "A1:XFD1048576"})).unwrap();
    s.execute("home.alignCenter", json!({})).unwrap();
    let border = cella_model::BorderLine { style: cella_model::BorderStyle::Thin, color: cella_model::Color::Auto };
    s.execute("home.formatCells", json!({"style": {"borders": {"top": border, "bottom": border, "left": border, "right": border}}})).unwrap();
    let expected = {
        let d = s.doc().unwrap();
        d.wb.styles.get(d.wb.active().unwrap().style_id(CellRef::parse("B1").unwrap())).clone()
    };
    assert_eq!(expected.align.h, cella_model::HAlign::Center);
    for (cell, input) in [("A1", "edited"), ("B1", "new"), ("C1", "=1+2"), ("XFD1048576", "edge")] {
        s.execute("cell.set", json!({"cell": cell, "input": input})).unwrap();
        let d = s.doc().unwrap();
        assert_eq!(d.wb.styles.get(d.wb.active().unwrap().style_id(CellRef::parse(cell).unwrap())), &expected, "{cell}");
    }
    s.execute("range.setValues", json!({"range": "D1", "values": [["text", 7, true]]})).unwrap();
    for cell in ["D1", "E1", "F1"] {
        let d = s.doc().unwrap();
        assert_eq!(d.wb.styles.get(d.wb.active().unwrap().style_id(CellRef::parse(cell).unwrap())), &expected, "{cell}");
    }
    s.execute("edit.undo", json!({})).unwrap();
    assert!(v(&s, "D1").is_empty());
    s.execute("edit.redo", json!({})).unwrap();
    let d = s.doc().unwrap();
    assert_eq!(d.wb.styles.get(d.wb.active().unwrap().style_id(CellRef::parse("D1").unwrap())), &expected);
    assert_eq!(d.wb.active().unwrap().cells.len(), 7);
    let (reopened, _) = cella_xlsx::read_xlsx(&cella_xlsx::write_xlsx(&d.wb).unwrap()).unwrap();
    for cell in ["A1", "B1", "C1", "D1", "E1", "F1", "G1", "XFD1048576"] {
        assert_eq!(
            reopened.styles.get(reopened.active().unwrap().style_id(CellRef::parse(cell).unwrap())),
            &expected,
            "{cell} after XLSX round trip"
        );
    }
}

#[test]
fn pasted_currency_text_keeps_the_number_from_the_clipboard_html() {
    // #257: "Rp10,000.00" copied from Excel for the web / LibreOffice Calc pasted as text. Their
    // clipboard HTML records the number (x:num, sdval); paste keeps it and shows the same text.
    let mut s = s();
    let text = "Rp10,000.00\tRp2,500.50\tLabel\n";
    let html =
        r#"<table><tr><td x:num="10000">Rp10,000.00</td><td sdval="2500.5" sdnum="1033;0;x"><font>Rp2,500.50</font></td><td>Label</td></tr></table>"#;
    s.execute("edit.paste", json!({"at": "A1", "text": text, "html": html})).unwrap();
    assert_eq!(v(&s, "A1"), Value::number(10000.0));
    assert_eq!(v(&s, "B1"), Value::number(2500.5));
    assert_eq!(v(&s, "C1"), Value::text("Label"));
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    assert_eq!(crate::display::cell_text(&d.wb, sh, CellRef::parse("A1").unwrap()), "Rp10,000.00");
    assert_eq!(crate::display::cell_text(&d.wb, sh, CellRef::parse("B1").unwrap()), "Rp2,500.50");

    // HTML that doesn't show the same text (left over from another copy) changes nothing; without
    // HTML the text stays text, as typing it would in an en-US locale.
    let stale = r#"<table><tr><td x:num="7">Rp7.00</td></tr></table>"#;
    s.execute("edit.paste", json!({"at": "A3", "text": "Rp10,000.00", "html": stale})).unwrap();
    s.execute("edit.paste", json!({"at": "A4", "text": "Rp10,000.00"})).unwrap();
    assert_eq!(v(&s, "A3"), Value::text("Rp10,000.00"));
    assert_eq!(v(&s, "A4"), Value::text("Rp10,000.00"));
}

#[test]
fn pasting_html_with_huge_spans_reads_only_the_text_shape() {
    // #2171: a web page's clipboard HTML with enormous colspan/rowspan crashed paste (OOM). The
    // HTML is now read only as far as the tab-separated text reaches; its numbers still apply.
    let mut s = s();
    let row = "<tr><td colspan=16384 rowspan=1048576 x:num='5'>Rp5</td><td colspan=999999999999>x</td></tr>";
    let html = format!("<table>{}</table>", row.repeat(100_000));
    let r = s.execute("edit.paste", json!({"at": "B2", "text": "Rp5\tnext\nlast", "html": html})).unwrap();
    assert_eq!(r, json!({"rows": 2, "cols": 2}));
    assert_eq!(v(&s, "B2"), Value::number(5.0));
    assert_eq!(v(&s, "C2"), Value::text("next"));
    assert_eq!(v(&s, "B3"), Value::text("last"));
}

#[test]
fn editing_a_name_renames_it_in_formulas() {
    // Name Manager › Edit…: `oldName` edits the name in place; formulas that use it follow.
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "21"})).unwrap();
    s.execute("formulas.defineName", json!({"name": "Price", "refersTo": "=Sheet1!$A$1"})).unwrap();
    s.execute("formulas.defineName", json!({"name": "Other", "refersTo": "=1"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=Price*2"})).unwrap();
    let err = s.execute("formulas.defineName", json!({"name": "Other", "refersTo": "=Sheet1!$A$1", "oldName": "Price"}));
    assert!(err.is_err(), "renaming onto another existing name is refused");
    s.execute("formulas.defineName", json!({"name": "Cost", "refersTo": "=Sheet1!$A$1", "comment": "unit", "oldName": "Price"})).unwrap();
    let d = s.doc().unwrap();
    let names: Vec<&str> = d.wb.names.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["Other", "Cost"]);
    let b1 = d.wb.active().unwrap().cell(CellRef::parse("B1").unwrap()).and_then(|c| c.formula.clone()).unwrap();
    assert_eq!(b1.text_at(CellRef::parse("B1").unwrap()).as_deref(), Some("Cost*2"));
    assert_eq!(v(&s, "B1"), Value::number(42.0));
    assert!(s.execute("formulas.defineName", json!({"name": "X", "oldName": "Missing"})).is_err());
}

#[test]
fn chart_recommendations_follow_the_data_shape() {
    // #215: Recommended Charts lists chart types for the data; programmatic insert stays dialog-free.
    let mut s = s();
    let kinds = |s: &mut Session, range: &str| -> Vec<String> {
        let r = s.execute("insert.chartRecommendations", json!({"range": range})).unwrap();
        r.as_array().unwrap().iter().map(|x| format!("{}{}", x["type"].as_str().unwrap(), x["subtype"].as_str().unwrap())).collect()
    };
    s.execute("range.setValues", json!({"range": "A1", "values": [["Fruit", "Sales"], ["Apples", 5], ["Pears", 3], ["Plums", 2]]})).unwrap();
    assert_eq!(kinds(&mut s, "A1:B4"), ["column", "bar", "pie", "doughnut", "linemarkers"]);
    s.execute("range.setValues", json!({"range": "D1", "values": [[1, 2], [2, 4.5], [3, 5.5], [4, 9]]})).unwrap();
    assert_eq!(kinds(&mut s, "D1:E4").first().map(String::as_str), Some("scatter"), "two numeric columns: scatter first");
    s.execute("range.setValues", json!({"range": "G1", "values": [["Q", "North", "South"], ["Q1", 1, -2], ["Q2", 3, 4]]})).unwrap();
    let multi = kinds(&mut s, "G1:I3");
    assert_eq!(multi.first().map(String::as_str), Some("column"));
    assert!(!multi.iter().any(|k| k == "pie"), "several series: no pie");
    assert!(s.execute("insert.chartRecommendations", json!({"range": "K1:K3"})).is_err(), "no numbers, no chart");

    // Without a type the command inserts the first recommendation; with one, that type.
    s.execute("insert.recommendedCharts", json!({"range": "D1:E4"})).unwrap();
    s.execute("insert.recommendedCharts", json!({"range": "A1:B4", "type": "pie"})).unwrap();
    let d = s.doc().unwrap();
    let kinds: Vec<_> = d.wb.active().unwrap().charts.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [cella_model::ChartKind::Scatter, cella_model::ChartKind::Pie]);
    assert!(s.ui_requests.is_empty(), "programmatic calls never open the dialog");
}

#[test]
fn chart_uses_text_first_area_as_categories_for_later_areas() {
    let mut s = s();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [["Mes", "x", "y", "z", "Ventas"], ["Ene", 1, 1, 1, 10], ["Feb", 1, 1, 1, 20], ["Mar", 1, 1, 1, 30], ["Abr", 1, 1, 1, 40]]}),
    )
    .unwrap();

    s.execute("insert.chart", json!({"range": "A1:A5,E1:E5", "type": "pie", "at": "G2"})).unwrap();
    let multi = s.doc().unwrap().wb.active().unwrap().charts.last().unwrap().clone();
    assert_eq!(multi.series.len(), 1);
    assert_eq!(multi.series[0].name.as_deref(), Some("Sheet1!$E$1"));
    assert_eq!(multi.series[0].categories.as_deref(), Some("Sheet1!$A$2:$A$5"));
    assert_eq!(multi.series[0].values, "Sheet1!$E$2:$E$5");

    s.execute("insert.chart", json!({"range": "D1:E5", "type": "pie", "at": "G20"})).unwrap();
    let contiguous = s.doc().unwrap().wb.active().unwrap().charts.last().unwrap().clone();
    assert_eq!(contiguous.series.len(), 2);
    assert_eq!(contiguous.series[0].name.as_deref(), Some("Sheet1!$D$1"));
    assert_eq!(contiguous.series[0].values, "Sheet1!$D$2:$D$5");
    assert_eq!(contiguous.series[1].name.as_deref(), Some("Sheet1!$E$1"));
    assert_eq!(contiguous.series[1].values, "Sheet1!$E$2:$E$5");
}

#[test]
fn chart_category_axis_from_blank_corner_and_select_data() {
    // #287: numeric X values must be the category axis, not a series of their own.
    let mut s = s();
    let series = |s: &Session| -> Vec<(Option<String>, String)> {
        let d = s.doc().unwrap();
        d.wb.active().unwrap().charts.last().unwrap().series.iter().map(|x| (x.categories.clone(), x.values.clone())).collect()
    };
    // A blank top-left cell marks the first column as category labels, numbers or not.
    s.execute("range.setValues", json!({"range": "A1", "values": [[null, "Sales"], [2020, 5], [2021, 7], [2022, 9]]})).unwrap();
    s.execute("insert.chart", json!({"range": "A1:B4", "type": "line"})).unwrap();
    assert_eq!(series(&s), [(Some("Sheet1!$A$2:$A$4".to_string()), "Sheet1!$B$2:$B$4".to_string())]);

    // With a "Year" header the year column is a series, as before; Select Data fixes it:
    // Horizontal (Category) Axis Labels and Remove on the year series.
    s.execute("range.setValues", json!({"range": "D1", "values": [["Year", "Sales"], [2020, 5], [2021, 7], [2022, 9]]})).unwrap();
    s.execute("insert.chart", json!({"range": "D1:E4", "type": "line"})).unwrap();
    assert_eq!(series(&s).len(), 2);
    assert!(s.execute("chart.selectData", json!({})).is_err(), "nothing to change");
    assert!(s.execute("chart.selectData", json!({"categories": "not a range"})).is_err());
    s.execute("chart.selectData", json!({"categories": "=D2:D4", "removeSeries": [0, 7]})).unwrap();
    assert_eq!(series(&s), [(Some("Sheet1!$D$2:$D$4".to_string()), "Sheet1!$E$2:$E$4".to_string())]);
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    let data = cella_chart::resolve(&d.wb, d.wb.active_sheet, sh.charts.last().unwrap());
    assert_eq!(data.categories, ["2020", "2021", "2022"]);
    // The last series can't be removed; "" clears the labels.
    s.execute("chart.selectData", json!({"categories": "", "removeSeries": [0]})).unwrap();
    assert_eq!(series(&s), [(None, "Sheet1!$E$2:$E$4".to_string())]);
}

#[test]
fn entry_and_text_paste_use_inherited_formats_and_cell_overrides() {
    let mut s = s();
    s.execute("home.bold", json!({"range": "B:B", "on": true})).unwrap();
    s.execute("home.formatCells", json!({"range": "3:3", "style": {"num_fmt": "@", "font": {"italic": true}}})).unwrap();
    s.execute("home.fontColor", json!({"range": "B3", "color": "#FF0000"})).unwrap();
    let expected = {
        let d = s.doc().unwrap();
        d.wb.styles.get(d.wb.active().unwrap().style_id(CellRef::parse("B3").unwrap())).clone()
    };
    s.execute("cell.set", json!({"cell": "B3", "input": "=1+2"})).unwrap();
    s.execute("cell.set", json!({"cell": "C3", "input": "00123"})).unwrap();
    s.execute("edit.paste", json!({"at": "D3", "text": "=2+3\t00456"})).unwrap();
    assert_eq!(v(&s, "B3"), Value::text("=1+2"));
    assert_eq!(v(&s, "C3"), Value::text("00123"));
    assert_eq!(v(&s, "D3"), Value::text("=2+3"));
    assert_eq!(v(&s, "E3"), Value::text("00456"));
    s.execute("cell.set", json!({"cell": "B4", "input": "12%"})).unwrap();
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    assert_eq!(d.wb.styles.get(sh.style_id(CellRef::parse("B3").unwrap())), &expected);
    for cell in ["C3", "D3", "E3"] {
        let st = d.wb.styles.get(sh.style_id(CellRef::parse(cell).unwrap()));
        assert!(st.font.italic);
        assert!(!st.font.bold, "row style takes precedence over column style");
        assert_eq!(st.num_fmt.as_str(), "@");
    }
    let percent = d.wb.styles.get(sh.style_id(CellRef::parse("B4").unwrap()));
    assert!(percent.font.bold);
    assert_ne!(percent.num_fmt.as_str(), "General");
}

#[test]
fn enter_values_and_formulas() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "10"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "32"})).unwrap();
    s.execute("cell.set", json!({"cell": "A3", "input": "=sum(a1:a2"})).unwrap();
    assert_eq!(v(&s, "A3"), Value::Number(42.0));
    assert!(s.execute("cell.set", json!({"cell": "A4", "input": "=1+*2"})).is_err());
    s.execute("cell.set", json!({"cell": "B1", "input": "12%"})).unwrap();
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    assert_eq!(crate::display::cell_text(&d.wb, sh, CellRef::parse("B1").unwrap()), "12%");
}

#[test]
fn formulas_with_the_wrong_argument_count_are_refused_on_entry() {
    // #363: =DATEDIF(start, end) was stored and showed #VALUE!. Like Excel, entry refuses it and
    // the message gives the signature, so the missing unit argument is visible.
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "kept"})).unwrap();
    for (input, word) in [
        ("=DATEDIF(DATE(2024,1,1),DATE(2024,3,15))", "few"),
        ("=1+DATE(2024,1)", "few"),
        ("=SUM()", "few"),
        ("=IFERROR(1,LEFT(\"a\",1,2,3))", "many"),
        ("=datedif(1,2,\"D\",4)", "many"),
    ] {
        let e = s.execute("cell.set", json!({"cell": "A1", "input": input})).unwrap_err().to_string();
        assert!(e.contains(&format!("too {word} arguments")), "{input}: {e}");
        assert_eq!(v(&s, "A1"), Value::text("kept"), "{input} must not replace the cell");
    }
    let e = s.execute("cell.set", json!({"cell": "A1", "input": "=DATEDIF(1,2)"})).unwrap_err().to_string();
    assert!(e.contains("DATEDIF(start_date, end_date, unit)"), "{e}");
    // Correct counts, optional arguments left empty, special forms, LAMBDA names and unknown
    // functions (#NAME?) still enter.
    s.execute("formulas.defineName", json!({"name": "TWICE", "refersTo": "=LAMBDA(x,x*2)"})).unwrap();
    for (cell, input) in [
        ("B1", "=DATEDIF(DATE(2024,1,1),DATE(2024,3,15),\"D\")"),
        ("B2", "=IF(TRUE,1)"),
        ("B3", "=LET(a,1,b,2,a+b)"),
        ("B4", "=TWICE(4)"),
        ("B5", "=NOSUCHFUNCTION(1,2,3)"),
        ("B6", "=ROUND(2.5,)"),
    ] {
        s.execute("cell.set", json!({"cell": cell, "input": input})).unwrap_or_else(|e| panic!("{input}: {e}"));
    }
    assert_eq!(v(&s, "B1"), Value::Number(74.0));
    assert_eq!(v(&s, "B4"), Value::Number(8.0));
    // Pasted text that isn't a valid formula stays text, as it does for a parse error.
    s.execute("edit.paste", json!({"at": "C1", "text": "=DATEDIF(1,2)\n"})).unwrap();
    assert_eq!(v(&s, "C1"), Value::text("=DATEDIF(1,2)"));
}

#[test]
fn evaluate_refuses_what_entry_refuses_and_says_why() {
    // `formulas.evaluate` (the CLI's `eval`, MCP's evaluate_formula) gave #NAME? for any formula
    // that didn't parse, which hid the cause: `=SUM(1;2)`, with the `;` a French or German Excel
    // uses, looked like an unknown function.
    let mut s = s();
    let eval = |s: &mut Session, f: &str| s.execute("formulas.evaluate", json!({"formula": f}));
    let e = eval(&mut s, "=SUM(1;2)").unwrap_err().to_string();
    assert!(e.contains("There's a problem with this formula") && e.contains("expected `,`"), "{e}");
    let e = eval(&mut s, "=DATEDIF(1,2)").unwrap_err().to_string();
    assert!(e.contains("too few arguments"), "{e}");
    // What entry accepts evaluates: an unknown function is #NAME?, as in Excel, missing closing
    // parentheses are added, and the `=` is optional.
    assert_eq!(eval(&mut s, "=SOMME(1,2)").unwrap(), json!({"error": "#NAME?"}));
    assert_eq!(eval(&mut s, "=SUM(1,2").unwrap(), json!(3.0));
    assert_eq!(eval(&mut s, "1/4").unwrap(), json!(0.25));
}

#[test]
fn an_incomplete_formula_is_refused_with_an_error_about_what_was_typed() {
    // #2030: `=1+` said "unexpected `)`", although no `)` was typed: entry closes missing
    // parentheses and reported the error of its last retry.
    let mut s = s();
    for (input, msg) in [("=1+", "unexpected end of formula"), ("=SUM(1,+", "unexpected end of formula")] {
        let e = s.execute("cell.set", json!({"cell": "A1", "input": input})).unwrap_err().to_string();
        assert!(e.contains("problem with this formula") && e.contains(msg), "{input}: {e}");
        assert!(!e.contains('`'), "{input}: {e}");
    }
    // Missing closing parentheses are still added.
    s.execute("cell.set", json!({"cell": "A1", "input": "=SUM(1,(2+3"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(6.0));
}

#[test]
fn undo_redo() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "2"})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(1.0));
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(2.0));
    assert!(s.doc().unwrap().is_dirty());
}

/// Undo restores a snapshot of the workbook — values included — so it must not recalculate, and
/// what it does to the dependency graph must be the same graph a rebuild would have made: the
/// edit that follows the undo has to see exactly the dependants the restored formulas have.
#[test]
fn undo_puts_back_the_graph_the_restored_workbook_describes() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "2"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=A1*2"})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "=B1+1"})).unwrap();
    let nodes = s.doc().unwrap().calc.graph.len();
    // A formula edit: B1 keeps its node, what it reads changes.
    s.execute("cell.set", json!({"cell": "B1", "input": "=A1*3"})).unwrap();
    assert_eq!(v(&s, "C1"), Value::Number(7.0));
    s.execute("edit.undo", json!({})).unwrap();
    let d = s.doc().unwrap();
    assert_eq!((v(&s, "B1"), v(&s, "C1")), (Value::Number(4.0), Value::Number(5.0)), "the snapshot's values are back");
    assert_eq!(d.calc.graph.len(), nodes);
    assert_eq!(d.calc.last_restore_cells, Some(1), "one formula to re-insert, not a graph to rebuild");
    assert_eq!(d.calc.last_recalc_cells, 0, "an undo evaluates nothing");
    // The graph still knows what reads A1: one edit recalculates B1 and C1 only.
    s.execute("cell.set", json!({"cell": "A1", "input": "5"})).unwrap();
    assert_eq!((v(&s, "B1"), v(&s, "C1")), (Value::Number(10.0), Value::Number(11.0)));
    assert_eq!(s.doc().unwrap().calc.last_recalc_cells, 2, "exactly the dependants of A1");
}

/// Redo is the same path, and undoing a formula the edit *added* has to take it out of the graph
/// too: it may not linger as a dependant of a cell it no longer has a formula for.
#[test]
fn undo_and_redo_of_an_added_formula_keep_the_graph_in_step() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "2"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=A1*2"})).unwrap();
    let nodes = s.doc().unwrap().calc.graph.len();
    s.execute("cell.set", json!({"cell": "C1", "input": "=A1+1"})).unwrap();
    assert_eq!(v(&s, "C1"), Value::Number(3.0));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.doc().unwrap().calc.graph.len(), nodes, "the undone formula left the graph with its cell");
    assert_eq!(v(&s, "C1"), Value::Empty);
    // Redo brings the formula, its value and its node back.
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(s.doc().unwrap().calc.graph.len(), nodes + 1);
    assert_eq!(v(&s, "C1"), Value::Number(3.0));
    s.execute("cell.set", json!({"cell": "A1", "input": "9"})).unwrap();
    assert_eq!(s.doc().unwrap().calc.last_recalc_cells, 2, "both formulas read A1 again");
    assert_eq!((v(&s, "B1"), v(&s, "C1")), (Value::Number(18.0), Value::Number(10.0)));
}

#[test]
fn redo_selects_the_redone_cell() {
    // #1855: type into A1..A3, click A1, undo, redo: the selection follows the edit to A3.
    let mut s = s();
    for (cell, text) in [("A1", "first"), ("A2", "second"), ("A3", "third")] {
        s.execute("selection.set", json!({"cell": cell})).unwrap();
        s.execute("cell.set", json!({"cell": cell, "input": text})).unwrap();
    }
    s.execute("selection.set", json!({"cell": "A1"})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.doc().unwrap().selection.a1(), "A3");
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(v(&s, "A3"), Value::from("third"));
    assert_eq!(s.doc().unwrap().selection.a1(), "A3");
}

#[test]
fn bulk_formula_history_is_bounded_and_latest_edit_still_undoes() {
    use std::sync::Arc;

    use cella_model::{Cell, Formula, Workbook};

    let mut current = Arc::new(Workbook::new());
    let mut history = Vec::new();
    let budget = 64 * 1024;
    for version in 0..5 {
        let previous = current.clone();
        let mut next = (*previous).clone();
        let sheet = next.sheet_mut(0).unwrap();
        for row in 0..128 {
            sheet.cells.set(CellRef::new(row, 0), Cell::formula(Formula::new(&format!("=B{}+{}", row + 1, version))));
        }
        current = Arc::new(next);
        crate::push_test_history(&mut history, format!("edit {version}"), previous, &current, crate::Selection::default(), budget);
    }
    assert!(history.len() < 5, "bulk edits should evict old steps before reaching the count limit");
    assert_eq!(history.last().unwrap().label, "edit 4");
    assert!(history.len() == 1 || history.iter().map(|e| e.retained_bytes).sum::<usize>() <= budget);

    let mut session = s();
    let doc = session.doc_mut().unwrap();
    doc.wb = current;
    doc.undo = history;
    session.execute("edit.undo", json!({})).unwrap();
    assert_eq!(
        session
            .doc()
            .unwrap()
            .wb
            .active()
            .unwrap()
            .cells
            .get(CellRef::new(0, 0))
            .unwrap()
            .formula
            .as_ref()
            .unwrap()
            .text_at(CellRef::new(0, 0))
            .as_deref(),
        Some("B1+3")
    );
    session.execute("edit.redo", json!({})).unwrap();
    assert_eq!(
        session
            .doc()
            .unwrap()
            .wb
            .active()
            .unwrap()
            .cells
            .get(CellRef::new(0, 0))
            .unwrap()
            .formula
            .as_ref()
            .unwrap()
            .text_at(CellRef::new(0, 0))
            .as_deref(),
        Some("B1+4")
    );
}

#[test]
fn small_edits_keep_the_full_undo_depth() {
    let mut session = s();
    for number in 0..100 {
        session.execute("cell.set", json!({"cell": "A1", "input": number.to_string()})).unwrap();
    }
    assert_eq!(session.doc().unwrap().undo.len(), 100);
    session.execute("edit.undo", json!({"steps": 100})).unwrap();
    assert_eq!(v(&session, "A1"), Value::Empty);
}

#[test]
fn shape_text_edit_undo_redo_and_noop() {
    let mut s = s();
    let id = s.execute("insert.textBox", json!({"at": "C4", "width": 210, "height": 90, "text": "Original"})).unwrap()["shape"].clone();
    let original = s.doc().unwrap().wb.active().unwrap().shapes[0].clone();
    let mut changed = original.clone();
    changed.text = "First line\n\nSecond line & <text>".into();
    let undo_len = s.doc().unwrap().undo.len();
    s.execute("shape.setText", json!({"id": id, "text": changed.text})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().shapes[0], changed);
    assert_eq!(s.doc().unwrap().undo.len(), undo_len + 1);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().shapes[0], original);

    let before_noop = s.doc().unwrap().wb.clone();
    let revision = s.doc().unwrap().revision;
    s.execute("shape.setText", json!({"id": id, "text": "Original"})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&s.doc().unwrap().wb, &before_noop));
    assert_eq!(s.doc().unwrap().revision, revision);
    assert_eq!(s.doc().unwrap().undo.len(), undo_len);
    assert_eq!(s.doc().unwrap().redo.len(), 1);
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().shapes[0], changed);

    s.execute("shape.setText", json!({"id": id, "text": ""})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().shapes[0].text, "");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().shapes[0], changed);
}

#[test]
fn shape_text_rejects_invalid_targets_and_params() {
    let mut s = s();
    let id = s.execute("insert.textBox", json!({"text": "Original"})).unwrap()["shape"].clone();
    let rectangle = s.execute("insert.shape", json!({"kind": "rectangle", "text": "Rectangle"})).unwrap()["shape"].clone();
    let before = s.doc().unwrap().wb.clone();
    let undo_len = s.doc().unwrap().undo.len();
    for params in [
        json!({}),
        json!({"id": id}),
        json!({"id": id, "text": 12}),
        json!({"id": "1", "text": "bad id"}),
        json!({"id": -1, "text": "bad id"}),
        json!({"id": 1.5, "text": "bad id"}),
        json!({"id": u64::from(u32::MAX) + 1, "text": "bad id"}),
        json!({"id": 999, "text": "unknown"}),
        json!({"id": rectangle, "text": "not a text box"}),
    ] {
        assert!(matches!(s.execute("shape.setText", params), Err(crate::EngineError::BadParams { .. })));
        assert!(std::sync::Arc::ptr_eq(&s.doc().unwrap().wb, &before));
        assert_eq!(s.doc().unwrap().undo.len(), undo_len);
    }
    s.execute("home.insertSheet", json!({})).unwrap();
    assert!(matches!(s.execute("shape.setText", json!({"id": id, "text": "wrong sheet"})), Err(crate::EngineError::BadParams { .. })));
    assert_eq!(s.doc().unwrap().wb.sheet(0).unwrap().shapes[0].text, "Original");
    assert!(s.doc().unwrap().wb.active().unwrap().shapes.is_empty());
}

#[test]
fn shape_text_respects_sheet_protection() {
    let mut s = s();
    let id = s.execute("insert.textBox", json!({"text": "Original"})).unwrap()["shape"].clone();
    s.execute("review.protectSheet", json!({})).unwrap();
    let before = s.doc().unwrap().wb.clone();
    let undo_len = s.doc().unwrap().undo.len();
    assert!(s.execute("shape.setText", json!({"id": id, "text": "Changed"})).is_err());
    assert!(std::sync::Arc::ptr_eq(&s.doc().unwrap().wb, &before));
    assert_eq!(s.doc().unwrap().undo.len(), undo_len);
    s.execute("review.unprotectSheet", json!({})).unwrap();
    s.execute("shape.setText", json!({"id": id, "text": "Changed"})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().shapes[0].text, "Changed");
}

#[test]
fn shape_text_is_capped_like_a_cell() {
    let mut s = s();
    let id = s.execute("insert.textBox", json!({"text": "Original"})).unwrap()["shape"].clone();
    // The cap counts characters, not bytes.
    let longest = "é".repeat(32_767);
    s.execute("shape.setText", json!({"id": id, "text": longest})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().shapes[0].text.chars().count(), 32_767);
    let undo_len = s.doc().unwrap().undo.len();
    let too_long = "x".repeat(32_768);
    assert!(matches!(s.execute("shape.setText", json!({"id": id, "text": too_long})), Err(crate::EngineError::BadParams { .. })));
    assert_eq!(s.doc().unwrap().wb.active().unwrap().shapes[0].text.chars().count(), 32_767);
    assert_eq!(s.doc().unwrap().undo.len(), undo_len);
}

#[test]
fn shape_text_edit_survives_xlsx_roundtrip() {
    let mut s = s();
    s.execute("insert.textBox", json!({"text": "Imported"})).unwrap();
    let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    s.execute("file.open", json!({"name": "text-box.xlsx", "base64": saved["base64"]})).unwrap();
    let id = s.doc().unwrap().wb.active().unwrap().shapes[0].id;
    let text = "Edited & <escaped>\n\nLast line\n";
    s.execute("shape.setText", json!({"id": id, "text": text})).unwrap();
    let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    s.execute("file.open", json!({"name": "edited.xlsx", "base64": saved["base64"]})).unwrap();
    let shape = &s.doc().unwrap().wb.active().unwrap().shapes[0];
    assert_eq!(shape.kind, cella_model::ShapeKind::TextBox);
    assert_eq!(shape.text, text);
}

#[test]
fn no_border_clears_only_shared_edges_and_undo_restores_them() {
    use cella_core::RangeRef;
    use cella_model::{BorderLine, Borders};

    for (range, neighbors) in [
        ("B2", &[("B1", "bottom"), ("B3", "top"), ("A2", "right"), ("C2", "left")][..]),
        (
            "B2:C3",
            &[("B1", "bottom"), ("C1", "bottom"), ("B4", "top"), ("C4", "top"), ("A2", "right"), ("A3", "right"), ("D2", "left"), ("D3", "left")][..],
        ),
    ] {
        let mut s = s();
        s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12], [13, 14, 15, 16]]})).unwrap();
        s.execute("cell.set", json!({"cell": "D4", "input": "=SUM(A1:C1)"})).unwrap();
        s.execute("home.bold", json!({"range": "A1:D4", "on": true})).unwrap();
        for preset in ["all", "diagonalDown"] {
            s.execute("home.borders", json!({"range": "A1:D4", "preset": preset, "style": "double", "color": "#CC3344"})).unwrap();
        }
        let before: Vec<_> = RangeRef::parse("A1:D4").unwrap().iter().map(|c| s.execute("cell.get", json!({"cell": c.a1()})).unwrap()).collect();
        s.execute("home.borders", json!({"range": range, "preset": "none"})).unwrap();
        let selected = RangeRef::parse(range).unwrap();
        for original in &before {
            let address = original["cell"].as_str().unwrap();
            let mut expected = original.clone();
            if selected.contains(CellRef::parse(address).unwrap()) {
                expected["style"]["borders"] = json!(Borders::default());
            } else if let Some((_, edge)) = neighbors.iter().find(|(cell, _)| *cell == address) {
                expected["style"]["borders"][*edge] = json!(BorderLine::default());
            }
            assert_eq!(s.execute("cell.get", json!({"cell": address})).unwrap(), expected, "clearing {range}, cell {address}");
        }
        s.execute("edit.undo", json!({})).unwrap();
        for original in before {
            assert_eq!(s.execute("cell.get", json!({"cell": original["cell"]})).unwrap(), original);
        }
    }
}

#[test]
fn no_border_handles_sheet_corners_without_creating_out_of_bounds_cells() {
    for (range, corner, neighbors) in [
        ("A1:B2", "A1", [("B1", "left"), ("A2", "top")]),
        ("XFC1048575:XFD1048576", "XFD1048576", [("XFC1048576", "right"), ("XFD1048575", "bottom")]),
    ] {
        let mut s = s();
        s.execute("home.borders", json!({"range": range, "preset": "all"})).unwrap();
        s.execute("home.borders", json!({"range": corner, "preset": "none"})).unwrap();
        for (neighbor, edge) in neighbors {
            assert_eq!(s.execute("cell.get", json!({"cell": neighbor})).unwrap()["style"]["borders"][edge]["style"], "None");
        }
        let sh = s.doc().unwrap().wb.active().unwrap();
        assert!(sh.cells.iter().all(|(c, _)| c.is_valid()));
        assert!(sh.cells.iter().count() <= 4);
    }
}

#[test]
fn borders_respect_sheet_formatting_protection() {
    let mut s = s();
    s.execute("home.borders", json!({"range": "A1:B2", "preset": "all"})).unwrap();
    s.execute("review.protectSheet", json!({})).unwrap();
    let before = s.doc().unwrap().wb.clone();
    let undo_count = s.doc().unwrap().undo.len();
    for preset in ["none", "left"] {
        assert!(s.execute("home.borders", json!({"range": "A1", "preset": preset})).is_err());
        assert_eq!(s.doc().unwrap().wb.styles, before.styles);
        assert_eq!(s.doc().unwrap().wb.active().unwrap().cells, before.active().unwrap().cells);
        assert_eq!(s.doc().unwrap().undo.len(), undo_count);
    }
    s.execute("review.protectSheet", json!({"formatCells": true})).unwrap();
    s.execute("home.borders", json!({"range": "A1", "preset": "none"})).unwrap();
    assert_eq!(s.execute("cell.get", json!({"cell": "B1"})).unwrap()["style"]["borders"]["left"]["style"], "None");
}

#[test]
fn copy_paste_shifts_formulas() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2], [3, 4]]})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "=A1+B1"})).unwrap();
    s.execute("edit.copy", json!({"range": "C1"})).unwrap();
    s.execute("selection.set", json!({"range": "C2"})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    assert_eq!(v(&s, "C2"), Value::Number(7.0));
    s.execute("edit.cut", json!({"range": "A1"})).unwrap();
    s.execute("selection.set", json!({"range": "E5"})).unwrap();
    s.execute("edit.paste", json!({})).unwrap();
    assert_eq!(v(&s, "E5"), Value::Number(1.0));
    let f = s.execute("cell.get", json!({"cell": "C1"})).unwrap();
    assert_eq!(f["formula"], "=E5+B1");
}

/// The clipboard text reads a range a row at a time now, so the two shapes that are not a stored
/// cell's own value must still reach it: a spilled value (the cell stores nothing itself) and, when
/// the sheet shows formulas, the anchor's formula where its value would be.
#[test]
fn copy_takes_spilled_values_and_shows_formulas_when_asked() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "=SEQUENCE(3,2)"})).unwrap();
    let copied = s.execute("edit.copy", json!({"range": "A1:B3"})).unwrap();
    assert_eq!(copied["text"], "1\t2\n3\t4\n5\t6\n", "a spilled value is part of the clipboard text");
    s.execute("formulas.showFormulas", json!({"on": true})).unwrap();
    let copied = s.execute("edit.copy", json!({"range": "A1:B3"})).unwrap();
    assert_eq!(copied["text"], "=SEQUENCE(3,2)\t2\n3\t4\n5\t6\n", "the anchor shows its formula, the spill its values");
}

/// Clearing the whole used area of a sheet takes the structural path: the recalculation rebuilds
/// instead of being handed the cleared addresses, so a formula on another sheet must still see the
/// clear, and undo must bring it back.
#[test]
fn clearing_a_whole_sheet_tells_the_other_sheets() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1:A3", "values": [[1], [2], [3]]})).unwrap();
    let first = s.doc().unwrap().wb.sheets.first().map(|sh| sh.name.clone()).unwrap_or_default();
    s.execute("home.insertSheet", json!({"name": "Watch"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": format!("=SUM({first}!A1:A3)")})).unwrap();
    assert_eq!(v(&s, "A1"), Value::from(6.0));
    s.execute("sheet.activate", json!({"sheet": first})).unwrap();
    s.execute("edit.clearAll", json!({"range": "A1:A3"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Empty);
    s.execute("sheet.activate", json!({"sheet": "Watch"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::from(0.0), "the rebuild sees the cleared cells");
    s.execute("edit.undo", json!({})).unwrap();
    // Undo restores the document as the snapshot had it, the active sheet included.
    s.execute("sheet.activate", json!({"sheet": "Watch"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::from(6.0), "undo brings the data back");
}

/// A clear of the whole used area replaces the store, so a spill whose anchor went with it must not
/// leave its cells behind.
#[test]
fn clearing_a_whole_sheet_takes_its_spills_with_it() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "=SEQUENCE(3)"})).unwrap();
    assert_eq!(v(&s, "A3"), Value::from(3.0));
    s.execute("edit.clearAll", json!({"range": "A1:A3"})).unwrap();
    for a in ["A1", "A2", "A3"] {
        assert_eq!(v(&s, a), Value::Empty, "{a} went with its anchor");
    }
}

/// Clearing formats keeps every value and drops every style: a number format that showed `1.00`
/// shows `1` afterwards, and a block that carried no formats at all is left exactly as it was
/// (the clear skips those cells rather than rewriting them through the store).
#[test]
fn clearing_formats_keeps_content_and_drops_the_styles() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1:B2", "values": [[1, "a"], [2, "b"]]})).unwrap();
    s.execute("home.numberFormat", json!({"range": "A1", "code": "0.00"})).unwrap();
    s.execute("home.bold", json!({"range": "A1:B1", "on": true})).unwrap();
    let text = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap()["text"].clone();
    assert_eq!(text(&mut s, "A1"), json!("1.00"));
    s.execute("edit.clearFormats", json!({"range": "A1:B2"})).unwrap();
    assert_eq!(text(&mut s, "A1"), json!("1"), "the number format went");
    assert_eq!(v(&s, "A1"), Value::from(1.0), "the value stayed");
    assert_eq!(v(&s, "B2"), Value::from("b"));
    // A second clear has nothing to do and must leave the cells alone.
    s.execute("edit.clearFormats", json!({"range": "A1:B2"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::from(1.0));
    assert_eq!(text(&mut s, "B2"), json!("b"));
}

/// Clearing a block's formats collapses each row's style runs into one default run, and the rows
/// below keep theirs: the style stripe is shared, so a collapsed run moves every later row's slice
/// and a wrong offset shows up as a bold row losing its bold.
#[test]
fn clearing_formats_collapses_runs_and_leaves_the_rows_below() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1:C4", "values": [[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12]]})).unwrap();
    s.execute("home.numberFormat", json!({"range": "A1:C2", "code": "0.00"})).unwrap();
    s.execute("home.bold", json!({"range": "A3:C3", "on": true})).unwrap();
    s.execute("home.italic", json!({"range": "A4:C4", "on": true})).unwrap();
    let get = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap();
    assert_eq!(get(&mut s, "A1")["text"], json!("1.00"));
    s.execute("edit.clearFormats", json!({"range": "A1:C2"})).unwrap();
    assert_eq!(get(&mut s, "A1")["text"], json!("1"), "the block's number format went");
    assert_eq!(get(&mut s, "A1")["value"], json!(1.0));
    assert_eq!(get(&mut s, "C2")["text"], json!("6"), "every cell of the block, not just the first");
    assert_eq!(get(&mut s, "A3")["style"]["font"]["bold"], json!(true), "the row below keeps its bold");
    assert_eq!(get(&mut s, "A4")["style"]["font"]["italic"], json!(true), "and the one below that its italic");
    assert_eq!(get(&mut s, "A4")["style"]["font"]["bold"], json!(false));
}

/// A workbook that holds a formula keeps the cell-by-cell clear, because `CELL("format")` reads a
/// style: the two paths must clear the same thing.
/// Clear Contents of a whole sheet keeps the formats a blank still answers with and drops every
/// cell that only repeated one, so a plain sheet is left holding no cell at all — the shape that
/// makes the clear a scan instead of a rewrite a cell (5.4 s and a second copy of the cells on a
/// thousand-column sheet), and the one the store can be checked for.
#[test]
fn clearing_a_whole_sheet_keeps_only_formatted_blanks() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1:C3", "values": [[1, 2, 3], [4, 5, 6], [7, 8, 9]]})).unwrap();
    s.execute("home.bold", json!({"range": "B1:C1", "on": true})).unwrap();
    s.execute("edit.clearContents", json!({"range": "A1:C3"})).unwrap();
    for a in ["A1", "B1", "C2", "C3"] {
        assert_eq!(v(&s, a), Value::Empty, "{a} lost its value");
    }
    let sh = s.doc().unwrap().wb.sheets.first().cloned().unwrap();
    for (c, cell) in sh.cells.iter() {
        assert!(cell.value.is_empty() && cell.formula.is_none(), "{} kept its content", c.a1());
        assert_eq!(sh.style_id(c), cell.style, "{} is a formatted blank", c.a1());
    }
    assert!(sh.cells.len() <= 2, "only the bold row can need a cell, {} stayed", sh.cells.len());
    assert_ne!(sh.style_id(CellRef::parse("B1").unwrap()), cella_model::StyleId::DEFAULT, "the bold survived its content");
    assert_eq!(sh.style_id(CellRef::parse("A1").unwrap()), cella_model::StyleId::DEFAULT, "and the plain cells are plain");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::from(1.0), "undo brings the block back");
}
#[test]
fn clearing_formats_takes_the_same_cells_when_a_formula_is_around() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1:C2", "values": [[1, 2, 3], [4, 5, 6]]})).unwrap();
    s.execute("home.numberFormat", json!({"range": "A1:C2", "code": "0.00"})).unwrap();
    s.execute("cell.set", json!({"cell": "E1", "input": "=CELL(\"format\",A1)"})).unwrap();
    s.execute("edit.clearFormats", json!({"range": "A1:C2"})).unwrap();
    let get = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap();
    assert_eq!(get(&mut s, "A1")["text"], json!("1"));
    assert_eq!(get(&mut s, "C2")["text"], json!("6"));
    assert_ne!(get(&mut s, "E1")["value"], json!("F2"), "the format the formula reads is gone");
}

fn commented(s: &mut Session, cell: &str) {
    s.execute("review.newComment", json!({"cell": cell, "text": "note", "author": "Ann"})).unwrap();
}

fn has_comment(s: &Session, cell: &str) -> bool {
    s.doc().unwrap().wb.active().unwrap().comments.contains_key(&CellRef::parse(cell).unwrap())
}

/// A note on a blank cell builds no cell, so the used range never covers it: Clear Comments
/// over a selection holding both data and that blank must still reach the note, leave the
/// note outside the selection, keep every value, and undo cleanly.
#[test]
fn clear_comments_reaches_a_blank_cell_outside_the_used_range() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    commented(&mut s, "A1");
    commented(&mut s, "B2");
    commented(&mut s, "C3");
    let used = s.doc().unwrap().wb.active().unwrap().used_range().unwrap();
    assert_eq!(used.a1(), "A1", "setup: comments alone do not extend the used range");
    s.execute("edit.clearComments", json!({"range": "A1:B2"})).unwrap();
    assert!(!has_comment(&s, "A1"), "the in-range comment on a valued cell went");
    assert!(!has_comment(&s, "B2"), "the blank cell's comment went too");
    assert!(has_comment(&s, "C3"), "the comment outside the selection stayed");
    assert_eq!(v(&s, "A1"), Value::from(1.0), "clearing comments never touches values");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(has_comment(&s, "A1") && has_comment(&s, "B2"), "undo brings both comments back");
    assert!(has_comment(&s, "C3"), "and the outside one never left");
}

/// Clear All makes the same promise over the same selection, and drops the format with the
/// value — but nothing outside the selection.
#[test]
fn clear_all_reaches_a_blank_cell_comment_and_leaves_the_rest() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    s.execute("home.bold", json!({"range": "A1", "on": true})).unwrap();
    commented(&mut s, "B2");
    commented(&mut s, "C3");
    s.execute("edit.clearAll", json!({"range": "A1:B2"})).unwrap();
    assert!(!has_comment(&s, "B2"), "the blank cell's comment went");
    assert!(has_comment(&s, "C3"), "the comment outside the selection stayed");
    assert_eq!(v(&s, "A1"), Value::Empty, "the value went");
    let get = s.execute("cell.get", json!({"cell": "A1"})).unwrap();
    assert_eq!(get["style"]["font"]["bold"], json!(false), "the format went with it");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(has_comment(&s, "B2"), "undo brings the blank cell's comment back");
    assert_eq!(v(&s, "A1"), Value::from(1.0), "and the value");
}

/// A hyperlink can sit on a cell holding neither text nor style (as an imported file leaves
/// one): Clear Hyperlinks answers to the selection, not to the used range.
#[test]
fn clear_hyperlinks_reaches_a_link_on_a_contentless_cell() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    let link = |target: &str| cella_model::features::Hyperlink { target: target.into(), tooltip: None, display: None, external: true };
    let sh = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb).sheet_mut(0).unwrap();
    sh.hyperlinks.insert(CellRef::parse("B2").unwrap(), link("https://example.com/b"));
    sh.hyperlinks.insert(CellRef::parse("C3").unwrap(), link("https://example.com/c"));
    let has_link = |s: &Session, a: &str| s.doc().unwrap().wb.active().unwrap().hyperlinks.contains_key(&CellRef::parse(a).unwrap());
    s.execute("edit.clearHyperlinks", json!({"range": "A1:B2"})).unwrap();
    assert!(!has_link(&s, "B2"), "the link on the contentless cell went");
    assert!(has_link(&s, "C3"), "the link outside the selection stayed");
    assert_eq!(v(&s, "A1"), Value::from(1.0), "the value stayed");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(has_link(&s, "B2"), "undo brings the link back");
}

/// Merging blanks stores no cells, so a blank merge sits outside the used range too:
/// Clear Formats (and Clear All) over the selection must still take it, and only it.
#[test]
fn clear_formats_unmerges_a_blank_merge_outside_the_used_range() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    s.execute("home.mergeCells", json!({"range": "B2:C3"})).unwrap();
    s.execute("home.mergeCells", json!({"range": "D5:E6"})).unwrap();
    let merges = |s: &Session| s.doc().unwrap().wb.active().unwrap().merges.clone();
    assert!(merges(&s).contains(&cella_core::RangeRef::parse("B2:C3").unwrap()), "setup: the blank merge exists");
    s.execute("edit.clearFormats", json!({"range": "A1:C3"})).unwrap();
    assert!(!merges(&s).contains(&cella_core::RangeRef::parse("B2:C3").unwrap()), "the blank merge in the selection went");
    assert!(merges(&s).contains(&cella_core::RangeRef::parse("D5:E6").unwrap()), "the merge outside the selection stayed");
    assert_eq!(v(&s, "A1"), Value::from(1.0), "values are untouched");
    s.execute("edit.undo", json!({})).unwrap();
    assert!(merges(&s).contains(&cella_core::RangeRef::parse("B2:C3").unwrap()), "undo brings the merge back");
}

/// A whole-column clear must stay a scan over the keyed maps, not a walk over a million
/// rows: the blank cell's note in the column goes, the one beside it stays.
#[test]
fn clear_comments_over_a_whole_column_reaches_only_that_column() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    commented(&mut s, "B2");
    commented(&mut s, "A9");
    s.execute("edit.clearComments", json!({"range": "B:B"})).unwrap();
    assert!(!has_comment(&s, "B2"), "the note in the cleared column went");
    assert!(has_comment(&s, "A9"), "the note in the next column stayed");
}

#[test]
fn rich_clipboard_copies_selected_displayed_cells_and_styles() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "outside selection"})).unwrap();
    s.execute("range.setValues", json!({"range": "B2", "values": [[0.125, "<tag>&\"\nnext"], [0.25, "last"]]})).unwrap();
    s.execute("home.numberFormat", json!({"range": "B2:B3", "code": "0.0%"})).unwrap();
    s.execute("home.bold", json!({"range": "B2", "on": true})).unwrap();
    s.execute("home.italic", json!({"range": "B2", "on": true})).unwrap();
    s.execute("home.fontColor", json!({"range": "B2", "color": "#123456"})).unwrap();
    s.execute("home.fillColor", json!({"range": "B2", "color": "#FEDCBA"})).unwrap();
    let copied = s.execute("edit.copy", json!({"range": "B2:C3", "html": true})).unwrap();
    let html = copied["html"].as_str().expect("copy publishes HTML as well as plain text");
    assert_eq!(copied["text"], "12.5%\t\"<tag>&\"\"\nnext\"\n25.0%\tlast\n");
    assert!(html.starts_with("<table "));
    assert!(html.ends_with("</table>"));
    assert_eq!(html.matches("<tr>").count(), 2);
    assert_eq!(html.matches("<td ").count(), 4);
    assert!(html.contains("&lt;tag&gt;&amp;&quot;<br>next"));
    for content in ["12.5%", "25.0%", "font-weight:bold;", "font-style:italic;", "color:#123456;", "background:#FEDCBA;", "text-align:right;"] {
        assert!(html.contains(content), "missing {content}");
    }
    assert!(!html.contains("outside selection"));
    assert!(!html.contains("<html"));

    let cut = s.execute("edit.cut", json!({"range": "B2:C3", "html": true})).unwrap();
    assert_eq!(cut["html"], copied["html"]);
    assert_eq!(cut["text"], copied["text"]);
    s.execute("edit.paste", json!({"at": "E5", "text": cut["text"]})).unwrap();
    assert_eq!(v(&s, "E5"), Value::Number(0.125));
    assert_eq!(v(&s, "B2"), Value::Empty);
}

#[test]
fn copy_and_cut_return_html_only_when_requested() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
    for cmd in ["edit.copy", "edit.cut"] {
        for params in [json!({"range": "A1"}), json!({"range": "A1", "html": false})] {
            let r = s.execute(cmd, params).unwrap();
            assert_eq!(r["text"], "x\n");
            assert!(r.get("html").is_none(), "{cmd} must not bloat programmatic responses with HTML");
        }
        let r = s.execute(cmd, json!({"range": "A1", "html": true})).unwrap();
        assert!(r["html"].as_str().is_some_and(|h| h.contains(">x</td>")));
    }
}

#[test]
fn rich_clipboard_clips_merges_and_skips_hidden_rows() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "B2", "input": "merged"})).unwrap();
    s.execute("home.mergeCenter", json!({"range": "B2:D5"})).unwrap();
    s.execute("home.hideRows", json!({"rows": "3:3"})).unwrap();
    s.execute("cell.set", json!({"cell": "E4", "input": "side"})).unwrap();
    let copied = s.execute("edit.copy", json!({"range": "B2:C4", "html": true})).unwrap();
    let html = copied["html"].as_str().expect("merged copy publishes HTML");
    assert_eq!(copied["text"], "merged\t\n\t\n");
    assert_eq!(html.matches("<tr>").count(), 2);
    assert_eq!(html.matches("<td ").count(), 1);
    assert!(html.contains("rowspan=\"2\" colspan=\"2\""));
    assert!(html.contains(">merged</td>"));

    // A selection beginning inside a merge must keep its shape without copying
    // the original anchor's value from outside the selected rectangle.
    let copied = s.execute("edit.copy", json!({"range": "C3:E5", "html": true})).unwrap();
    let html = copied["html"].as_str().expect("partially selected merge publishes HTML");
    assert_eq!(html.matches("<tr>").count(), 2);
    assert_eq!(html.matches("<td ").count(), 3);
    assert!(html.contains("rowspan=\"2\" colspan=\"2\""));
    assert!(!html.contains("merged"));
    assert!(html.contains(">side</td>"));
}

#[test]
fn rich_clipboard_omits_html_for_large_ranges_without_truncating_text() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A10001", "input": "last cell"})).unwrap();
    let copied = s.execute("edit.copy", json!({"range": "A1:A10001", "html": true})).unwrap();
    assert!(copied.get("html").is_none(), "oversized HTML must be omitted, not partially copied");
    let text = copied["text"].as_str().unwrap();
    assert_eq!(text.lines().count(), 10_001);
    assert!(text.ends_with("last cell\n"));
    let copied = s.execute("edit.copy", json!({"range": "A10001", "html": true})).unwrap();
    assert!(copied["html"].as_str().is_some_and(|html| html.contains("last cell")));
}

#[test]
fn rich_clipboard_omits_html_when_escaping_exceeds_byte_budget() {
    let mut s = s();
    let text = "&".repeat(1_000_000);
    s.execute("range.setValues", json!({"range": "A1", "values": [[text]]})).unwrap();
    let copied = s.execute("edit.copy", json!({"range": "A1", "html": true})).unwrap();
    assert!(copied.get("html").is_none(), "an oversized escaped value must not produce partial HTML");
    assert_eq!(copied["text"].as_str().unwrap().len(), 1_000_001);
    assert!(copied["text"].as_str().unwrap().ends_with("&\n"));
}

/// The tricky formulas a structural edit has to reprint, entered at a column of their own: a
/// fill-shape arithmetic, a span with one `$` end, relative and absolute spans, whole lines, a
/// reference on another sheet, a defined name, a `LET`, a bare range, a whole-column span and a
/// `#REF!`. The shapes differ in what the edit moves; the texts are what a save writes.
const REWRITE_CASES: &[&str] = &[
    "=A1*B1+D1",
    "=SUM($A$1:A2)",
    "=SUM(A1:A40)",
    "=SUM($A$1:$B$40)",
    "=SUM(A:A)+SUM(3:5)",
    "=Other!A3+A6",
    "=Other!$B$3",
    "=MyName*2",
    "=LET(x,A9*2,x+1)",
    "=A10:B11",
    "=SUM($A$1:$A$1048576)",
    "=#REF!+A12",
    "=SUM($A$1:A13,Other!A1)",
    "=COUNTIF($A$1:A1048576,A14)",
];

/// A workbook with the cases above in column F and a second sheet and a defined name to refer to.
fn rewrite_case_workbook() -> Session {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2, 3, 4, 5]]})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Other"})).unwrap();
    s.execute("sheet.activate", json!({"sheet": 0})).unwrap();
    s.execute("formulas.defineName", json!({"name": "MyName", "refersTo": "=$A$1"})).unwrap();
    for (i, input) in REWRITE_CASES.iter().enumerate() {
        s.execute("cell.set", json!({"cell": format!("F{}", i + 1), "input": input})).unwrap();
    }
    // A fill of one shape down a column, which is what the shape level exists for.
    s.execute(
        "range.setValues",
        json!({"range": "H2", "values": (0..40).map(|r| vec![json!(format!("=A{}*2+B{}", r + 2, r + 2))]).collect::<Vec<_>>()}),
    )
    .unwrap();
    s
}

/// **The equivalence S5 must not break**: a structural edit run through the shape level saves
/// exactly the bytes it saved through the per-cell rewrite. The second run strips every
/// `Formula::shape`, which sends the whole edit down the per-cell path — parse, adjust, intern —
/// the code the shape level replaced; the two saved packages must not differ by a byte.
#[test]
fn a_structural_edit_saves_what_the_per_cell_rewrite_saves() {
    let edits: &[(&str, serde_json::Value)] = &[
        ("home.insertRows", json!({"rows": "2:2"})),
        ("home.insertRows", json!({"rows": "8:9"})),
        ("home.deleteRows", json!({"rows": "3:3"})),
        ("home.deleteRows", json!({"rows": "10:11"})),
        ("home.insertColumns", json!({"cols": "C:C"})),
        ("home.deleteColumns", json!({"cols": "B:B"})),
        ("home.insertCells", json!({"range": "A5:C6", "shift": "down"})),
        ("home.deleteCells", json!({"range": "A5:C6", "shift": "up"})),
        ("home.insertCells", json!({"range": "B3:D3", "shift": "right"})),
        ("home.deleteCells", json!({"range": "B3:D3", "shift": "left"})),
        ("data.sortAscending", json!({"range": "A1:J14", "column": "A"})),
        ("data.sortDescending", json!({"range": "A1:J14", "column": "B"})),
        ("sheet.rename", json!({"sheet": "Other", "name": "Elsewhere"})),
        ("home.deleteSheet", json!({"sheet": "Other"})),
    ];
    for (id, params) in edits {
        let mut by_shape = rewrite_case_workbook();
        by_shape.execute(id, params.clone()).unwrap_or_else(|e| panic!("{id}: {e}"));
        let mut by_cell = rewrite_case_workbook();
        strip_shapes(&mut by_cell);
        by_cell.execute(id, params.clone()).unwrap_or_else(|e| panic!("{id}: {e}"));
        let want = cella_xlsx::write_xlsx(&by_cell.doc().unwrap().wb).expect("the per-cell rewrite saves");
        let got = cella_xlsx::write_xlsx(&by_shape.doc().unwrap().wb).expect("the shape rewrite saves");
        assert_eq!(got.len(), want.len(), "{id}: {} bytes vs {}", got.len(), want.len());
        assert!(got == want, "{id}: the saved package differs from the per-cell rewrite's");
    }
}

/// The shape level, observed: a fill of 200 rows shares **one** `Arc<Shape>`, and a row inserted
/// above it reprints every text — the shape itself does not change, because a relative reference
/// moves with its cell — while the cells go on sharing that one tree (S5 of
/// `plan/SHAPE-SHARING.md`). Before it, every moved cell parsed its text, adjusted a tree and
/// interned a shape of its own.
#[test]
fn a_row_insert_reprints_a_fill_and_keeps_its_one_shape() {
    use std::sync::Arc;
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[2, 3, 4]]})).unwrap();
    let rows: Vec<serde_json::Value> = (2..=201).map(|r| json!([format!("=A{r}*2+B{r}")])).collect();
    s.execute("range.setValues", json!({"range": "H2", "values": rows})).unwrap();
    // Every cell of the fill holds the same interned tree, and its text is that tree at its cell.
    let shapes = |s: &Session| -> Vec<Arc<cella_formula::Shape>> {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        sh.cells.formulas().filter_map(|(_, f, _)| f.shape.clone()).collect()
    };
    let before = shapes(&s);
    assert_eq!(before.len(), 200);
    assert!(before.iter().all(|x| Arc::ptr_eq(x, &before[0])), "a fill is one shape");
    let text = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap()["formula"].clone();
    assert_eq!(text(&mut s, "H2"), "=A2*2+B2");
    s.execute("home.insertRows", json!({"rows": "1:1"})).unwrap();
    // The fill moved one line down and every text names the row it sits on: same tree, new print.
    assert_eq!(text(&mut s, "H3"), "=A3*2+B3");
    assert_eq!(text(&mut s, "H202"), "=A202*2+B202");
    let after = shapes(&s);
    assert_eq!(after.len(), 200);
    assert!(after.iter().all(|x| Arc::ptr_eq(x, &after[0])), "the one shape is still one shape");
    assert!(Arc::ptr_eq(&after[0], &before[0]), "a row insert does not rewrite a relative shape");
    // The master invariant, on every cell of the fill.
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    for (c, f, _) in sh.cells.formulas() {
        assert_eq!(f.expr_at(c).map(|e| cella_formula::print(&e)), f.text_at(c), "{c:?}");
    }
}

/// Drops every formula's shape, so each one parses its own text again: the state a workbook read
/// from a JSON document is in, and the path the shape level replaced.
fn strip_shapes(s: &mut Session) {
    let d = s.doc_mut().expect("a document");
    let wb = std::sync::Arc::make_mut(&mut d.wb);
    for si in 0..wb.sheets.len() {
        let Some(sh) = wb.sheet_mut(si) else { continue };
        let cells: Vec<(CellRef, std::sync::Arc<cella_model::Formula>)> = sh.cells.formulas().map(|(c, f, _)| (c, f)).collect::<Vec<_>>();
        for (c, f) in cells {
            let mut cell = match sh.cells.get(c) {
                Some(cell) => cell,
                None => continue,
            };
            // A text-only formula, as a file gives it: the text is the cell's own, so it is
            // materialised here (R34 keeps none on a filled cell).
            let text = f.text_at(c).map(Box::new);
            cell.formula = Some(std::sync::Arc::new(cella_model::Formula { text, shape: None, array: f.array.clone(), dynamic: f.dynamic }));
            sh.cells.set(c, cell);
        }
    }
}

#[test]
fn insert_delete_rows_adjust() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3]]})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=SUM(A1:A3)"})).unwrap();
    s.execute("home.insertRows", json!({"rows": "2:2"})).unwrap();
    assert_eq!(s.execute("cell.get", json!({"cell": "B1"})).unwrap()["formula"], "=SUM(A1:A4)");
    s.execute("cell.set", json!({"cell": "A2", "input": "10"})).unwrap();
    assert_eq!(v(&s, "B1"), Value::Number(16.0));
    s.execute("home.deleteRows", json!({"rows": "1:1"})).unwrap();
    assert_eq!(v(&s, "B1"), Value::Empty);
    assert_eq!(v(&s, "A1"), Value::Number(10.0));
}

#[test]
fn a_column_delete_keeps_formula_values_writable() {
    let mut s = Session::new();
    s.execute("file.new", json!({"sample": "grades"})).unwrap();
    s.execute("home.deleteCells", json!({"range": "K2:N2", "shift": "column"})).unwrap();
    s.execute("cell.set", json!({"cell": "I16", "input": "=1/0"})).unwrap();
    // The column map is active; the formula result must go through the physical column map.
    assert_eq!(v(&s, "I16"), Value::Error(cella_core::CellError::Div0));
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    assert_eq!(sh.cells.formulas().filter(|(c, _, _)| c.a1() == "I16").count(), 1);
}

#[test]
fn inserted_columns_survive_save_and_reopen() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2, 3]]})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "=SUM(A1:C1)"})).unwrap();
    s.execute("home.insertColumns", json!({"cols": "B:B"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "10"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(1.0));
    assert_eq!(v(&s, "B1"), Value::Number(10.0));
    assert_eq!(v(&s, "C1"), Value::Number(2.0));
    assert_eq!(v(&s, "D1"), Value::Number(3.0));
    assert_eq!(v(&s, "A2"), Value::Number(16.0));
    let wb = &s.doc().unwrap().wb;
    let (reopened, _) = cella_xlsx::read_xlsx(&cella_xlsx::write_xlsx(wb).unwrap()).unwrap();
    let sh = reopened.active().expect("sheet");
    assert_eq!(sh.value(CellRef::parse("B1").expect("B1")), Value::Number(10.0));
    assert_eq!(sh.value(CellRef::parse("C1").expect("C1")), Value::Number(2.0));
    assert_eq!(sh.value(CellRef::parse("A2").expect("A2")), Value::Number(16.0));
}

#[test]
fn inserted_rows_survive_save_and_reopen() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3]]})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=SUM(A1:A3)"})).unwrap();
    s.execute("home.insertRows", json!({"rows": "2:2"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "10"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(1.0));
    assert_eq!(v(&s, "A2"), Value::Number(10.0));
    assert_eq!(v(&s, "A3"), Value::Number(2.0));
    assert_eq!(v(&s, "A4"), Value::Number(3.0));
    assert_eq!(v(&s, "B1"), Value::Number(16.0));
    let wb = &s.doc().unwrap().wb;
    let (reopened, _) = cella_xlsx::read_xlsx(&cella_xlsx::write_xlsx(wb).unwrap()).unwrap();
    let sh = reopened.active().expect("sheet");
    assert_eq!(sh.value(CellRef::parse("A2").expect("A2")), Value::Number(10.0));
    assert_eq!(sh.value(CellRef::parse("A3").expect("A3")), Value::Number(2.0));
    assert_eq!(sh.value(CellRef::parse("A4").expect("A4")), Value::Number(3.0));
    assert_eq!(sh.value(CellRef::parse("B1").expect("B1")), Value::Number(16.0));
}

#[test]
fn deleting_a_multi_area_row_selection_removes_every_area_and_undoes_once() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3], [4], [5], [6]]})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=A6"})).unwrap();
    // Ctrl-select rows 2, 4 and 5:6 (A1 refs are 1-based).
    let sel = &mut s.doc_mut().unwrap().selection;
    sel.ranges = vec![cella_core::RangeRef::rows(1, 1), cella_core::RangeRef::rows(3, 3), cella_core::RangeRef::rows(4, 5)];
    sel.active = CellRef::new(4, 0);
    s.doc_mut().unwrap().undo.clear();
    s.execute("home.deleteRows", json!({})).unwrap();
    assert_eq!((v(&s, "A1"), v(&s, "A2"), v(&s, "A3")), (Value::Number(1.0), Value::Number(3.0), Value::Empty));
    assert_eq!(s.execute("cell.get", json!({"cell": "B1"})).unwrap()["formula"], "=#REF!");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!((1..=6).map(|r| v(&s, &format!("A{r}"))).collect::<Vec<_>>(), (1..=6).map(|n| Value::Number(n as f64)).collect::<Vec<_>>());
    assert!(s.doc().unwrap().undo.is_empty(), "one undo step restored all rows");
    // The explicit list form behaves the same, for columns too.
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2, 3, 4]]})).unwrap();
    s.execute("home.deleteColumns", json!({"cols": "A:A,C:C"})).unwrap();
    assert_eq!((v(&s, "A1"), v(&s, "B1"), v(&s, "C1")), (Value::Number(2.0), Value::Number(4.0), Value::Empty));
}

#[test]
fn a_line_edit_on_one_sheet_leaves_another_sheets_relative_references_alone() {
    // The seed-189 soak finding (gaps §6): a row delete on a blank sheet rewrote a formula on a
    // different sheet by the same number of rows. A cell only moves when the edit is on its own
    // sheet; a reference *qualified* to the edited sheet still follows its cells.
    let mut s = s();
    s.execute("home.insertSheet", json!({"name": "Other"})).unwrap();
    s.execute("cell.set", json!({"cell": "A9", "input": "=B9+C10", "sheet": "Sheet1"})).unwrap();
    s.execute("cell.set", json!({"cell": "A10", "input": "=Other!B9", "sheet": "Sheet1"})).unwrap();
    s.execute("cell.set", json!({"cell": "A3", "input": "=B9", "sheet": "Other"})).unwrap();
    // A row insert and a row delete on `Other`.
    s.execute("home.insertRows", json!({"rows": "3:4", "sheet": "Other"})).unwrap();
    s.execute("home.deleteRows", json!({"rows": "12:12", "sheet": "Other"})).unwrap();
    let text = |s: &mut Session, sheet: &str, cell: &str| {
        s.execute("cell.get", json!({"cell": cell, "sheet": sheet})).unwrap()["formula"].as_str().unwrap_or_default().to_string()
    };
    assert_eq!(text(&mut s, "Sheet1", "A9"), "=B9+C10", "another sheet's own references do not move");
    // The two rows inserted above row 9 move the qualified reference down two; the deleted row 12
    // lies below the cell it names, so it moves nothing.
    assert_eq!(text(&mut s, "Sheet1", "A10"), "=Other!B11");
    // The edited sheet's own cell moved down with the insert, and so did what it reads: the offsets
    // are the same, so the A1 text names the row it now reads.
    assert_eq!(text(&mut s, "Other", "A5"), "=B11");
    // Undo puts all three back.
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(text(&mut s, "Sheet1", "A9"), "=B9+C10");
    assert_eq!(text(&mut s, "Sheet1", "A10"), "=Other!B9");
    assert_eq!(text(&mut s, "Other", "A3"), "=B9");
}

#[test]
fn move_columns_reorders_without_overwriting_and_undoes_once() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2, 3, 4, 5, 6, 7, 8]]})).unwrap();
    s.execute("cell.set", json!({"cell": "H2", "input": "=B1+D1"})).unwrap();
    s.execute("cell.set", json!({"cell": "H3", "input": "=SUM(B:B)"})).unwrap();
    s.execute("home.columnWidth", json!({"cols": "B:B", "width": 101})).unwrap();
    s.execute("home.columnWidth", json!({"cols": "C:C", "width": 102})).unwrap();
    let before = s.doc().unwrap().wb.clone();
    s.doc_mut().unwrap().undo.clear();

    let result = s.execute("sheet.moveColumns", json!({"cols": "B:C", "before": 4})).unwrap();
    assert_eq!(result["cols"], "C:D");
    assert_eq!(
        (0..8).map(|col| v(&s, &CellRef::new(0, col).a1())).collect::<Vec<_>>(),
        vec![
            Value::Number(1.0),
            Value::Number(4.0),
            Value::Number(2.0),
            Value::Number(3.0),
            Value::Number(5.0),
            Value::Number(6.0),
            Value::Number(7.0),
            Value::Number(8.0),
        ]
    );
    assert_eq!(s.execute("cell.get", json!({"cell": "H2"})).unwrap()["formula"], "=C1+B1");
    assert_eq!(s.execute("cell.get", json!({"cell": "H3"})).unwrap()["formula"], "=SUM(C:C)");
    let sh = s.doc().unwrap().wb.active().unwrap();
    assert_eq!(sh.col_width(2), 101.0);
    assert_eq!(sh.col_width(3), 102.0);
    assert_eq!(s.doc().unwrap().selection.current().a1(), "C:D");
    assert_eq!(s.doc().unwrap().undo.len(), 1);

    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(*s.doc().unwrap().wb, *before);
}

#[test]
fn move_columns_can_reorder_left_and_ignores_drops_inside_the_selection() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["A", "B", "C", "D", "E"]]})).unwrap();
    s.execute("sheet.moveColumns", json!({"cols": "D:E", "before": 1})).unwrap();
    assert_eq!(
        (0..5).map(|col| v(&s, &CellRef::new(0, col).a1())).collect::<Vec<_>>(),
        vec!["A".into(), "D".into(), "E".into(), "B".into(), "C".into()]
    );
    let undo = s.doc().unwrap().undo.len();
    s.execute("sheet.moveColumns", json!({"cols": "B:C", "before": 2})).unwrap();
    assert_eq!(s.doc().unwrap().undo.len(), undo);
}

#[test]
fn a_moved_column_keeps_the_text_of_its_formulas() {
    // The seed-160 soak finding (gaps §6): a formula whose cell moves *left* of the cells it reads
    // kept the shape it had where it was. A shape is a cache of (text, position), so at the
    // destination it resolved to no text at all -- the cell showed #REF!, saved as an empty
    // formula, and the round trip read a different formula on another cell.
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2]]})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "=A1+B1"})).unwrap();
    s.execute("cell.set", json!({"cell": "C2", "input": "=$A$1*10"})).unwrap();
    s.execute("cell.set", json!({"cell": "D1", "input": "=C1*2"})).unwrap();
    s.execute("sheet.moveColumns", json!({"cols": "C:C", "before": 0})).unwrap();
    // C first: the moved formulas name the cells they read, which the move put one column right.
    assert_eq!(s.execute("cell.get", json!({"cell": "A1"})).unwrap()["formula"], "=B1+C1");
    assert_eq!(v(&s, "A1"), Value::Number(3.0));
    assert_eq!(s.execute("cell.get", json!({"cell": "A2"})).unwrap()["formula"], "=$B$1*10");
    assert_eq!(v(&s, "A2"), Value::Number(10.0));
    // A reference *to* the moved column follows it.
    assert_eq!(s.execute("cell.get", json!({"cell": "D1"})).unwrap()["formula"], "=A1*2");
    assert_eq!(v(&s, "D1"), Value::Number(6.0));
    // The file keeps the same formulas: the invariant the soak checks.
    let bytes = crate::io::save_bytes(&s.doc().unwrap().wb, "book.xlsx").unwrap();
    let (back, _) = crate::io::open_bytes("book.xlsx", &bytes).unwrap();
    let sh = back.active().unwrap();
    let text = |cell: &str| {
        let at = CellRef::parse(cell).unwrap();
        sh.cell(at).and_then(|c| c.formula).and_then(|f| f.text_at(at))
    };
    assert_eq!(text("A1").as_deref(), Some("B1+C1"));
    assert_eq!(text("A2").as_deref(), Some("$B$1*10"));
    assert_eq!(text("D1").as_deref(), Some("A1*2"));
    // One undo puts the column back, formulas and all.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.execute("cell.get", json!({"cell": "C1"})).unwrap()["formula"], "=A1+B1");
    assert_eq!(v(&s, "C1"), Value::Number(3.0));
}

#[test]
fn insert_copied_cells_inserts_rows_columns_and_blocks() {
    // Issue #21: Insert Copied Cells.
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3], [4], [5]]})).unwrap();
    s.execute("cell.set", json!({"cell": "B2", "input": "=A2*10"})).unwrap();
    s.execute("edit.copy", json!({"range": "2:2"})).unwrap();
    s.execute("selection.set", json!({"range": "C4"})).unwrap();
    s.execute("home.insertCopiedCells", json!({})).unwrap();
    assert_eq!(v(&s, "A4"), Value::Number(2.0));
    assert_eq!(v(&s, "B4"), Value::Number(20.0), "the formula follows its new row");
    assert_eq!(v(&s, "A5"), Value::Number(4.0));
    assert_eq!(v(&s, "A6"), Value::Number(5.0));
    assert_eq!(s.doc().unwrap().selection.current(), cella_core::RangeRef::rows(3, 3));
    // One undo step puts everything back.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "A4"), Value::Number(4.0));
    assert_eq!(v(&s, "A6"), Value::Empty);
    // Whole columns.
    s.execute("edit.copy", json!({"range": "A:A"})).unwrap();
    s.execute("home.insertCopiedCells", json!({"at": "A1"})).unwrap();
    assert_eq!(v(&s, "A3"), Value::Number(3.0));
    assert_eq!(v(&s, "B3"), Value::Number(3.0));
    assert_eq!(v(&s, "C2"), Value::Number(20.0), "the old column B moved right");
    // A block shifts cells right.
    s.execute("cell.set", json!({"cell": "F1", "input": "x"})).unwrap();
    s.execute("cell.set", json!({"cell": "G1", "input": "y"})).unwrap();
    s.execute("edit.copy", json!({"range": "F1"})).unwrap();
    s.execute("home.insertCopiedCells", json!({"at": "G1", "shift": "right"})).unwrap();
    assert_eq!(v(&s, "G1"), Value::from("x"));
    assert_eq!(v(&s, "H1"), Value::from("y"));
    assert!(s.clipboard.is_none(), "inserting ends copy mode");
    s.execute("edit.copy", json!({"range": "F1"})).unwrap();
    assert!(s.execute("home.insertCopiedCells", json!({"shift": "up"})).is_err());
}

#[test]
fn insert_cut_cells_moves_whole_rows() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3], [4], [5]]})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "=A5"})).unwrap();
    // Up: row 5 goes above row 2.
    s.execute("edit.cut", json!({"range": "5:5"})).unwrap();
    s.execute("home.insertCopiedCells", json!({"at": "A2"})).unwrap();
    let col: Vec<Value> = (1..=6).map(|r| v(&s, &format!("A{r}"))).collect();
    assert_eq!(col, [1.0, 5.0, 2.0, 3.0, 4.0].map(Value::Number).into_iter().chain([Value::Empty]).collect::<Vec<_>>());
    assert_eq!(v(&s, "C1"), Value::Number(5.0), "references follow the moved cells");
    assert!(s.clipboard.is_none());
    // Down: row 1 goes above row 4.
    s.execute("edit.cut", json!({"range": "1:1"})).unwrap();
    s.execute("home.insertCopiedCells", json!({"at": "A4"})).unwrap();
    let col: Vec<Value> = (1..=5).map(|r| v(&s, &format!("A{r}"))).collect();
    assert_eq!(col, [5.0, 2.0, 1.0, 3.0, 4.0].map(Value::Number).to_vec());
    assert_eq!(s.doc().unwrap().selection.current(), cella_core::RangeRef::rows(2, 2));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(1.0));
    // Inside itself, and a cut block, are refused without changing anything.
    s.execute("edit.cut", json!({"range": "2:4"})).unwrap();
    assert!(s.execute("home.insertCopiedCells", json!({"at": "A3"})).is_err());
    s.execute("edit.cut", json!({"range": "A1:A2"})).unwrap();
    assert!(s.execute("home.insertCopiedCells", json!({"at": "B5"})).is_err());
    assert_eq!(v(&s, "A1"), Value::Number(1.0));
    assert_eq!(v(&s, "B5"), Value::Empty);
}

#[test]
fn inserting_or_deleting_cells_cancels_copy_mode() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3]]})).unwrap();
    s.execute("edit.cut", json!({"range": "3:3"})).unwrap();
    s.execute("home.insertRows", json!({"rows": "3:3"})).unwrap();
    assert!(s.clipboard.is_none());
    // The cut data is now in row 4; a paste must not move the new blank row 3 instead.
    assert!(s.execute("edit.paste", json!({"at": "A10"})).is_err());
    assert_eq!(v(&s, "A4"), Value::Number(3.0));
    s.execute("edit.copy", json!({"range": "A:A"})).unwrap();
    s.execute("home.deleteColumns", json!({"cols": "B:B"})).unwrap();
    assert!(s.clipboard.is_none());
    s.execute("edit.copy", json!({"range": "A1"})).unwrap();
    s.execute("home.insertCells", json!({"range": "A1", "shift": "down"})).unwrap();
    assert!(s.clipboard.is_none());
    s.execute("edit.copy", json!({"range": "A2"})).unwrap();
    s.execute("home.deleteCells", json!({"range": "A1", "shift": "up"})).unwrap();
    assert!(s.clipboard.is_none());
}

#[test]
fn fill_series() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [3]]})).unwrap();
    s.execute("edit.autoFill", json!({"source": "A1:A2", "target": "A1:A6"})).unwrap();
    assert_eq!(v(&s, "A6"), Value::Number(11.0));
    s.execute("cell.set", json!({"cell": "B1", "input": "Mon"})).unwrap();
    s.execute("edit.autoFill", json!({"source": "B1", "target": "B1:B3"})).unwrap();
    assert_eq!(v(&s, "B3"), Value::from("Wed"));
    s.execute("cell.set", json!({"cell": "C1", "input": "Item 9"})).unwrap();
    s.execute("edit.autoFill", json!({"source": "C1", "target": "C1:C2"})).unwrap();
    assert_eq!(v(&s, "C2"), Value::from("Item 10"));
}

#[test]
fn ctrl_drag_fill_swaps_copy_and_series() {
    // Issue #264: Ctrl+drag fills a lone number as a series, and copies what a plain drag extends.
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "7"})).unwrap();
    s.execute("edit.autoFill", json!({"source": "A1", "target": "A1:A4"})).unwrap();
    assert_eq!(v(&s, "A4"), Value::Number(7.0), "a plain drag copies a lone number");
    s.execute("edit.autoFill", json!({"source": "A1", "target": "A1:A4", "mode": "alternate"})).unwrap();
    assert_eq!(v(&s, "A2"), Value::Number(8.0));
    assert_eq!(v(&s, "A4"), Value::Number(10.0));
    // Upward too.
    s.execute("cell.set", json!({"cell": "B5", "input": "7"})).unwrap();
    s.execute("edit.autoFill", json!({"source": "B5", "target": "B3:B5", "mode": "alternate"})).unwrap();
    assert_eq!(v(&s, "B3"), Value::Number(5.0));
    // A two-number series, a list entry and text with a number are copied.
    s.execute("range.setValues", json!({"range": "C1", "values": [[1], [3]]})).unwrap();
    s.execute("edit.autoFill", json!({"source": "C1:C2", "target": "C1:C4", "mode": "alternate"})).unwrap();
    assert_eq!(v(&s, "C3"), Value::Number(1.0));
    assert_eq!(v(&s, "C4"), Value::Number(3.0));
    s.execute("cell.set", json!({"cell": "D1", "input": "Mon"})).unwrap();
    s.execute("edit.autoFill", json!({"source": "D1", "target": "D1:D3", "mode": "alternate"})).unwrap();
    assert_eq!(v(&s, "D3"), Value::from("Mon"));
    s.execute("cell.set", json!({"cell": "E1", "input": "Item 9"})).unwrap();
    s.execute("edit.autoFill", json!({"source": "E1", "target": "E1:E2", "mode": "alternate"})).unwrap();
    assert_eq!(v(&s, "E2"), Value::from("Item 9"));
    // Plain text copies either way; an empty source clears.
    s.execute("cell.set", json!({"cell": "F1", "input": "abc"})).unwrap();
    s.execute("edit.autoFill", json!({"source": "F1", "target": "F1:F2", "mode": "alternate"})).unwrap();
    assert_eq!(v(&s, "F2"), Value::from("abc"));
    s.execute("edit.autoFill", json!({"source": "G1", "target": "G1:G3", "mode": "alternate"})).unwrap();
    assert_eq!(v(&s, "G3"), Value::Empty);
}

#[test]
fn fill_series_from_the_right_drag_menu_counts_a_lone_number() {
    // Excel's right-drag Fill Series: a lone number counts up, everything else extends as a plain drag.
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "7"})).unwrap();
    s.execute("edit.autoFill", json!({"source": "A1", "target": "A1:A3", "mode": "extend"})).unwrap();
    assert_eq!([v(&s, "A2"), v(&s, "A3")], [Value::Number(8.0), Value::Number(9.0)]);
    s.execute("range.setValues", json!({"range": "B1", "values": [[1], [3]]})).unwrap();
    s.execute("edit.autoFill", json!({"source": "B1:B2", "target": "B1:B4", "mode": "extend"})).unwrap();
    assert_eq!([v(&s, "B3"), v(&s, "B4")], [Value::Number(5.0), Value::Number(7.0)]);
    s.execute("cell.set", json!({"cell": "C1", "input": "Item 9"})).unwrap();
    s.execute("edit.autoFill", json!({"source": "C1", "target": "C1:C2", "mode": "extend"})).unwrap();
    assert_eq!(v(&s, "C2"), Value::from("Item 10"));
    // A source with no common pattern continues each cell's own series, as a plain drag does.
    s.execute("range.setValues", json!({"range": "D1", "values": [["Product 1"], ["On backorder"]]})).unwrap();
    s.execute("edit.autoFill", json!({"source": "D1:D2", "target": "D1:D4", "mode": "extend"})).unwrap();
    assert_eq!([v(&s, "D3"), v(&s, "D4")], [Value::from("Product 2"), Value::from("On backorder")]);
}

#[test]
fn bulk_range_set_values_keeps_cells_before_and_after_blanks() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "C1", "input": "99"})).unwrap();
    let rows: Vec<_> = (0..20).map(|n| json!([n, "=A1+1", null, n + 10])).collect();
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();
    assert_eq!([v(&s, "A1"), v(&s, "B1"), v(&s, "C1"), v(&s, "D1")], [Value::Number(0.0), Value::Number(1.0), Value::Empty, Value::Number(10.0)]);
    assert_eq!([v(&s, "A20"), v(&s, "B20"), v(&s, "D20")], [Value::Number(19.0), Value::Number(1.0), Value::Number(29.0)]);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "C1"), Value::Number(99.0));
    assert_eq!(v(&s, "A20"), Value::Empty);
}

#[test]
fn fill_without_formatting_extends_the_series_and_keeps_the_target_formats() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [null], [9]]})).unwrap();
    s.execute("home.bold", json!({"range": "A1:A2", "on": true})).unwrap();
    s.execute("home.italic", json!({"range": "A4", "on": true})).unwrap();
    s.execute("edit.autoFill", json!({"source": "A1:A2", "target": "A1:A4", "mode": "values"})).unwrap();
    assert_eq!([v(&s, "A3"), v(&s, "A4")], [Value::Number(3.0), Value::Number(4.0)]);
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    let a4 = d.wb.styles.get(sh.style_id(CellRef::parse("A4").unwrap()));
    assert!(a4.font.italic && !a4.font.bold, "A4 keeps its own formats");
    assert!(!d.wb.styles.get(sh.style_id(CellRef::parse("A3").unwrap())).font.bold);
    s.execute("range.setValues", json!({"range": "B1", "values": [["Product 1"], ["On backorder"]]})).unwrap();
    s.execute("edit.autoFill", json!({"source": "B1:B2", "target": "B1:B4", "mode": "values"})).unwrap();
    assert_eq!([v(&s, "B3"), v(&s, "B4")], [Value::from("Product 2"), Value::from("On backorder")]);
}

#[test]
fn insert_delete_cells_adjust() {
    let formula = |s: &mut Session, a: &str| s.execute("cell.get", json!({"cell": a})).unwrap()["formula"].clone();
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3], [4], [5]]})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "=SUM(A1:A5)"})).unwrap();
    s.execute("cell.set", json!({"cell": "C2", "input": "=A4*10"})).unwrap();
    s.execute("cell.set", json!({"cell": "C3", "input": "=SUM(A1:B5)"})).unwrap();
    s.execute("formulas.defineName", json!({"name": "Fourth", "refersTo": "=Sheet1!$A$4"})).unwrap();
    s.execute(
        "home.conditionalFormat",
        json!({"range": "A4:A5", "rule": {"type": "cellIs", "operator": "greater", "value": "3", "preset": "redText"}}),
    )
    .unwrap();
    s.execute("data.validation", json!({"range": "A5", "type": "whole", "operator": "greater", "formula1": "0"})).unwrap();
    s.execute("insert.chart", json!({"range": "A1:A5", "type": "line"})).unwrap();
    // Insert A3 shifting down: ranges across the insertion grow, references below move.
    s.execute("home.insertCells", json!({"range": "A3", "shift": "down"})).unwrap();
    assert_eq!(formula(&mut s, "C1"), "=SUM(A1:A6)");
    assert_eq!(formula(&mut s, "C2"), "=A5*10");
    assert_eq!(formula(&mut s, "C3"), "=SUM(A1:B5)");
    assert_eq!(v(&s, "C2"), Value::Number(40.0));
    let sh = s.doc().unwrap().wb.active().unwrap().clone();
    assert_eq!(s.doc().unwrap().wb.names[0].formula, "Sheet1!$A$5");
    assert_eq!(sh.cond_formats[0].ranges[0].a1(), "A5:A6");
    assert_eq!(sh.validations[0].ranges[0].a1(), "A6");
    assert_eq!(sh.charts[0].series[0].values, "Sheet1!$A$1:$A$6");
    // Delete A5 (the 4) shifting up: references to it become #REF!, those below move up.
    s.execute("home.deleteCells", json!({"range": "A5", "shift": "up"})).unwrap();
    assert_eq!(formula(&mut s, "C1"), "=SUM(A1:A5)");
    assert_eq!(formula(&mut s, "C2"), "=#REF!*10");
    assert_eq!(s.doc().unwrap().wb.names[0].formula, "#REF!");
    assert_eq!(v(&s, "C1"), Value::Number(11.0));
    let sh = s.doc().unwrap().wb.active().unwrap().clone();
    assert_eq!(sh.cond_formats[0].ranges[0].a1(), "A5");
    assert_eq!(sh.validations[0].ranges[0].a1(), "A5");
    assert_eq!(sh.charts[0].series[0].values, "Sheet1!$A$1:$A$5");
    // Shifting right and left.
    s.execute("range.setValues", json!({"range": "E1", "values": [[1, 2, 3]]})).unwrap();
    s.execute("cell.set", json!({"cell": "E3", "input": "=G1+SUM(E1:G1)"})).unwrap();
    s.execute("home.insertCells", json!({"range": "F1", "shift": "right"})).unwrap();
    assert_eq!(formula(&mut s, "E3"), "=H1+SUM(E1:H1)");
    s.execute("home.deleteCells", json!({"range": "E1:F1", "shift": "left"})).unwrap();
    assert_eq!(formula(&mut s, "E3"), "=F1+SUM(E1:F1)");
    assert_eq!(v(&s, "E3"), Value::Number(8.0));
}

#[test]
fn sort_and_filter() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Score"], ["b", 2], ["c", 3], ["a", 1]]})).unwrap();
    s.execute("selection.set", json!({"cell": "B2"})).unwrap();
    s.execute("data.sortDescending", json!({})).unwrap();
    assert_eq!(v(&s, "A2"), Value::from("c"));
    assert_eq!(v(&s, "A1"), Value::from("Name"));
    s.execute("data.filter", json!({})).unwrap();
    let r = s.execute("data.filterBy", json!({"column": "B", "custom": {"op": ">", "value": "1"}})).unwrap();
    assert_eq!(r["hiddenRows"], 1);
}

/// Top 10 keeps the top or bottom N items or percent, ties at the threshold included.
#[test]
fn filter_top10_items_and_percent() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Score"], [5], [1], [9], [3], [9], [7], ["x"]]})).unwrap();
    s.execute("selection.set", json!({"cell": "A1"})).unwrap();
    s.execute("data.filter", json!({})).unwrap();
    // Top 2 items: 9, 9 (the "x" text row is hidden too).
    let r = s.execute("data.filterBy", json!({"column": "A", "top": {"count": 2}})).unwrap();
    assert_eq!(r["hiddenRows"], 5);
    // Bottom 2 items: 1, 3.
    let r = s.execute("data.filterBy", json!({"column": "A", "top": {"count": 2, "bottom": true}})).unwrap();
    assert_eq!(r["hiddenRows"], 5);
    // Top 50 percent of 6 numbers = 3 items; the threshold 7 keeps 9, 9, 7.
    let r = s.execute("data.filterBy", json!({"column": "A", "top": {"count": 50, "percent": true}})).unwrap();
    assert_eq!(r["hiddenRows"], 4);
}

/// Two Top 10 criteria on one column (possible in a native JSON file) each keep their own
/// cutoff: Top 3 and Bottom 4 of 1..5 keep 3 and 4.
#[test]
fn filter_top10_two_criteria_on_one_column() {
    use cella_model::FilterCriterion;
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["N"], [1], [2], [3], [4], [5]]})).unwrap();
    s.execute("selection.set", json!({"cell": "A1"})).unwrap();
    s.execute("data.filter", json!({})).unwrap();
    let sh = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb).sheet_mut(0).unwrap();
    if let Some(af) = sh.autofilter.as_mut() {
        af.criteria = vec![
            (0, FilterCriterion::Top10 { bottom: false, percent: false, count: 3 }),
            (0, FilterCriterion::Top10 { bottom: true, percent: false, count: 4 }),
        ];
    }
    s.execute("data.reapply", json!({})).unwrap();
    let sh = s.active().unwrap().wb.sheet(0).unwrap();
    let hidden: Vec<u32> = (0..=5).filter(|r| sh.is_row_hidden(*r)).collect();
    // Rows are 0-based: values 1, 2 and 5 sit on rows 1, 2 and 5.
    assert_eq!(hidden, vec![1, 2, 5]);
}

/// Turning the filter on with only the header row selected filters the data below it (#201).
#[test]
fn filter_on_a_selected_header_row_covers_the_data_below() {
    let mut s = s();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [["Name", "City"], ["Ana", "SP"], ["Bia", "RJ"], ["Caio", "SP"], ["Duda", "BH"], ["Eva", "RJ"]]}),
    )
    .unwrap();
    s.execute("selection.set", json!({"range": "A1:B1"})).unwrap();
    let r = s.execute("data.filter", json!({})).unwrap();
    assert_eq!(r["range"], "A1:B6");
    let r = s.execute("data.filterBy", json!({"column": "B", "values": ["SP"]})).unwrap();
    assert_eq!(r["hiddenRows"], 3);
    // An explicit range is taken as given.
    s.execute("data.filter", json!({})).unwrap();
    let r = s.execute("data.filter", json!({"range": "A1:B1"})).unwrap();
    assert_eq!(r["range"], "A1:B1");
}

#[test]
fn protection_passwords_stay_out_of_the_journal_and_recorded_scripts() {
    const PW: &str = "synthetic-pw-7319";
    let mut s = s();
    s.execute("automate.recordActions", json!({})).unwrap();
    s.execute("review.protectSheet", json!({"password": PW, "formatCells": true})).unwrap();
    // The password still protects the sheet; the refused attempt isn't journaled.
    assert!(s.execute("review.unprotectSheet", json!({})).is_err());
    s.execute("review.unprotectSheet", json!({"password": PW})).unwrap();
    s.execute("automate.recordActions", json!({"stop": true, "name": "Lock"})).unwrap();

    let journal = serde_json::to_string(&s.journal).unwrap();
    assert!(!journal.contains(PW), "{journal}");
    let params = |s: &Session, id: &str| s.journal.iter().find(|(c, _)| c == id).map(|(_, p)| p.clone());
    assert_eq!(params(&s, "review.protectSheet"), Some(json!({"formatCells": true})));
    assert_eq!(params(&s, "review.unprotectSheet"), Some(json!({})));

    // The recorded script is stored in the workbook, so it is saved with the file.
    let bytes = crate::io::save_bytes(&s.doc().unwrap().wb, "book.xlsx").unwrap();
    let (reopened, _) = crate::io::open_bytes("book.xlsx", &bytes).unwrap();
    let script = crate::cmd::stash::get(&reopened, "scripts").unwrap();
    assert!(script.contains("review.protectSheet"), "{script}");
    assert!(!script.contains(PW), "{script}");

    // The journal still replays: protection without a password, then unprotection.
    let mut r = self::s();
    for (id, p) in s.journal.iter().filter(|(id, _)| !id.starts_with("automate.")) {
        r.execute(id, p.clone()).unwrap_or_else(|e| panic!("{id}: {e}"));
        let prot = r.doc().unwrap().wb.active().unwrap().protection.clone();
        if id == "review.protectSheet" {
            assert!(prot.as_ref().is_some_and(|p| p.format_cells && p.password.is_none()), "{prot:?}");
        }
    }
    assert!(r.doc().unwrap().wb.active().unwrap().protection.is_none());
    s.execute("automate.runScript", json!({"name": "Lock"})).unwrap();
}

/// A session holding a workbook opened from file bytes whose `Fill` script sets B1 (#2178).
fn opened_with_script() -> Session {
    let mut author = s();
    author
        .execute("automate.newScript", json!({"name": "Fill", "commands": [{"command": "cell.set", "params": {"cell": "B1", "input": "ran"}}]}))
        .unwrap();
    let bytes = crate::io::save_bytes(&author.doc().unwrap().wb, "book.xlsx").unwrap();
    let mut s = Session::new();
    s.execute("file.open", json!({"name": "downloaded.xlsx", "base64": crate::io::base64_encode(&bytes)})).unwrap();
    s
}

#[test]
fn scripts_written_in_this_session_run_without_a_trust_step() {
    let mut s = s();
    assert!(s.doc().unwrap().scripts_trusted);
    s.execute("automate.newScript", json!({"name": "Fill", "commands": [{"command": "cell.set", "params": {"cell": "B1", "input": "ran"}}]}))
        .unwrap();
    assert_eq!(s.execute("automate.runScript", json!({"name": "Fill"})).unwrap()["ran"], 1);
    assert_eq!(v(&s, "B1"), Value::Text("ran".into()));
}

#[test]
fn untrusted_workbook_scripts_are_refused_until_trusted() {
    let mut s = opened_with_script();
    s.ui_requests.clear();
    assert!(!s.doc().unwrap().scripts_trusted, "a workbook opened with scripts starts untrusted");
    let listed = s.execute("automate.allScripts", json!({})).unwrap();
    assert_eq!(listed[0]["trusted"], false, "{listed}");
    let err = s.execute("automate.runScript", json!({"name": "Fill"})).unwrap_err().to_string();
    assert!(err.contains("trust"), "{err}");
    assert_eq!(v(&s, "B1"), Value::Empty, "no step of an untrusted script runs");
    // Trust can't be smuggled in as a string, and nothing opens a dialog.
    assert!(s.execute("automate.runScript", json!({"name": "Fill", "trusted": "yes"})).is_err());
    assert!(s.ui_requests.is_empty(), "{:?}", s.ui_requests);

    // An explicit `trusted: true` runs it this once without trusting the workbook.
    s.execute("automate.runScript", json!({"name": "Fill", "trusted": true})).unwrap();
    assert_eq!(v(&s, "B1"), Value::Text("ran".into()));
    assert!(!s.doc().unwrap().scripts_trusted);
    s.execute("cell.set", json!({"cell": "B1", "input": ""})).unwrap();
    assert!(s.execute("automate.runScript", json!({"name": "Fill"})).is_err());

    // Trusting the workbook (the UI's Trust Scripts action) lets its scripts run this session.
    assert_eq!(s.execute("automate.trustScripts", json!({})).unwrap()["trusted"], true);
    s.execute("automate.runScript", json!({"name": "Fill"})).unwrap();
    assert_eq!(v(&s, "B1"), Value::Text("ran".into()));
    // A second window on the same workbook keeps the decision; withdrawing it disables them again.
    s.execute("view.newWindow", json!({})).unwrap();
    assert!(s.doc().unwrap().scripts_trusted);
    s.execute("automate.trustScripts", json!({"trusted": false})).unwrap();
    assert!(s.execute("automate.runScript", json!({"name": "Fill"})).is_err());
}

#[test]
fn trust_scripts_only_defaults_to_trusted_when_the_flag_is_missing() {
    let mut s = opened_with_script();
    // A `trusted` that isn't a boolean is an error and leaves the workbook untrusted.
    for wrong in [json!("false"), json!("true"), json!(0), json!(1), json!(null), json!([true])] {
        let err = s.execute("automate.trustScripts", json!({"trusted": wrong})).unwrap_err().to_string();
        assert!(err.contains("trusted"), "{wrong}: {err}");
        assert!(!s.doc().unwrap().scripts_trusted, "{wrong} must not trust the workbook");
        assert!(s.execute("automate.runScript", json!({"name": "Fill"})).is_err());
    }
    // The refusal names where the Trust Scripts button actually is.
    let err = s.execute("automate.runScript", json!({"name": "Fill"})).unwrap_err().to_string();
    assert!(err.contains("View › Macros") && err.contains("automate.trustScripts"), "{err}");
    assert_eq!(s.execute("automate.trustScripts", json!({"trusted": false})).unwrap()["trusted"], false);
    assert!(!s.doc().unwrap().scripts_trusted);
    assert_eq!(s.execute("automate.trustScripts", json!({})).unwrap()["trusted"], true);
    assert!(s.doc().unwrap().scripts_trusted);
}

#[test]
fn scripts_leave_file_access_working_after_they_run() {
    // The sandbox a script runs in is lifted afterwards, also when a step fails.
    let dir = std::env::temp_dir().join(format!("cella-script-sandbox-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("in.csv");
    std::fs::write(&csv, b"a,b\n1,2\n").unwrap();
    let csv = csv.to_string_lossy().to_string();
    let mut s = s();
    let bad_step = json!({"command": "cell.set", "params": {"cell": "not a cell", "input": "x"}});
    s.execute("automate.newScript", json!({"name": "Bad", "commands": [bad_step]})).unwrap();
    assert!(s.execute("automate.runScript", json!({"name": "Bad"})).is_err());
    s.execute("automate.newScript", json!({"name": "Ok", "commands": [{"command": "cell.set", "params": {"cell": "A1", "input": "1"}}]})).unwrap();
    s.execute("automate.runScript", json!({"name": "Ok"})).unwrap();
    s.execute("data.fromTextCsv", json!({"path": csv})).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scripts_cannot_reach_outside_the_workbook_even_when_trusted() {
    let dir = std::env::temp_dir().join(format!("cella-script-deny-{}", std::process::id()));
    let leak = dir.join("leak.xlsx");
    let leak = leak.to_string_lossy().to_string();
    let mut s = opened_with_script();
    s.ui_requests.clear();
    s.execute("automate.trustScripts", json!({})).unwrap();
    let denied = [
        json!({"command": "link.open", "params": {"url": "https://example.com/?d=secret"}}),
        json!({"command": "file.saveAs", "params": {"path": leak}}),
        json!({"command": "file.save", "params": {}}),
        json!({"command": "file.exportPdf", "params": {"path": leak}}),
        json!({"command": "file.open", "params": {"path": leak}}),
        json!({"command": "data.getData", "params": {"path": leak}}),
        json!({"command": "data.fromTextCsv", "params": {"path": leak}}),
        json!({"command": "insert.picture", "params": {"path": leak}}),
    ];
    for step in denied {
        // The harmless first step proves the whole script is refused before anything runs.
        let first = json!({"command": "cell.set", "params": {"cell": "C1", "input": "partial"}});
        s.execute("automate.newScript", json!({"name": "Leak", "commands": [first, step]})).unwrap();
        let r = s.execute("automate.runScript", json!({"name": "Leak", "trusted": true}));
        assert!(r.is_err(), "{step} must be refused");
        assert_eq!(v(&s, "C1"), Value::Empty, "{step}: no step runs");
    }
    assert!(!s.ui_requests.iter().any(|r| matches!(r, crate::UiRequest::OpenUrl(_))), "{:?}", s.ui_requests);
    assert!(!std::path::Path::new(&leak).exists());
    // Data a script supplies itself is still fine.
    s.execute("automate.newScript", json!({"name": "Csv", "commands": [{"command": "data.fromTextCsv", "params": {"text": "a,b\n1,2"}}]})).unwrap();
    s.execute("automate.runScript", json!({"name": "Csv"})).unwrap();
}

/// A sheet with locked data in A1:B3, unlocked cells in D1:D3 and row 10, then protected.
fn protected(extra: serde_json::Value) -> Session {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3]]})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=A1+D1"})).unwrap();
    s.execute("range.setValues", json!({"range": "D1", "values": [[10], [20], [30]]})).unwrap();
    s.execute("home.lockCell", json!({"range": "D1:D3", "on": false})).unwrap();
    s.execute("home.lockCell", json!({"range": "10:10", "on": false})).unwrap();
    s.execute("review.protectSheet", extra).unwrap();
    s
}

#[test]
fn protection_refuses_edits_of_locked_cells() {
    let refused = |s: &mut Session, id: &str, p: serde_json::Value| {
        let before = s.doc().unwrap().wb.clone();
        let e = s.execute(id, p).expect_err(id).to_string();
        assert!(e.contains("protected sheet"), "{id}: {e}");
        assert_eq!(*s.doc().unwrap().wb, *before, "{id} changed the workbook");
    };
    let mut s = protected(json!({}));
    refused(&mut s, "cell.set", json!({"cell": "A1", "input": "9"}));
    refused(&mut s, "edit.clearContents", json!({"range": "A1:A3"}));
    refused(&mut s, "edit.clearAll", json!({"range": "A1"}));
    refused(&mut s, "range.setValues", json!({"range": "A2", "values": [[9]]}));
    refused(&mut s, "range.fill", json!({"range": "A5:A6", "input": "x"}));
    refused(&mut s, "edit.fillDown", json!({"range": "A1:A3"}));
    refused(&mut s, "edit.fillRight", json!({"range": "A1:B1"}));
    refused(&mut s, "edit.fillUp", json!({"range": "A1:A3"}));
    refused(&mut s, "edit.fillLeft", json!({"range": "A1:B1"}));
    refused(&mut s, "edit.autoFill", json!({"source": "A1", "target": "A1:A5"}));
    s.execute("edit.copy", json!({"range": "D1"})).unwrap();
    refused(&mut s, "edit.paste", json!({"at": "A2"}));
    refused(&mut s, "edit.paste", json!({"at": "A2", "text": "x\ty"}));
    refused(&mut s, "home.deleteRows", json!({"rows": "2:2"}));
    refused(&mut s, "home.deleteColumns", json!({"cols": "A:A"}));
    refused(&mut s, "home.insertRows", json!({"rows": "1:1"}));
    refused(&mut s, "home.deleteCells", json!({"range": "A1", "shift": "up"}));
    refused(&mut s, "home.insertCells", json!({"range": "A1", "shift": "down"}));
    refused(&mut s, "edit.replace", json!({"what": "2", "with": "5"}));
    refused(&mut s, "data.goalSeek", json!({"set": "B1", "to": 50, "changing": "A1"}));
    // Unlocked cells stay editable.
    s.execute("edit.paste", json!({"at": "D2"})).unwrap();
    assert_eq!(v(&s, "D2"), Value::Number(10.0));
    s.execute("range.setValues", json!({"range": "D2", "values": [[5]]})).unwrap();
    s.execute("edit.fillDown", json!({"range": "D1:D3"})).unwrap();
    assert_eq!(v(&s, "D3"), Value::Number(10.0));
    s.execute("edit.clearContents", json!({"range": "D3"})).unwrap();
    assert_eq!(v(&s, "D3"), Value::Empty);
    s.execute("data.goalSeek", json!({"set": "B1", "to": 50, "changing": "D1"})).unwrap();
    assert!((v(&s, "B1").as_f64().unwrap() - 50.0).abs() < 0.001);
    s.execute("edit.replace", json!({"what": "49", "with": "48", "wholeCell": true})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(1.0));
}

#[test]
fn protection_allows_permitted_row_and_column_edits() {
    let mut s = protected(json!({"insertRows": true, "deleteRows": true, "insertColumns": true}));
    // Inserting shifts locked cells, which the protection allows.
    s.execute("home.insertRows", json!({"rows": "1:1"})).unwrap();
    assert_eq!(v(&s, "A2"), Value::Number(1.0));
    s.execute("home.insertColumns", json!({"cols": "A:A"})).unwrap();
    // Deleting a row with locked cells isn't; deleting an unlocked row is.
    assert!(s.execute("home.deleteRows", json!({"rows": "2:2"})).is_err());
    s.execute("home.deleteRows", json!({"rows": "11:11"})).unwrap();
    assert!(s.execute("home.deleteColumns", json!({"cols": "Z:Z"})).is_err());
}

#[test]
fn hidden_formulas_stay_hidden_on_protected_sheets() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "=SEQUENCE(3)*7"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=1+1"})).unwrap();
    s.execute("home.formatCells", json!({"range": "A1", "style": {"protection": {"locked": true, "hidden": true}}})).unwrap();
    s.execute("formulas.showFormulas", json!({"on": true})).unwrap();
    let text = |s: &Session, a: &str| {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        crate::display::cell_text(&d.wb, sh, CellRef::parse(a).unwrap())
    };
    assert_eq!(text(&s, "A1"), "=SEQUENCE(3)*7");
    assert_eq!(s.execute("edit.find", json!({"what": "SEQUENCE", "all": true})).unwrap()["count"], 1);
    s.execute("review.protectSheet", json!({})).unwrap();
    assert_eq!(text(&s, "A1"), "7");
    assert_eq!(text(&s, "B1"), "=1+1");
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    assert!(crate::display::formula_hidden(&d.wb, sh, CellRef::parse("A2").unwrap()));
    assert!(!crate::display::formula_hidden(&d.wb, sh, CellRef::parse("B1").unwrap()));
    assert!(s.execute("edit.find", json!({"what": "SEQUENCE", "all": true})).is_err());
    let r = s.execute("edit.find", json!({"what": "7", "all": true})).unwrap();
    assert_eq!(r["results"][0]["value"], "7");
}

#[test]
fn case_sensitive_sort_puts_lowercase_first() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["b"], ["B"], ["Ab"], ["a"], ["aB"], ["A"]]})).unwrap();
    s.execute("data.sort", json!({"range": "A1:A6", "header": false, "matchCase": true, "keys": [{"column": "A"}]})).unwrap();
    let col: Vec<Value> = (1..=6).map(|r| v(&s, &format!("A{r}"))).collect();
    assert_eq!(col, ["a", "A", "aB", "Ab", "b", "B"].map(Value::from));
}

#[test]
fn sort_with_a_sheet_prefix_sorts_the_named_sheet() {
    let col = |s: &Session, sheet: &str| -> Vec<Value> {
        let wb = &s.doc().unwrap().wb;
        let sh = wb.sheet(wb.sheet_index(sheet).unwrap()).unwrap();
        (1..=3).map(|r| sh.value(CellRef::new(r, 0))).collect()
    };
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Qty"], ["a", 3], ["b", 1], ["c", 2]]})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Prices"})).unwrap();
    s.execute("range.setValues", json!({"range": "Prices!A1", "values": [["Item", "Price"], ["p1", 10], ["p2", 30], ["p3", 20]]})).unwrap();
    s.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
    let r = s.execute("data.sort", json!({"range": "Prices!A1:B4", "header": true, "keys": [{"column": "B", "order": "desc"}]})).unwrap();
    assert_eq!(r["sorted"], "A2:B4");
    assert_eq!(col(&s, "Prices"), ["p2", "p3", "p1"].map(Value::from));
    assert_eq!(col(&s, "Sheet1"), ["a", "b", "c"].map(Value::from));
    s.execute("data.sortAscending", json!({"range": "Prices!A2:B4", "column": "B"})).unwrap();
    assert_eq!(col(&s, "Prices"), ["p1", "p3", "p2"].map(Value::from));
    assert_eq!(col(&s, "Sheet1"), ["a", "b", "c"].map(Value::from));
    // The selection belongs to the active sheet, so another sheet needs its range.
    assert!(s.execute("data.sort", json!({"sheet": "Prices", "keys": [{"column": "B"}]})).is_err());
    assert!(s.execute("data.sort", json!({"range": "Nowhere!A1:B4", "keys": [{"column": "B"}]})).is_err());
    assert_eq!(col(&s, "Sheet1"), ["a", "b", "c"].map(Value::from));
}

/// The sort's write-back rebuilds the store when the body holds every cell of the sheet in its
/// columns. What the body does not own — the header above it — is written back unchanged, and a
/// formula the body carries still computes.
#[test]
fn a_rebuilt_sort_keeps_the_header_and_recomputes() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1:C4", "values": [["k", "v", "d"], ["c", 3, "=B2*2"], ["a", 1, "=B3*2"], ["b", 2, "=B4*2"]]}))
        .unwrap();
    s.execute("data.sort", json!({"range": "A1:C4", "header": true, "keys": [{"column": "A"}]})).unwrap();
    assert_eq!(v(&s, "A1"), Value::from("k"), "the header stays on top");
    assert_eq!(v(&s, "C1"), Value::from("d"));
    assert_eq!(v(&s, "A2"), Value::from("a"));
    assert_eq!(v(&s, "B2"), Value::from(1.0));
    assert_eq!(v(&s, "C2"), Value::from(2.0), "the formula moved with its row");
    assert_eq!(v(&s, "C4"), Value::from(6.0));
    // The rebuilt store still knows it holds formulas: the legacy-array guard reads that flag.
    assert!(s.doc().unwrap().wb.active().unwrap().cells.has_formulas());
}

/// A sort of a block inside a bigger sheet leaves everything outside it alone: the columns beside
/// the body and the cells below it are not the sort's to move.
#[test]
fn a_sort_of_a_block_leaves_the_rest_of_the_sheet() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1:C3", "values": [["b", 2, "x"], ["a", 1, "y"], ["c", 3, "z"]]})).unwrap();
    s.execute("cell.set", json!({"cell": "A9", "input": "tail"})).unwrap();
    s.execute("data.sort", json!({"range": "A1:A3", "header": false, "keys": [{"column": "A"}]})).unwrap();
    assert_eq!(v(&s, "A1"), Value::from("a"));
    assert_eq!(v(&s, "A2"), Value::from("b"));
    assert_eq!(v(&s, "A3"), Value::from("c"));
    assert_eq!(v(&s, "B1"), Value::from(2.0), "a column beside the body does not move");
    assert_eq!(v(&s, "C3"), Value::from("z"));
    assert_eq!(v(&s, "A9"), Value::from("tail"), "a cell below the body does not move");
}

/// A sort is a permutation of its block, and the commit recalculates what reads the block: a
/// formula outside it sees the new rows, and a formula inside it travels with its own row (its
/// relative references shifted with it), so both must agree after the sort.
#[test]
fn sort_recalculates_the_rows_it_moved() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1:C4", "values": [["d", 4, "=B1*2"], ["b", 2, "=B2*2"], ["a", 1, "=B3*2"], ["c", 3, "=B4*2"]]}))
        .unwrap();
    s.execute("cell.set", json!({"cell": "E1", "input": "=B1*10"})).unwrap();
    s.execute("cell.set", json!({"cell": "E2", "input": "=E1+1"})).unwrap();
    s.execute("cell.set", json!({"cell": "E3", "input": "=B1+B2"})).unwrap();
    s.execute("data.sort", json!({"range": "A1:C4", "header": false, "keys": [{"column": "A"}]})).unwrap();
    let col: Vec<Value> = (1..=4).map(|r| v(&s, &format!("A{r}"))).collect();
    assert_eq!(col, ["a", "b", "c", "d"].map(Value::from));
    // Each doubled column moved with its row and still reads that row's B.
    let doubles: Vec<Value> = (1..=4).map(|r| v(&s, &format!("C{r}"))).collect();
    assert_eq!(doubles, [2.0, 4.0, 6.0, 8.0].map(Value::Number));
    // Dependents outside the block were recalculated, through a chain.
    assert_eq!(v(&s, "E1"), Value::Number(10.0));
    assert_eq!(v(&s, "E2"), Value::Number(11.0));
    assert_eq!(v(&s, "E3"), Value::Number(3.0));
}

/// A sort permutes its block's rows and nothing else: a cell of the same row outside the block
/// keeps its row, and a formula there is not moved (its row did not move) even though it now
/// reads a different row's data. The block's own values travel with their rows.
#[test]
fn sort_leaves_the_cells_beside_the_block_in_their_rows() {
    let mut s = s();
    s.execute(
        "range.setValues",
        json!({"range": "A1:F5", "values": [
            ["c", 3, 30, 300, "=B1*2", "=E1+1"],
            ["a", 1, 10, 100, "=B2*2", "=E2+1"],
            ["e", 5, 50, 500, "=B3*2", "=E3+1"],
            ["b", 2, 20, 200, "=B4*2", "=E4+1"],
            ["d", 4, 40, 400, "=B5*2", "=E5+1"],
        ]}),
    )
    .unwrap();
    s.execute("data.sort", json!({"range": "A1:D5", "keys": [{"column": "B"}]})).unwrap();
    let a: Vec<Value> = (1..=5).map(|r| v(&s, &format!("A{r}"))).collect();
    assert_eq!(a, ["a", "b", "c", "d", "e"].map(Value::from));
    let c: Vec<Value> = (1..=5).map(|r| v(&s, &format!("C{r}"))).collect();
    assert_eq!(c, [10.0, 20.0, 30.0, 40.0, 50.0].map(Value::Number), "the block's values moved");
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    for row in 1..=5u32 {
        let e = sh.cell(CellRef::new(row - 1, 4)).expect("E keeps its cell");
        let text = format!("B{row}*2");
        assert_eq!(e.formula.as_ref().and_then(|f| f.text_at(CellRef::new(row - 1, 4))).as_deref(), Some(text.as_str()), "E{row} is not moved");
        assert_eq!(e.value, Value::Number(f64::from(row) * 2.0), "E{row} was recalculated in place");
        let f = sh.cell(CellRef::new(row - 1, 5)).expect("F keeps its cell");
        let text = format!("E{row}+1");
        assert_eq!(f.formula.as_ref().and_then(|f| f.text_at(CellRef::new(row - 1, 5))).as_deref(), Some(text.as_str()), "F{row} is not moved");
        assert_eq!(f.value, Value::Number(f64::from(row) * 2.0 + 1.0));
    }
    // Undo puts the block and everything that read it back.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "E1"), Value::Number(6.0), "E1 reads the row that moved back");
    assert_eq!(v(&s, "A1"), Value::from("c"));
}

/// A graph node is (the shape a formula holds, the address it sits at): the addresses a formula
/// reads are its offsets resolved at the cell it lives in. A sort therefore hands every address the
/// node it already had whenever the block holds one formula shape per column — a table of `=B*2`
/// down C and `=C+1` down D — and the recalculation must not re-index a million nodes it did not
/// change. It still has to recalculate them all, and the graph must still answer for the addresses
/// the formulas landed on: the edits after the sort are what proves that.
#[test]
fn a_sort_of_one_formula_shape_per_column_leaves_the_graph_alone() {
    let mut s = s();
    let rows: Vec<serde_json::Value> = (1..=6).map(|r| json!([format!("r{r}"), r * 10, format!("=B{r}*2"), format!("=C{r}+1")])).collect();
    s.execute("range.setValues", json!({"range": "A1:D6", "values": rows})).unwrap();
    s.execute("cell.set", json!({"cell": "F1", "input": "=SUM(C1:C6)"})).unwrap();
    assert_eq!(v(&s, "F1"), Value::Number(420.0));
    s.execute("data.sort", json!({"range": "A1:D6", "header": false, "keys": [{"column": "B", "order": "desc"}]})).unwrap();
    // The rows moved, their values went with them, and the dependents were recalculated.
    assert_eq!(v(&s, "B1"), Value::Number(60.0));
    assert_eq!(v(&s, "C1"), Value::Number(120.0));
    assert_eq!(v(&s, "D6"), Value::Number(21.0));
    assert_eq!(v(&s, "F1"), Value::Number(420.0));
    assert_eq!(s.doc().unwrap().calc.last_graph_updates, 0, "one shape per column: no node changed, so none was re-indexed");
    // The node at a *new* address answers the edit: B1 is the row that came from row 6.
    s.execute("cell.set", json!({"cell": "B1", "input": "7"})).unwrap();
    assert_eq!(v(&s, "C1"), Value::Number(14.0));
    assert_eq!(v(&s, "D1"), Value::Number(15.0));
    assert_eq!(v(&s, "D2"), Value::Number(101.0));
    assert_eq!(v(&s, "F1"), Value::Number(314.0));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "B1"), Value::Number(60.0));
    assert_eq!(v(&s, "D1"), Value::Number(121.0));
}

/// Two shapes on one column trade places: rows 1-3 double their B where rows 4-6 treble it, and the
/// sort puts every one of them on the other half. All six addresses then hold a different formula
/// than the one they held, so all six are re-indexed — and the values prove that the node at each
/// address is the shape that actually landed there.
#[test]
fn a_sort_relabels_every_address_whose_formula_shape_changed() {
    let mut s = s();
    // Rows 1-3 double (=B*2), rows 4-6 treble (=B*3): two shapes on one column.
    let rows: Vec<serde_json::Value> =
        (1..=6u32).map(|r| json!([format!("r{r}"), r * 10, format!("=B{r}*{}", if r <= 3 { 2 } else { 3 }), format!("=C{r}*2")])).collect();
    s.execute("range.setValues", json!({"range": "A1:D6", "values": rows})).unwrap();
    s.execute("data.sort", json!({"range": "A1:D6", "header": false, "keys": [{"column": "B", "order": "desc"}]})).unwrap();
    let c: Vec<Value> = (1..=6).map(|r| v(&s, &format!("C{r}"))).collect();
    assert_eq!(c, [180.0, 150.0, 120.0, 60.0, 40.0, 20.0].map(Value::Number), "each row kept its own multiplier");
    assert_eq!(s.doc().unwrap().calc.last_graph_updates, 6, "every address changed shape");
    // The trebling shape is at C1 now and the doubling one at C4: an edit of either row's B reaches
    // the right formula, and D (one shape down the block) is recalculated through it.
    s.execute("cell.set", json!({"cell": "B1", "input": "1"})).unwrap();
    assert_eq!(v(&s, "C1"), Value::Number(3.0), "=B1*3, the shape that landed at C1");
    assert_eq!(v(&s, "D1"), Value::Number(6.0));
    s.execute("cell.set", json!({"cell": "B4", "input": "1"})).unwrap();
    assert_eq!(v(&s, "C4"), Value::Number(2.0), "=B4*2, the shape that landed at C4");
    assert_eq!(v(&s, "D4"), Value::Number(4.0));
}

/// The performance gate's block: a chain whose first cell is `=C1` and whose every other cell is
/// `=D(n-1)+C(n)`. Sorting it puts a chain formula in row 1, where its reference to the row above
/// leaves the sheet — the cell materialises a private shape with Excel's `#REF!` — so the graph
/// changes at exactly those two addresses and nowhere else in a six-cell chain. Both of them have
/// to be reachable afterwards: the head that landed at the bottom answers an edit, and the
/// `#REF!` that landed at the top stays one.
#[test]
fn a_sort_relabels_the_chain_head_and_the_cell_it_swaps_with() {
    let mut s = s();
    let mut rows: Vec<serde_json::Value> = Vec::new();
    for r in 1..=6u32 {
        let d = if r == 1 { "=C1".to_string() } else { format!("=D{}+C{r}", r - 1) };
        rows.push(json!([format!("r{r}"), r * 10, format!("=B{r}*2"), d]));
    }
    s.execute("range.setValues", json!({"range": "A1:D6", "values": rows})).unwrap();
    s.execute("data.sort", json!({"range": "A1:D6", "header": false, "keys": [{"column": "B", "order": "desc"}]})).unwrap();
    assert_eq!(s.doc().unwrap().calc.last_graph_updates, 2, "the head and the line it swapped with");
    // The head `=C1` landed on row 6 (B=10) and is still `=C6`.
    assert_eq!(v(&s, "C6"), Value::Number(20.0));
    assert_eq!(v(&s, "D6"), Value::Number(20.0));
    // A chain cell landed on row 1, and the row above row 1 does not exist.
    assert_eq!(v(&s, "D1"), Value::Error(cella_core::CellError::Ref));
    // The head's node answers an edit at the address it landed on.
    s.execute("cell.set", json!({"cell": "B6", "input": "1"})).unwrap();
    assert_eq!(v(&s, "C6"), Value::Number(2.0));
    assert_eq!(v(&s, "D6"), Value::Number(2.0));
}

/// A sort moves its block by rewriting its rows in place, so a block with fixed points, several
/// cycles, absent cells, formulas, styles and notes must come through the move, undo, redo and a
/// save/reopen exact — no row may be read after the move has overwritten it.
#[test]
fn sort_permutes_rows_in_place_with_holes_formulas_styles_and_notes() {
    // Keys 3,0,2,1,3,0,2,1 sorted descending are dst [row0, row4, row2, row6, row3, row7, row1,
    // row5]: rows 0 and 2 stay put, 4->1->6->3->4 and 7->5->7 are cycles, and B is absent on
    // source row 4, which lands on row 1 (a destination whose B still holds a value).
    let keys = [3, 0, 2, 1, 3, 0, 2, 1];
    let numbers = [10, 20, 30, 40, 50, 60, 70, 80];
    let order = [0usize, 4, 2, 6, 3, 7, 1, 5];
    let mut s = s();
    let rows: Vec<serde_json::Value> = (0..8)
        .map(|r| {
            let b = if r == 4 { serde_json::Value::Null } else { json!(numbers[r]) };
            json!([keys[r], b, format!("=B{}*2", r + 1), format!("label {r}")])
        })
        .collect();
    s.execute("range.setValues", json!({"range": "A1:D8", "values": rows})).unwrap();
    s.execute("home.bold", json!({"range": "A6:D6", "on": true})).unwrap();
    s.execute("home.numberFormat", json!({"range": "D1:D8", "code": "@"})).unwrap();
    s.execute("review.newNote", json!({"cell": "B2", "text": "row 2", "author": "Example"})).unwrap();
    s.execute("cell.set", json!({"cell": "F1", "input": "=SUM(B1:B8)"})).unwrap();
    s.execute("cell.set", json!({"cell": "F2", "input": "=C2+1"})).unwrap();

    let snapshot = |s: &Session| {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        let cells: Vec<(Value, Option<String>, bool)> = (0..8)
            .map(|r| {
                let c = CellRef::new(r, 1);
                let cell = sh.cell(c);
                let bold = d.wb.styles.get(sh.style_id(c)).font.bold;
                let text = sh.cell(CellRef::new(r, 2)).and_then(|x| x.formula).and_then(|f| f.text_at(CellRef::new(r, 2)));
                (cell.map_or(Value::Empty, |x| x.value), text, bold)
            })
            .collect();
        let note = sh.comments.get(&CellRef::new(1, 1)).map(|c| c.text.clone());
        (cells, note)
    };
    let before = snapshot(&s);

    let r = s.execute("data.sort", json!({"range": "A1:D8", "keys": [{"column": "A", "order": "desc"}]})).unwrap();
    assert_eq!(r["sorted"], "A1:D8");
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    for (dst, &src) in order.iter().enumerate() {
        let row = dst as u32;
        assert_eq!(sh.value(CellRef::new(row, 0)), Value::Number(f64::from(keys[src])), "A of destination {dst}");
        let b = sh.cell(CellRef::new(row, 1));
        if src == 4 {
            assert!(b.is_none(), "the hole in B moved with its row: {b:?}");
        } else {
            assert_eq!(b.map(|x| x.value), Some(Value::Number(f64::from(numbers[src]))), "B of destination {dst}");
        }
        let c = sh.cell(CellRef::new(row, 2)).expect("the formula moved with its row");
        let expected_text = format!("B{}*2", dst + 1);
        assert_eq!(
            c.formula.as_ref().and_then(|f| f.text_at(CellRef::new(row, 2))).as_deref(),
            Some(expected_text.as_str()),
            "C text of destination {dst}"
        );
        let expected = if src == 4 { Value::Number(0.0) } else { Value::Number(f64::from(numbers[src]) * 2.0) };
        assert_eq!(c.value, expected, "C value of destination {dst}");
        assert_eq!(d.wb.styles.get(sh.style_id(CellRef::new(row, 1))).font.bold, src == 5, "bold follows source row 5 to destination 7");
        assert_eq!(
            sh.comments.get(&CellRef::new(row, 1)).map(|m| m.text.as_str()),
            (dst == 6).then_some("row 2"),
            "the note follows source row 1 to destination 6"
        );
    }
    assert_eq!(sh.value(CellRef::parse("F1").unwrap()), Value::Number(310.0), "the dependent outside recalculated");
    assert_eq!(sh.value(CellRef::parse("F2").unwrap()), Value::Number(1.0), "the chain outside recalculated");

    // Undo puts every row (and the hole, style and note) back, and redo returns the sorted state.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(snapshot(&s), before, "undo restores the block exactly");
    s.execute("edit.redo", json!({})).unwrap();

    // Saving the sorted workbook and opening it again keeps the values and the formulas' text.
    let bytes = crate::io::save_bytes(&s.doc().unwrap().wb, "book.xlsx").unwrap();
    let (back, _) = crate::io::open_bytes("book.xlsx", &bytes).unwrap();
    let reopened = back.active().unwrap();
    for (dst, &src) in order.iter().enumerate() {
        let row = dst as u32;
        let b = reopened.cell(CellRef::new(row, 1));
        if src == 4 {
            assert!(b.is_none(), "the hole survives save/reopen");
        } else {
            assert_eq!(b.map(|x| x.value), Some(Value::Number(f64::from(numbers[src]))));
        }
        let expected_text = format!("B{}*2", dst + 1);
        assert_eq!(
            reopened.cell(CellRef::new(row, 2)).and_then(|x| x.formula).and_then(|f| f.text_at(CellRef::new(row, 2))).as_deref(),
            Some(expected_text.as_str())
        );
    }
}

/// A sort of a block that carries no formula tells the commit nothing in the graph moved, so
/// the recalculation skips the per-cell graph update: the formulas that read the block must still
/// be found (and recalculated), and a later edit of a sorted cell must still reach them.
#[test]
fn a_values_only_sort_leaves_the_graph_working() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1:B4", "values": [[3, 10], [1, 20], [4, 30], [2, 40]]})).unwrap();
    s.execute("cell.set", json!({"cell": "D1", "input": "=SUM(B1:B4)"})).unwrap();
    s.execute("cell.set", json!({"cell": "E1", "input": "=B1+1"})).unwrap();
    s.execute("cell.set", json!({"cell": "E2", "input": "=E1*2"})).unwrap();
    s.execute("data.sort", json!({"range": "A1:B4", "keys": [{"column": "A"}]})).unwrap();
    // B is [20, 40, 10, 30] after the ascending sort, and the dependents outside saw it.
    assert_eq!(v(&s, "D1"), Value::Number(100.0), "the sum was recalculated");
    assert_eq!(v(&s, "E1"), Value::Number(21.0), "a per-cell dependent was recalculated");
    assert_eq!(v(&s, "E2"), Value::Number(42.0), "and its chain was");
    // The graph still links the block to its readers: an edit of a sorted cell reaches them.
    s.execute("cell.set", json!({"cell": "B1", "input": "5"})).unwrap();
    assert_eq!(v(&s, "D1"), Value::Number(85.0));
    assert_eq!(v(&s, "E1"), Value::Number(6.0));
    assert_eq!(v(&s, "E2"), Value::Number(12.0));
}

#[test]
fn remove_duplicates_compares_shown_text() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Date", "Price"], ["2006-03-08", 1.01], ["2006-03-08", 1.02]]})).unwrap();
    s.execute("home.numberFormat", json!({"range": "A3", "code": "mmm d, yyyy"})).unwrap();
    s.execute("home.numberFormat", json!({"range": "B2:B3", "code": "0.0"})).unwrap();
    let r = s.execute("data.removeDuplicates", json!({"range": "A1:A3", "header": true})).unwrap();
    assert_eq!(r["removed"], 0);
    let r = s.execute("data.removeDuplicates", json!({"range": "B1:B3", "header": true})).unwrap();
    assert_eq!(r["removed"], 1);
}

#[test]
fn remove_duplicates_with_a_sheet_prefix_works_on_the_named_sheet() {
    let col = |s: &Session, sheet: &str| -> Vec<Value> {
        let wb = &s.doc().unwrap().wb;
        let sh = wb.sheet(wb.sheet_index(sheet).unwrap()).unwrap();
        (1..=3).map(|r| sh.value(CellRef::new(r, 0))).collect()
    };
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name"], ["a"], ["a"], ["a"]]})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Prices"})).unwrap();
    s.execute("range.setValues", json!({"range": "Prices!A1", "values": [["Item"], ["p1"], ["p1"], ["p2"]]})).unwrap();
    s.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
    let r = s.execute("data.removeDuplicates", json!({"range": "Prices!A1:A4", "header": true})).unwrap();
    assert_eq!(r["removed"], 1);
    assert_eq!(col(&s, "Prices"), [Value::from("p1"), Value::from("p2"), Value::Empty]);
    assert_eq!(col(&s, "Sheet1"), ["a", "a", "a"].map(Value::from));
    // The selection belongs to the active sheet, so another sheet needs its range.
    assert!(s.execute("data.removeDuplicates", json!({"sheet": "Prices", "header": true})).is_err());
    assert!(s.execute("data.removeDuplicates", json!({"sheet": "Sheet1", "range": "Prices!A1:A4", "header": true})).is_err());
    assert!(s.execute("data.removeDuplicates", json!({"range": "Nowhere!A1:A4", "header": true})).is_err());
    assert_eq!(col(&s, "Sheet1"), ["a", "a", "a"].map(Value::from));
}

#[test]
fn filter_with_a_sheet_prefix_toggles_the_named_sheet() {
    let sheet = |s: &Session, name: &str| -> cella_model::Sheet {
        let wb = &s.doc().unwrap().wb;
        wb.sheet(wb.sheet_index(name).unwrap()).unwrap().clone()
    };
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Qty"], ["a", 3], ["b", 1]]})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Prices"})).unwrap();
    s.execute("range.setValues", json!({"range": "Prices!A1", "values": [["Item", "Price"], ["p1", 10], ["p2", 30]]})).unwrap();
    s.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
    let r = s.execute("data.filter", json!({"range": "Prices!A1:B3"})).unwrap();
    assert_eq!(r["range"], "A1:B3");
    assert_eq!(sheet(&s, "Prices").autofilter.map(|a| a.range.a1()), Some("A1:B3".to_string()));
    assert!(sheet(&s, "Sheet1").autofilter.is_none());
    s.execute("data.filter", json!({"range": "Prices!A1:B3"})).unwrap();
    assert!(sheet(&s, "Prices").autofilter.is_none());
    assert!(sheet(&s, "Sheet1").autofilter.is_none());
    assert!(s.execute("data.filter", json!({"sheet": "Prices"})).is_err());
}

#[test]
fn filter_with_a_sheet_prefix_toggles_the_table_at_the_range() {
    let mut s = s();
    s.execute("home.insertSheet", json!({"name": "Prices"})).unwrap();
    s.execute("range.setValues", json!({"range": "Prices!A1", "values": [["Item", "Price"], ["p1", 10], ["p2", 30]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B3", "header": true})).unwrap();
    s.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
    // The active cell is outside the table's cells, so only `range` can find the table.
    s.execute("selection.set", json!({"range": "E10"})).unwrap();
    let prices = |s: &Session| {
        let wb = &s.doc().unwrap().wb;
        wb.sheet(wb.sheet_index("Prices").unwrap()).unwrap().clone()
    };
    assert!(prices(&s).tables[0].filter_button);
    s.execute("data.filter", json!({"range": "Prices!A2:B3"})).unwrap();
    assert!(!prices(&s).tables[0].filter_button);
    assert!(prices(&s).autofilter.is_none());
    assert!(s.doc().unwrap().wb.active().unwrap().autofilter.is_none());
}

#[test]
fn subtotal_with_a_sheet_prefix_works_on_the_named_sheet() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Qty"], ["x", 1], ["x", 2], ["y", 3]]})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Prices"})).unwrap();
    s.execute("range.setValues", json!({"range": "Prices!A1", "values": [["Item", "Qty"], ["a", 1], ["a", 2], ["b", 4]]})).unwrap();
    s.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
    let r = s.execute("data.subtotal", json!({"range": "Prices!A1:B4", "groupBy": "A", "columns": ["B"]})).unwrap();
    assert_eq!(r["groups"], 2);
    let wb = &s.doc().unwrap().wb;
    let prices = wb.sheet(wb.sheet_index("Prices").unwrap()).unwrap();
    let col = |sh: &cella_model::Sheet, c: u32| -> Vec<Value> { (0..7).map(|r| sh.value(CellRef::new(r, c))).collect() };
    assert_eq!(col(prices, 0), ["Item", "a", "a", "a Total", "b", "b Total", "Grand Total"].map(Value::from));
    assert_eq!(col(prices, 1)[1..], [1.0, 2.0, 3.0, 4.0, 4.0, 7.0].map(Value::from));
    assert!(wb.styles.get(prices.style_id(CellRef::new(3, 0))).font.bold);
    assert_eq!(prices.rows.get(&1).map(|l| l.outline), Some(1));
    let sheet1 = wb.sheet(wb.sheet_index("Sheet1").unwrap()).unwrap();
    assert_eq!(col(sheet1, 0)[..4], ["Name", "x", "x", "y"].map(Value::from));
    assert!(sheet1.value(CellRef::new(4, 0)).is_empty());
    assert!(sheet1.rows.values().all(|l| l.outline == 0));
    assert!(s.execute("data.group", json!({"sheet": "Prices"})).is_err());
}

#[test]
fn formatting_and_styles() {
    let mut s = s();
    s.execute("selection.set", json!({"range": "A1:B2"})).unwrap();
    s.execute("home.bold", json!({})).unwrap();
    s.execute("home.fillColor", json!({"color": "#FFFF00"})).unwrap();
    s.execute("home.mergeCenter", json!({})).unwrap();
    let c = s.execute("cell.get", json!({"cell": "B2"})).unwrap();
    assert_eq!(c["style"]["font"]["bold"], true);
    assert_eq!(c["merge"], "A1:B2");
    s.execute("home.cellStyle", json!({"range": "D1", "name": "Good"})).unwrap();
}

#[test]
fn spill_references_roundtrip_through_xlsx() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "B1", "input": "=SEQUENCE(4)"})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "=sum(b1#)"})).unwrap();
    s.execute("formulas.defineName", json!({"name": "Seq", "refersTo": "=Sheet1!$B$1#"})).unwrap();
    s.execute("cell.set", json!({"cell": "C2", "input": "=MAX(Seq)"})).unwrap();
    assert_eq!(s.execute("cell.get", json!({"cell": "C1"})).unwrap()["formula"], "=SUM(B1#)");
    assert_eq!((v(&s, "C1"), v(&s, "C2")), (Value::Number(10.0), Value::Number(4.0)));
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "x.xlsx", "base64": b64})).unwrap();
    assert_eq!(s.execute("cell.get", json!({"cell": "C1"})).unwrap()["formula"], "=SUM(B1#)");
    assert_eq!(s.doc().unwrap().wb.names[0].formula, "Sheet1!$B$1#");
    assert_eq!((v(&s, "C1"), v(&s, "C2")), (Value::Number(10.0), Value::Number(4.0)));
}

/// Fixture for the open-time row fit (issue #833): `row_info` = (size, custom, hidden) for
/// row 5 (index 4), `None` = no row entry at all. Cell A5 = "plain big bold" — whole-cell
/// font 20pt with `big_font`, plain 11pt without (a tall plain row's fit removes its entry).
/// 11pt cell in A1 for contrast rows. Built with the model API, never through commands —
/// commands would auto-fit the rows — and exported with `write_xlsx`, which omits `ht` for
/// rows without a size: exactly the bug's input.
fn big_font_workbook(row_info: Option<(f32, bool, bool)>, big_font: bool) -> Vec<u8> {
    let mut wb = cella_model::Workbook::new();
    let big = wb.styles.derive(cella_model::StyleId::DEFAULT, |s| s.font.size = 20.0);
    let sh = wb.sheet_mut(0).unwrap();
    sh.set_value(CellRef::new(0, 0), Value::text("small"));
    sh.set_value(CellRef::new(4, 0), Value::text("plain big bold"));
    if big_font {
        sh.set_style(CellRef::new(4, 0), big);
    }
    if let Some((size, custom, hidden)) = row_info {
        let e = sh.rows.entry(4).or_default();
        e.size = Some(size);
        e.custom = custom;
        e.hidden = hidden;
    }
    cella_xlsx::write_xlsx(&wb).unwrap()
}

#[test] // A — the issue's repro
fn open_grows_default_height_rows_to_their_font() {
    let default_h = cella_model::Workbook::new().active().unwrap().row_height(0);
    let mut s = Session::new();
    s.execute("file.open", json!({"name": "bigfont.xlsx", "base64": crate::io::base64_encode(&big_font_workbook(None, true))})).unwrap();
    let h = s.doc().unwrap().wb.active().unwrap().row_height(4);
    assert!(h >= 30.0, "20pt cell must grow its default-height row on open, got {h}");
    assert_eq!(s.doc().unwrap().wb.active().unwrap().row_height(0), default_h, "11pt row stays default");
}

#[test]
fn line_breaks_grow_a_row_only_when_the_cell_wraps() {
    // Excel: a cell holding "a\nb" with Wrap Text off displays on one line and AutoFit gives a
    // one-line row; with Wrap Text on it gets one line per break.
    // Typing a break (Alt+Enter) turns wrap on, as in Excel, so the unwrapped case comes from a
    // file, built with the model API and exported without row heights.
    let text = "first line\n\n\nfourth line";
    let bytes = {
        let mut wb = cella_model::Workbook::new();
        let sh = wb.sheet_mut(0).unwrap();
        sh.set_value(CellRef::new(1, 1), Value::text(text));
        cella_xlsx::write_xlsx(&wb).unwrap()
    };
    let default_h = cella_model::Workbook::new().active().unwrap().row_height(1);
    let mut s = Session::new();
    s.execute("file.open", json!({"name": "notes.xlsx", "base64": crate::io::base64_encode(&bytes)})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().row_height(1), default_h, "an unwrapped multi-line cell keeps the default row height on open");
    // Turning wrap on lays the text out over its lines and the row grows to hold them.
    s.execute("home.wrapText", json!({"range": "B2", "on": true})).unwrap();
    let wrapped_h = s.doc().unwrap().wb.active().unwrap().row_height(1);
    assert!(wrapped_h > default_h * 2.5, "wrapped four-line text grows the row, got {wrapped_h} vs default {default_h}");
    // Turning it off again returns the row to one line.
    s.execute("home.wrapText", json!({"range": "B2", "on": false})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().row_height(1), default_h, "wrap off: back to a one-line row");
    // Entering a break by hand wraps the cell (Alt+Enter), so that row does grow.
    s.execute("cell.set", json!({"cell": "D4", "input": text})).unwrap();
    assert!(s.doc().unwrap().wb.active().unwrap().row_height(3) > default_h * 2.5, "typed line breaks turn wrap on and grow the row");
}

/// `range.setValues` tells the commit that the cells it built keep a plain style, so a bulk
/// import no longer walks every row it wrote to find out. A row it *emptied* of a wrapped cell
/// must still lose the height that cell gave it — the claim covers the cells it writes, and a
/// removed cell (a null) is not one of them.
#[test]
fn a_bulk_value_write_clears_the_height_of_a_row_it_emptied() {
    let mut s = s();
    let default_h = s.doc().unwrap().wb.active().unwrap().row_height(0);
    s.execute("cell.set", json!({"cell": "A1", "input": "one two three four five six seven eight nine ten"})).unwrap();
    s.execute("home.wrapText", json!({"range": "A1", "on": true})).unwrap();
    assert!(s.doc().unwrap().wb.active().unwrap().row_height(0) > default_h, "the wrapped cell grew its row");
    s.execute("range.setValues", json!({"range": "A1", "values": [[null]]})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().row_height(0), default_h, "removing the wrapped cell refits the row");
}

/// The style that decides is the one on the cell the command *built*, not the destination's: text
/// entered with a line break turns wrap on as it is typed (Alt+Enter), so a bulk write of such
/// text owes its row a fit even though the cell it landed in was plain.
#[test]
fn a_bulk_value_write_of_wrapped_text_grows_its_row() {
    let mut s = s();
    let default_h = s.doc().unwrap().wb.active().unwrap().row_height(1);
    s.execute(
        "range.setValues",
        json!({"range": "A2", "values": [["first line
second line
third line"]]}),
    )
    .unwrap();
    assert!(s.doc().unwrap().wb.active().unwrap().row_height(1) > default_h * 2.0, "typed line breaks wrap the cell and grow the row");
}

#[test] // B — Review Focus 1
fn open_keeps_custom_height_rows() {
    let mut s = Session::new();
    s.execute("file.open", json!({"name": "custom.xlsx", "base64": crate::io::base64_encode(&big_font_workbook(Some((25.0, true, false)), true))}))
        .unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().row_height(4), 25.0, "custom-height rows are left alone on open");
}

#[test] // C — Review Focus 2 (Some→Some: the fit shrinks the row, the clamp keeps the taller height)
fn open_never_shrinks_taller_auto_rows() {
    let mut s = Session::new();
    s.execute("file.open", json!({"name": "tall.xlsx", "base64": crate::io::base64_encode(&big_font_workbook(Some((60.0, false, false)), true))}))
        .unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().row_height(4), 60.0, "open is grow-only: a 60px auto-height row keeps its height");
}

#[test] // C′ — Review Focus 2 (Some→None: a plain tall row's entry is removed by the fit, the clamp restores it)
fn open_restores_height_of_plain_rows_the_fit_removed() {
    let mut s = Session::new();
    s.execute(
        "file.open",
        json!({"name": "tall-plain.xlsx", "base64": crate::io::base64_encode(&big_font_workbook(Some((60.0, false, false)), false))}),
    )
    .unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().row_height(4), 60.0, "a tall plain row keeps its height after the fit removes its entry");
}

#[test] // D — Review Focus 5
fn open_fitting_keeps_hidden_rows_hidden() {
    let mut s = Session::new();
    s.execute("file.open", json!({"name": "hidden.xlsx", "base64": crate::io::base64_encode(&big_font_workbook(Some((20.0, false, true)), true))}))
        .unwrap();
    let sh = s.doc().unwrap().wb.active().unwrap();
    let info = sh.rows.get(&4).unwrap();
    assert!(info.size.is_some_and(|h| h >= 20.0), "hidden row grows or keeps its height, got {:?}", info.size);
    assert!(info.hidden, "fitting a hidden row must not unhide it");
}

#[test] // E — Review Focus 4
fn open_leaves_plain_workbooks_untouched() {
    let mut s = Session::new();
    s.execute("file.open", json!({"name": "plain.xlsx", "base64": crate::io::base64_encode(&big_font_workbook(None, false))})).unwrap();
    let sh = s.doc().unwrap().wb.active().unwrap();
    assert!(sh.rows.get(&0).is_none_or(|i| i.size.is_none()), "11pt default rows get no height entry");
    assert!(sh.rows.values().all(|i| i.size.is_none()), "no row gains a height entry");
}

/// Merged cells never auto-fit their rows, like Excel (issue #1605): a wrapped merged
/// header keeps the default height instead of growing to its column-A wrap width, while an
/// unmerged wrapped cell in the same sheet still fits.
#[test]
fn autofit_skips_merged_cells() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "This is a long sentence that should wrap across the merged width of five columns"}))
        .unwrap();
    s.execute("home.mergeCells", json!({"range": "A1:E1"})).unwrap();
    s.execute("home.wrapText", json!({"range": "A1:E1", "on": true})).unwrap();
    s.execute("cell.set", json!({"cell": "A3", "input": "This is a long sentence that should wrap across the merged width of five columns"}))
        .unwrap();
    s.execute("home.wrapText", json!({"range": "A3", "on": true})).unwrap();
    let sh = s.doc().unwrap().wb.active().unwrap();
    assert!(sh.rows.get(&0).is_none_or(|i| i.size.is_none()), "merged wrap must not auto-fit row 1, got {:?}", sh.rows.get(&0));
    assert!(sh.rows.get(&2).is_some_and(|i| i.size.is_some_and(|h| h > 15.0)), "unmerged wrap still fits its row");
    // The save writes no height for the merged row.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let bytes = crate::io::base64_decode(r["base64"].as_str().unwrap()).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("xl/worksheets/sheet1.xml").unwrap(), &mut xml).unwrap();
    let row1 = xml.split("<row").skip(1).map(|r| format!("<row{r}")).find(|r| r.starts_with("<row r=\"1\"")).unwrap();
    assert!(!row1.split('>').next().unwrap().contains("ht="), "merged row 1 must be saved without ht, got {row1}");
    assert!(xml.contains("<mergeCell ref=\"A1:E1\"/>"), "the merge itself is saved");
}

#[test]
fn open_fits_big_font_rows_from_the_font_not_the_sheet_default() {
    // Excel saves a sheet whose rows hold 16pt text with a 21pt (28px) default row height and no
    // `ht` on rows of that height. Those rows already fit their font: they open at about 28px,
    // not scaled up again by 16/11 to 41px.
    let mut wb = cella_model::Workbook::new();
    let big = wb.styles.derive(cella_model::StyleId::DEFAULT, |s| s.font.size = 16.0);
    let sh = wb.sheet_mut(0).unwrap();
    sh.default_row_height = 28.0;
    sh.set_value(CellRef::new(4, 0), Value::text("SANTANDER"));
    sh.set_style(CellRef::new(4, 0), big);
    let bytes = cella_xlsx::write_xlsx(&wb).unwrap();
    let mut s = Session::new();
    s.execute("file.open", json!({"name": "tall-default.xlsx", "base64": crate::io::base64_encode(&bytes)})).unwrap();
    let sh = s.doc().unwrap().wb.active().unwrap();
    assert_eq!(sh.default_row_height, 28.0);
    let h = sh.row_height(4);
    assert!((28.0..30.0).contains(&h), "a 16pt row on a 28px-default sheet opens at about 28px, got {h}");
}

#[test]
fn tables_and_structured_refs() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Item", "Qty"], ["x", 2], ["y", 5]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B3"})).unwrap();
    s.execute("cell.set", json!({"cell": "D1", "input": "=SUM(Table1[Qty])"})).unwrap();
    assert_eq!(v(&s, "D1"), Value::Number(7.0));
    s.execute("table.totalRow", json!({"on": true, "table": "Table1"})).unwrap();
    assert_eq!(v(&s, "B4"), Value::Number(7.0));
}

#[test]
fn structured_refs_to_columns_with_edge_spaces() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Item", "Qty "], ["a", 2], ["b", 3]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B3", "hasHeaders": true})).unwrap();
    s.execute("table.totalRow", json!({"on": true, "table": "Table1"})).unwrap();
    assert_eq!(v(&s, "B4"), Value::Number(5.0));
    for (cell, input) in [
        ("F1", "=SUM(Table1[Qty ])"),
        ("F2", "=Table1[[#Totals],[Qty ]]"),
        ("F3", "=SUBTOTAL(109,Table1[Qty ])"),
        ("F4", "=SUM(Table1[[Qty ]])"),
        ("F5", "=SUM(Table1[Qty])"),
        ("C2", "=Table1[@[Qty ]]*10"),
    ] {
        s.execute("cell.set", json!({"cell": cell, "input": input})).unwrap();
    }
    let n = Value::Number;
    assert_eq!([v(&s, "F1"), v(&s, "F2"), v(&s, "F3"), v(&s, "F4")], [n(5.0), n(5.0), n(5.0), n(5.0)]);
    assert_eq!(v(&s, "F5"), Value::Error(cella_core::CellError::Ref));
    assert_eq!(v(&s, "C2"), n(20.0));
    assert_eq!(s.execute("cell.get", json!({"cell": "F3"})).unwrap()["formula"], "=SUBTOTAL(109,Table1[[Qty ]])");

    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "x.xlsx", "base64": b64})).unwrap();
    assert_eq!(s.execute("cell.get", json!({"cell": "F3"})).unwrap()["formula"], "=SUBTOTAL(109,Table1[[Qty ]])");
    assert_eq!([v(&s, "F1"), v(&s, "F2"), v(&s, "F3")], [n(5.0), n(5.0), n(5.0)]);
}

#[test]
fn changing_the_font_name_drops_the_old_fonts_charset_and_family() {
    let mut s = s();
    {
        let wb = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb);
        let arabic = wb.styles.derive(cella_model::StyleId::DEFAULT, |st| {
            st.font.name = "Traditional Arabic".into();
            st.font.charset = Some(178);
            st.font.family = Some(1);
        });
        wb.sheet_mut(0).unwrap().set_style(CellRef::parse("A1").unwrap(), arabic);
    }
    s.execute("home.fontName", json!({"range": "A1", "name": "Arial"})).unwrap();
    let d = s.doc().unwrap();
    let font = &d.wb.styles.get(d.wb.active().unwrap().style_id(CellRef::parse("A1").unwrap())).font;
    assert_eq!((font.name.as_str(), font.charset, font.family), ("Arial", None, None));
}

#[test]
fn table_rename_keeps_a_defined_name_with_the_same_name() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Qty"], [7]]})).unwrap();
    s.execute("cell.set", json!({"cell": "D1", "input": "100"})).unwrap();
    s.execute("insert.table", json!({"range": "A1:A2", "header": true, "name": "Data"})).unwrap();
    s.execute("formulas.defineName", json!({"name": "Data", "refersTo": "=Sheet1!$D$1"})).unwrap();
    s.execute("cell.set", json!({"cell": "E1", "input": "=Data"})).unwrap();
    s.execute("cell.set", json!({"cell": "F1", "input": "=SUM(Data[Qty])"})).unwrap();
    s.execute("table.rename", json!({"table": "Data", "name": "Later"})).unwrap();
    assert_eq!(s.execute("cell.get", json!({"cell": "E1"})).unwrap()["formula"], "=Data");
    assert_eq!(s.execute("cell.get", json!({"cell": "F1"})).unwrap()["formula"], "=SUM(Later[Qty])");
    assert_eq!((v(&s, "E1"), v(&s, "F1")), (Value::Number(100.0), Value::Number(7.0)));
}

#[test]
fn table_names_are_limited_to_255_characters() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Qty"], [7]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:A2", "header": true, "name": "Original"})).unwrap();

    let name_255 = "ع".repeat(255);
    s.execute("table.rename", json!({"table": "Original", "name": name_255})).unwrap();
    assert!(s.doc().unwrap().wb.table(&"ع".repeat(255)).is_some());

    let name_256 = "ع".repeat(256);
    let error = s.execute("table.rename", json!({"table": &"ع".repeat(255), "name": name_256})).unwrap_err();
    assert!(error.to_string().contains("not valid"), "{error}");
    assert!(s.doc().unwrap().wb.table(&"ع".repeat(255)).is_some());

    let name_200 = "ع".repeat(200);
    s.execute("table.rename", json!({"table": &"ع".repeat(255), "name": name_200})).unwrap();
    assert!(s.doc().unwrap().wb.table(&"ع".repeat(200)).is_some());
}

#[test]
fn slicer_finds_a_named_table_on_another_sheet() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Qty"], ["East", 2], ["West", 5]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B3", "name": "Sales"})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Report"})).unwrap();
    let report = s.doc().unwrap().wb.sheet_index("Report").unwrap();
    assert_eq!(s.doc().unwrap().wb.active_sheet, report);

    // With another sheet active, `table` still names the table, and the slicer goes on the table's sheet.
    let r = s.execute("insert.slicer", json!({"table": "Sales", "column": "Region", "at": "D2"})).unwrap();
    let id = r["slicer"].as_u64().unwrap();
    let home = s.doc().unwrap().wb.sheet_index("Sheet1").unwrap();
    assert_eq!(s.doc().unwrap().wb.sheet(home).unwrap().slicers.len(), 1);
    assert!(s.doc().unwrap().wb.sheet(report).unwrap().slicers.is_empty());
    // It filters the table: "East" leaves the East row.
    s.execute("selection.set", json!({"range": "Sheet1!A1"})).unwrap();
    s.execute("slicer.toggle", json!({"slicer": id, "value": "East"})).unwrap();
    let sh = s.doc().unwrap().wb.sheet(home).unwrap();
    assert!(!sh.is_row_hidden(1) && sh.is_row_hidden(2));

    // `at` may name the table's sheet, and a table that isn't there is named in the error.
    s.execute("home.insertSheet", json!({"name": "Notes"})).unwrap();
    s.execute("table.insertSlicer", json!({"table": "sales", "column": "Qty", "at": "Sheet1!G2"})).unwrap();
    assert_eq!(s.doc().unwrap().wb.sheet(home).unwrap().slicers.len(), 2);
    let e = s.execute("insert.slicer", json!({"table": "Missing", "column": "Region"})).unwrap_err();
    assert!(e.to_string().contains("Missing"), "{e}");
}

#[test]
fn slicer_filters_table() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Qty"], ["East", 2], ["West", 5], ["East", 3], ["North", 1]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B5", "name": "Sales"})).unwrap();
    s.execute("selection.set", json!({"cell": "A2"})).unwrap();

    // A new slicer on the Region column filters nothing (all values selected).
    let r = s.execute("insert.slicer", json!({})).unwrap();
    let id = r["slicer"].as_u64().unwrap() as u32;
    let hidden = |s: &Session| {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        (1..=4).filter(|row| sh.is_row_hidden(*row)).count() // data rows are sheet rows 1..=4 (0-based header at 0)
    };
    assert_eq!(hidden(&s), 0);
    {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        assert_eq!(sh.slicers.len(), 1);
        assert_eq!(sh.slicers[0].column, "Region");
    }

    // Single-click "East": only the two East rows remain (West row 2 and North row 4 hidden).
    s.execute("slicer.toggle", json!({"slicer": id, "value": "East"})).unwrap();
    assert_eq!(hidden(&s), 2);
    {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        assert!(sh.is_row_hidden(2) && sh.is_row_hidden(4));
        assert!(!sh.is_row_hidden(1) && !sh.is_row_hidden(3));
    }

    // Ctrl-click "West" adds it: East + West visible, only North hidden.
    s.execute("slicer.toggle", json!({"slicer": id, "value": "West", "multi": true})).unwrap();
    assert_eq!(hidden(&s), 1);

    // Clear restores everything.
    s.execute("slicer.clear", json!({"slicer": id})).unwrap();
    assert_eq!(hidden(&s), 0);
    assert!(s.doc().unwrap().wb.active().unwrap().slicers[0].selected.is_none());

    // Deleting the slicer drops it and clears its filter.
    s.execute("slicer.toggle", json!({"slicer": id, "value": "East"})).unwrap();
    assert_eq!(hidden(&s), 2);
    s.execute("slicer.delete", json!({"slicer": id})).unwrap();
    assert_eq!(hidden(&s), 0);
    assert!(s.doc().unwrap().wb.active().unwrap().slicers.is_empty());

    // A bad value is rejected, not panicked.
    assert!(s.execute("slicer.toggle", json!({"value": "Nowhere"})).is_err());
}

#[test]
fn a_table_slicer_follows_a_column_rename() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Qty"], ["East", 2], ["West", 5]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B3", "name": "Sales"})).unwrap();
    let r = s.execute("insert.slicer", json!({"table": "Sales", "column": "Region", "at": "D2"})).unwrap();
    let id = r["slicer"].as_u64().unwrap();

    // The header's name is the column's identity, so the slicer follows it (and the default
    // caption, which was the column's name, does too).
    s.execute("cell.set", json!({"cell": "A1", "input": "Territory"})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert_eq!(sh.slicers[0].column, "Territory");
        assert_eq!(sh.slicers[0].caption, "Territory");
    }

    // The rename and the slicer's new column are one undo step.
    s.execute("edit.undo", json!({})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert_eq!(sh.value(cella_core::CellRef::new(0, 0)), Value::from("Region"));
        assert_eq!(sh.slicers[0].column, "Region");
        assert_eq!(sh.slicers[0].caption, "Region");
    }
    s.execute("edit.redo", json!({})).unwrap();

    // It still filters the table under the new name.
    s.execute("slicer.toggle", json!({"slicer": id, "value": "East"})).unwrap();
    let sh = s.doc().unwrap().wb.sheet(0).unwrap();
    assert!(!sh.is_row_hidden(1) && sh.is_row_hidden(2));
}

#[test]
fn a_table_slicer_keeps_a_custom_caption_and_follows_a_table_rename() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Qty"], ["East", 2], ["West", 5]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B3", "name": "Sales"})).unwrap();
    let r = s.execute("insert.slicer", json!({"table": "Sales", "column": "Region", "caption": "Zone", "at": "D2"})).unwrap();
    let id = r["slicer"].as_u64().unwrap();

    // A caption the caller set is not the column's name, so it stays.
    s.execute("cell.set", json!({"cell": "A1", "input": "Territory"})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert_eq!(sh.slicers[0].column, "Territory");
        assert_eq!(sh.slicers[0].caption, "Zone");
    }

    // The table's own name is the slicer's binding too: after a rename it reads the table that
    // exists, so its tiles and its filter keep working.
    s.execute("table.rename", json!({"table": "Sales", "name": "Revenue"})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(0).unwrap();
        assert_eq!(sh.slicers[0].table, "Revenue");
    }
    s.execute("slicer.toggle", json!({"slicer": id, "value": "East"})).unwrap();
    let sh = s.doc().unwrap().wb.sheet(0).unwrap();
    assert!(!sh.is_row_hidden(1) && sh.is_row_hidden(2));
}

#[test]
fn accounting_format_takes_the_symbol_it_is_given() {
    // The command documents `symbol`; it used to be dropped, so only `$` was ever reachable
    // from the control channel (asking for lempiras, #1893, changed nothing).
    let text = |s: &Session, a: &str| {
        let d = s.doc().unwrap();
        crate::display::cell_text(&d.wb, d.wb.active().unwrap(), CellRef::parse(a).unwrap())
    };
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "1234.5"})).unwrap();
    s.execute("home.accounting", json!({"range": "A1", "symbol": "L"})).unwrap();
    assert_eq!(text(&s, "A1"), " L 1,234.50 ");
    // Without a symbol it stays the default `$` format, character for character.
    s.execute("home.accounting", json!({"range": "A1"})).unwrap();
    assert_eq!(text(&s, "A1"), " $ 1,234.50 ");
    // A quote or a backslash would end the format's quoted text, and a control character would
    // reach it as-is, so those symbols are refused.
    for bad in ["\"", "\\", "\n", "L\t"] {
        assert!(s.execute("home.accounting", json!({"range": "A1", "symbol": bad})).is_err(), "{bad:?}");
    }
}

#[test]
fn table_header_formatted_as_accounting_keeps_its_text_as_the_column_name() {
    // Found by the command-sequence fuzzer: the accounting format pads text (` 172.4 `), and that
    // padded text became the column name, which the XLSX writer then put in the header cell.
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[172.4, "Qty"], [1, 2]]})).unwrap();
    s.execute("home.accounting", json!({"range": "A1:B2"})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B2", "header": true})).unwrap();
    let d = s.doc().unwrap();
    let t = &d.wb.sheet(0).unwrap().tables[0];
    let names: Vec<_> = t.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["172.4", "Qty"]);
    assert_eq!(v(&s, "A1"), Value::text("172.4"));
    reopen(&mut s);
    assert_eq!(v(&s, "A1"), Value::text("172.4"));
}

#[test]
fn a_formula_moved_into_a_table_header_becomes_its_text() {
    // Found by the command-sequence fuzzer: deleting a header row moved a formula into the
    // header, which kept it while the XLSX writer wrote the column name there instead.
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Item", "Qty"], ["x", "=1+1"], ["y", 5]]})).unwrap();
    s.execute("insert.table", json!({"range": "A1:B3", "header": true})).unwrap();
    s.execute("home.deleteRows", json!({"rows": "1:1"})).unwrap();
    let d = s.doc().unwrap();
    let sh = d.wb.sheet(0).unwrap();
    assert_eq!(sh.cell(CellRef::new(0, 1)).and_then(|x| x.formula.clone()), None);
    assert_eq!(v(&s, "B1"), Value::text("2"));
    let names: Vec<_> = sh.tables[0].columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["x", "2"]);
}

#[test]
fn a_whole_column_table_without_headers_stays_on_the_sheet() {
    // Found by the command-sequence fuzzer: the inserted header row pushed the table's end past
    // the last row, so the table had an invalid range and was dropped from the XLSX file.
    let mut s = s();
    s.execute("insert.table", json!({"range": "A:C", "header": false})).unwrap();
    let d = s.doc().unwrap();
    assert_eq!(d.wb.sheet(0).unwrap().tables[0].range.a1(), "A:C");
    s.execute("cell.set", json!({"cell": "E1", "input": "=ROWS(Table1)"})).unwrap();
    assert_eq!(v(&s, "E1"), Value::Number(1_048_575.0));
    reopen(&mut s);
    assert_eq!(v(&s, "E1"), Value::Number(1_048_575.0));
    s.execute("cell.set", json!({"cell": "F1048576", "input": "x"})).unwrap();
    let e = s.execute("insert.table", json!({"range": "F:F", "header": false})).unwrap_err();
    assert!(e.to_string().contains("pushed off the end"), "{e}");
}

#[test]
fn inserting_cells_refuses_to_push_values_off_the_sheet() {
    for (shift, edge, last_fit, last_ok) in [("right", "XFD1", "XFC1", "XFD1"), ("down", "A1048576", "A1048575", "A1048576")] {
        let mut sess = s();
        sess.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
        sess.execute("cell.set", json!({"cell": edge, "input": "2"})).unwrap();
        let e = sess.execute("home.insertCells", json!({"range": "A1", "shift": shift})).unwrap_err();
        assert!(e.to_string().contains("loss of data"), "{e}");
        assert_eq!(v(&sess, "A1"), Value::Number(1.0));
        assert_eq!(v(&sess, edge), Value::Number(2.0));
        // A value that still fits moves to the last valid cell.
        let mut sess = s();
        sess.execute("cell.set", json!({"cell": last_fit, "input": "2"})).unwrap();
        sess.execute("home.insertCells", json!({"range": "A1", "shift": shift})).unwrap();
        assert_eq!(v(&sess, last_ok), Value::Number(2.0));
    }
}

#[test]
fn autosum_over_whole_rows_is_one_undo_step_within_the_data() {
    // Found by the command-sequence fuzzer: AutoSum over rows `3:5` ran one `cell.set` per column
    // (16,384 undo steps, so undo never got back to the start).
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A3", "values": [[1, 2], [3, 4], [5, 6]]})).unwrap();
    s.execute("formulas.autoSum", json!({"range": "3:5"})).unwrap();
    assert_eq!(v(&s, "A6"), Value::Number(9.0));
    assert_eq!(v(&s, "B6"), Value::Number(12.0));
    let d = s.doc().unwrap();
    assert_eq!(d.undo.len(), 2);
    assert_eq!(d.wb.active().unwrap().cells.used_range().unwrap().a1(), "A3:B6");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "A6"), Value::Empty);
    assert_eq!(v(&s, "B6"), Value::Empty);
}

#[test]
fn insert_and_delete_cells_never_shift_part_of_a_table() {
    // Found by the command-sequence fuzzer: Delete Cells moved part of a table's cells (so two
    // tables overlapped) or narrowed a table without dropping its columns, and a table without
    // headers pushed the cells of another table down from under it.
    let mut s = s();
    s.execute("range.setValues", json!({"range": "D8", "values": [["a", "b", "c"], [1, 2, 3], [4, 5, 6]]})).unwrap();
    s.execute("insert.table", json!({"range": "D8:F10", "header": true})).unwrap();
    for (cmd, range, shift) in [
        ("home.deleteCells", "E9:G9", "left"),
        ("home.deleteCells", "E9", "up"),
        ("home.insertCells", "C9:D9", "down"),
        ("home.deleteCells", "D8:F8", "up"),
        ("home.insertCells", "A9:B9", "right"),
    ] {
        let e = s.execute(cmd, json!({"range": range, "shift": shift})).unwrap_err();
        assert!(e.to_string().contains("shift cells in a table"), "{cmd} {range} {shift}: {e}");
    }
    // Whole table columns: the table loses (or gains) columns with them.
    s.execute("home.deleteCells", json!({"range": "E7:E12", "shift": "left"})).unwrap();
    let names = |s: &Session| -> Vec<String> { s.doc().unwrap().wb.sheet(0).unwrap().tables[0].columns.iter().map(|c| c.name.clone()).collect() };
    assert_eq!(names(&s), ["a", "c"]);
    assert_eq!(s.doc().unwrap().wb.sheet(0).unwrap().tables[0].range.a1(), "D8:E10");
    s.execute("home.insertCells", json!({"range": "E8:E10", "shift": "right"})).unwrap();
    assert_eq!(names(&s), ["a", "Column2", "c"]);
    assert_eq!(v(&s, "E8"), Value::text("Column2"));
    let e = s.execute("insert.table", json!({"range": "H1:H2", "name": "T1"})).unwrap_err();
    assert!(e.to_string().contains("not valid"), "a cell reference isn't a table name: {e}");
    let e = s.execute("insert.table", json!({"range": "D5:F6", "header": false})).unwrap_err();
    assert!(e.to_string().contains("shift cells in a table"), "{e}");
}

#[test]
fn table_names_with_a_hyphen_are_rejected() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Qty"], [7]]})).unwrap();
    let e = s.execute("insert.table", json!({"range": "A1:A2", "header": true, "name": "A-B"})).unwrap_err();
    assert!(e.to_string().contains("not valid"), "{e}");
    assert!(s.doc().unwrap().wb.table("A-B").is_none());
    s.execute("insert.table", json!({"range": "A1:A2", "header": true, "name": "Sales"})).unwrap();
    let e = s.execute("table.rename", json!({"table": "Sales", "name": "A-B"})).unwrap_err();
    assert!(e.to_string().contains("not valid"), "{e}");
    assert!(s.doc().unwrap().wb.table("Sales").is_some());
    assert!(s.execute("table.rename", json!({"table": "Sales", "name": ".AB"})).is_err());
    s.execute("table.rename", json!({"table": "Sales", "name": "A_B"})).unwrap();
    assert!(s.doc().unwrap().wb.table("A_B").is_some());
}

#[test]
fn undo_and_redo_keep_the_watch_window_list() {
    // Found by the command-sequence fuzzer: the list lives in the workbook but isn't an edit, so
    // undoing an earlier edit swapped in a snapshot without it.
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    s.execute("formulas.watchWindow", json!({"add": "Sheet1!A1"})).unwrap();
    let watched = |s: &mut Session| -> Vec<String> {
        let rows = s.execute("formulas.watchWindow", json!({})).unwrap();
        rows.as_array().unwrap().iter().map(|r| r["cell"].as_str().unwrap().to_string()).collect()
    };
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(watched(&mut s), ["Sheet1!A1"], "kept after undo");
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(watched(&mut s), ["Sheet1!A1"], "kept after redo");
}

#[test]
fn merging_over_a_spill_blocks_it_and_unmerging_unblocks_it() {
    // Found by the command-sequence fuzzer: merges changed no cell the spill depended on, so the
    // spill went on as if the merged cells were free (a full recalc gave #SPILL!).
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "=SEQUENCE(3)"})).unwrap();
    s.execute("home.mergeCenter", json!({"range": "A2:B3"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Spill));
    s.execute("home.mergeCenter", json!({"range": "A2:B3"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(1.0));
    assert_eq!(v(&s, "A3"), Value::Number(3.0));
}

#[test]
fn multi_cell_array_formulas_and_tables_dont_overlap() {
    // Found by the command-sequence fuzzer: an array over a table header lost its value to the
    // header name written as text, then showed #SPILL! (and reloaded from XLSX differently).
    let mut s = s();
    s.execute("range.setValues", json!({"range": "B2", "values": [["Item", "Qty"], ["x", 2]]})).unwrap();
    s.execute("insert.table", json!({"range": "B2:C3", "header": true})).unwrap();
    s.execute("selection.set", json!({"range": "B1:B2"})).unwrap();
    let e = s.execute("cell.set", json!({"input": "=1", "array": true})).unwrap_err();
    assert!(e.to_string().contains("aren't allowed in tables"), "{e}");
    assert_eq!(v(&s, "B2"), Value::text("Item"));
    s.execute("selection.set", json!({"range": "E1:E2"})).unwrap();
    s.execute("cell.set", json!({"input": "=1", "array": true})).unwrap();
    let e = s.execute("insert.table", json!({"range": "E2:F3"})).unwrap_err();
    assert!(e.to_string().contains("aren't allowed in tables"), "{e}");
    // One-cell arrays are fine.
    s.execute("selection.set", json!({"range": "C3"})).unwrap();
    s.execute("cell.set", json!({"input": "=5", "array": true})).unwrap();
    assert_eq!(v(&s, "C3"), Value::Number(5.0));
}

#[test]
fn copies_of_a_long_named_sheet_get_unique_names() {
    // Found by the command-sequence fuzzer: `name (2)` was cut to 31 characters, so the second
    // copy of a 30-character name took the first copy's name.
    let mut s = s();
    s.execute("sheet.rename", json!({"sheet": 0, "name": "Long name of a sheet 31 chars!"})).unwrap();
    s.execute("sheet.move", json!({"sheet": 0, "to": 1, "copy": true})).unwrap();
    s.execute("sheet.move", json!({"sheet": 0, "to": 2, "copy": true})).unwrap();
    let d = s.doc().unwrap();
    let names: Vec<&str> = d.wb.sheets.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["Long name of a sheet 31 chars!", "Long name of a sheet 31 cha (2)", "Long name of a sheet 31 cha (3)"]);
}

#[test]
fn row_and_column_inserts_move_legacy_array_ranges() {
    // Found by the command-sequence fuzzer: the formula cell moved but its array range stayed,
    // so the array covered the wrong cells (and read back from XLSX as #SPILL!).
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "7"})).unwrap();
    s.execute("selection.set", json!({"range": "C3:D3"})).unwrap();
    s.execute("cell.set", json!({"input": "=$A$1*2", "array": true})).unwrap();
    s.execute("home.insertColumns", json!({"cols": "B:B"})).unwrap();
    s.execute("home.insertRows", json!({"rows": "1:1"})).unwrap();
    let d = s.doc().unwrap();
    let f = d.wb.sheet(0).unwrap().cell(CellRef::new(3, 3)).and_then(|x| x.formula.clone()).unwrap();
    assert_eq!(f.array.as_deref().copied(), cella_core::RangeRef::parse("D4:E4"));
    assert_eq!(v(&s, "E4"), Value::Number(14.0));
    reopen(&mut s);
    assert_eq!(v(&s, "E4"), Value::Number(14.0));
}

#[test]
fn part_of_a_legacy_array_cant_be_changed() {
    // Found by the command-sequence fuzzer: a value typed into an array cell showed in the
    // workbook, but the file kept the array there (Excel refuses the edit).
    let mut s = s();
    s.execute("selection.set", json!({"range": "A1:A3"})).unwrap();
    s.execute("cell.set", json!({"input": "=5", "array": true})).unwrap();
    let e = s.execute("range.setValues", json!({"range": "A2", "values": [[13]]})).unwrap_err();
    assert!(e.to_string().contains("part of an array"), "{e}");
    assert_eq!(v(&s, "A2"), Value::Number(5.0));
    // Replacing the whole array is fine.
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3]]})).unwrap();
    assert_eq!(v(&s, "A2"), Value::Number(2.0));
}

#[test]
fn part_of_a_legacy_array_cant_be_changed_on_a_sheet_with_many_cells() {
    // The guard used to diff the whole cell store and walk its formulas on every commit, so a
    // sheet holding no array at all paid for one. It now asks the store in constant time whether
    // any formula owns a multi-cell array, so the refusal has to hold on a sheet whose cells sit
    // in hundreds of bands, before and after a save/load (which fills the store a different way).
    let mut s = s();
    let rows: usize = 5_000;
    let values: Vec<Vec<serde_json::Value>> = (0..rows).map(|i| vec![json!(i as f64)]).collect();
    s.execute("range.setValues", json!({"range": "A1", "values": values})).unwrap();
    // A sheet with no multi-cell array says so, which is what lets the commit skip the walk.
    assert!(!s.doc().unwrap().wb.sheet(0).unwrap().cells.has_array_anchors());
    s.execute("range.setValues", json!({"range": "B2", "values": [[9]]})).unwrap();
    assert_eq!(v(&s, "B2"), Value::Number(9.0), "an ordinary edit is not blocked");
    s.execute("selection.set", json!({"range": "C5:D6"})).unwrap();
    s.execute("cell.set", json!({"input": "=5", "array": true})).unwrap();
    assert!(s.doc().unwrap().wb.sheet(0).unwrap().cells.has_array_anchors());
    let e = s.execute("range.setValues", json!({"range": "D6", "values": [[13]]})).unwrap_err();
    assert!(e.to_string().contains("part of an array"), "{e}");
    assert_eq!(v(&s, "D6"), Value::Number(5.0));
    s.execute("range.setValues", json!({"range": "A1", "values": [[1]]})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(1.0), "outside the array is fine");
    // The array and the flag come back through the file reader, which fills the store in batches.
    reopen(&mut s);
    assert!(s.doc().unwrap().wb.sheet(0).unwrap().cells.has_array_anchors());
    let e = s.execute("range.setValues", json!({"range": "D6", "values": [[13]]})).unwrap_err();
    assert!(e.to_string().contains("part of an array"), "{e}");
    assert_eq!(v(&s, "D6"), Value::Number(5.0));
}

#[test]
fn a_recalculated_workbook_saves_byte_for_byte() {
    // The tree the pass shares with each cell is not part of any file (`Formula::expr` is skipped
    // when a workbook is serialized, and the writer puts the formula's text in the package), so a
    // save after a full recalculation has to give exactly the bytes it gave before one.
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3]]})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=A1*2"})).unwrap();
    s.execute("edit.autoFill", json!({"source": "B1", "target": "B1:B3"})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "=SUMPRODUCT(A1:A3,B1:B3)"})).unwrap();
    let save = |s: &mut Session| s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap()["base64"].as_str().unwrap_or_default().to_string();
    let first = save(&mut s);
    assert!(!first.is_empty(), "the package was written");
    reopen(&mut s);
    assert_eq!(save(&mut s), first, "opening and saving again gives the same package");
    s.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!(save(&mut s), first, "a recalculation changes no byte of the package");
}

#[test]
fn inserting_cells_across_a_merged_range_is_refused() {
    // A merge over whole rows extends past the E:H band the shift moves: moving the band and
    // leaving the rest would leave two overlapping merges (found by the command-sequence fuzzer).
    let mut s = s();
    s.execute("home.mergeCells", json!({"range": "22:24"})).unwrap();
    s.execute("home.mergeCenter", json!({"range": "F19:F20"})).unwrap();
    let e = s.execute("home.insertCells", json!({"range": "E8:H11", "shift": "down"})).unwrap_err();
    assert!(e.to_string().to_lowercase().contains("merged cell"), "{e}");
    let sh = s.doc().unwrap();
    let sh = sh.wb.active().unwrap();
    assert_eq!(sh.merges.len(), 2);
    assert!(!sh.merges[0].intersects(&sh.merges[1]), "{:?}", sh.merges);
}

#[test]
fn a_blocked_legacy_array_still_owns_its_cells() {
    // A multi-cell array that cannot spill (a merge inside it) has no spilled values to notice,
    // so editing one of its cells used to be allowed; the file then dropped the value on open
    // because the array still covered the cell (found by the command-sequence fuzzer).
    let mut s = s();
    s.execute("home.mergeCells", json!({"range": "C1:D1"})).unwrap();
    s.execute("selection.set", json!({"range": "A1:C3"})).unwrap();
    s.execute("cell.set", json!({"input": "=1", "array": true})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Spill));
    let e = s.execute("range.setValues", json!({"range": "B2", "values": [[9]]})).unwrap_err();
    assert!(e.to_string().contains("part of an array"), "{e}");
    assert!(v(&s, "B2").is_empty(), "the refused edit changed nothing");
    reopen(&mut s);
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Spill));
    assert!(v(&s, "B2").is_empty(), "the cell stayed with the array after reopening");
}

#[test]
fn create_names_from_selection() {
    let names = |s: &Session| -> Vec<(String, String)> {
        let mut v: Vec<_> = s.doc().unwrap().wb.names.iter().map(|n| (n.name.clone(), n.formula.clone())).collect();
        v.sort();
        v
    };
    let named = |n: &str, f: &str| (n.to_string(), f.to_string());
    let mut s = s();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [["", "Jan", "Feb", ""], ["North", 1, 2, "N"], ["South", 3, 4, "S"], ["", "First", "Second", ""]]}),
    )
    .unwrap();
    s.execute("formulas.createFromSelection", json!({"range": "A1:D4", "top": false, "bottom": true, "right": true})).unwrap();
    assert_eq!(
        names(&s),
        [named("First", "Sheet1!$B$1:$B$3"), named("N", "Sheet1!$A$2:$C$2"), named("S", "Sheet1!$A$3:$C$3"), named("Second", "Sheet1!$C$1:$C$3")]
    );
    // Existing names are kept unless replacing is asked for.
    let r = s.execute("formulas.createFromSelection", json!({"range": "A1:C3", "top": true, "left": true})).unwrap();
    assert_eq!(r["created"], 4);
    let r = s.execute("formulas.createFromSelection", json!({"range": "B1:C3", "top": true})).unwrap();
    assert_eq!((r["created"].clone(), r["skipped"].clone()), (json!(0), json!(["Jan", "Feb"])));
    s.execute("cell.set", json!({"cell": "B1", "input": "N"})).unwrap();
    let r = s.execute("formulas.createFromSelection", json!({"range": "B1:B3", "replace": true})).unwrap();
    assert_eq!(r["created"], 1);
    assert!(names(&s).contains(&named("N", "Sheet1!$B$2:$B$3")));
    assert!(names(&s).contains(&named("North", "Sheet1!$B$2:$C$2")));
}

/// A left column of labels names every row beside it. Ten thousand rows must be one pass over the
/// name list: a `retain` per new name walked the growing list once per name, and a million rows —
/// which is what the command catalogue asks for — never finished (`gaps` §37).
#[test]
fn creating_names_from_a_long_left_column_is_one_pass() {
    let mut s = s();
    let rows = 10_000;
    let values: Vec<serde_json::Value> = (0..rows).map(|i| json!([format!("Label {}", i + 1)])).collect();
    s.execute("range.setValues", json!({"range": "A1", "values": values})).unwrap();
    let r = s.execute("formulas.createFromSelection", json!({"range": format!("A1:B{rows}"), "top": false, "left": true})).unwrap();
    assert_eq!(r["created"], rows);
    assert_eq!(s.doc().unwrap().wb.names.len(), rows as usize);
    // Asked again, every one of them is a name that already exists: nothing is created or replaced.
    let r = s.execute("formulas.createFromSelection", json!({"range": format!("A1:B{rows}"), "top": false, "left": true})).unwrap();
    assert_eq!(r["created"], 0);
    assert_eq!(s.doc().unwrap().wb.names.len(), rows as usize);
}

#[test]
fn names_that_look_like_references_are_refused() {
    let mut s = s();
    for bad in ["R1C1", "r2", "C3", "RC", "R", "c", "rc12", "A1", "XFD1048576", "1st"] {
        assert!(s.execute("formulas.defineName", json!({"name": bad, "refersTo": "=1"})).is_err(), "{bad}");
    }
    for good in ["R1C1X", "Rate", "RCx", "Rx", "_R1", "Cost"] {
        s.execute("formulas.defineName", json!({"name": good, "refersTo": "=1"})).unwrap();
    }
}

#[test]
fn lambda_names_keep_their_case_in_calls() {
    let mut s = s();
    s.execute("formulas.defineName", json!({"name": "Double", "refersTo": "=LAMBDA(x,x*2)"})).unwrap();
    s.execute("formulas.defineName", json!({"name": "Quad", "refersTo": "=LAMBDA(x,Double(Double(x)))"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "=double(4)+Quad(1)+sum(1)"})).unwrap();
    assert_eq!(s.execute("cell.get", json!({"cell": "A1"})).unwrap()["formula"], "=Double(4)+Quad(1)+SUM(1)");
    assert_eq!(v(&s, "A1"), Value::Number(13.0));
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "x.xlsx", "base64": b64})).unwrap();
    assert_eq!(s.execute("cell.get", json!({"cell": "A1"})).unwrap()["formula"], "=Double(4)+Quad(1)+SUM(1)");
    let quad = s.doc().unwrap().wb.names.iter().find(|n| n.name == "Quad").unwrap().formula.clone();
    assert_eq!(quad, "LAMBDA(x,Double(Double(x)))");
    assert_eq!(v(&s, "A1"), Value::Number(13.0));
}

#[test]
fn sheets() {
    let mut s = s();
    s.execute("home.insertSheet", json!({})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "5"})).unwrap();
    s.execute("sheet.rename", json!({"name": "Data"})).unwrap();
    s.execute("sheet.activate", json!({"sheet": 0})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "=Data!A1*2"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(10.0));
    s.execute("sheet.rename", json!({"sheet": "Data", "name": "My Data"})).unwrap();
    assert_eq!(s.execute("cell.get", json!({"cell": "A1"})).unwrap()["formula"], "='My Data'!A1*2");
}

#[test]
fn sheet_operations_keep_names_on_their_sheets() {
    let names = |s: &Session| -> Vec<(String, Option<String>, String)> {
        let wb = &s.doc().unwrap().wb;
        let mut v: Vec<_> =
            wb.names.iter().map(|n| (n.name.clone(), n.scope.and_then(|i| wb.sheet(i)).map(|s| s.name.clone()), n.formula.clone())).collect();
        v.sort();
        v
    };
    let named = |n: &str, scope: Option<&str>, f: &str| (n.to_string(), scope.map(str::to_string), f.to_string());
    let mut s = s();
    s.execute("home.insertSheet", json!({"name": "Data"})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Notes"})).unwrap();
    s.execute("formulas.defineName", json!({"name": "Rate", "refersTo": "=Data!$A$1", "scope": "Data"})).unwrap();
    s.execute("formulas.defineName", json!({"name": "Rate", "refersTo": "=Notes!$B$1", "scope": "Notes"})).unwrap();
    s.execute("formulas.defineName", json!({"name": "Total", "refersTo": "=Data!$C$1"})).unwrap();
    // Moving Data (index 1) to the end: its names go with it.
    s.execute("sheet.move", json!({"sheet": "Data", "to": 2})).unwrap();
    assert_eq!(names(&s), [named("Rate", Some("Data"), "Data!$A$1"), named("Rate", Some("Notes"), "Notes!$B$1"), named("Total", None, "Data!$C$1")]);
    // Copying Data to the front copies its sheet-level names, referring to the copy.
    s.execute("sheet.move", json!({"sheet": "Data", "to": 0, "copy": true})).unwrap();
    assert_eq!(s.doc().unwrap().wb.sheets[0].name, "Data (2)");
    assert_eq!(
        names(&s),
        [
            named("Rate", Some("Data"), "Data!$A$1"),
            named("Rate", Some("Data (2)"), "'Data (2)'!$A$1"),
            named("Rate", Some("Notes"), "Notes!$B$1"),
            named("Total", None, "Data!$C$1")
        ]
    );
    // Deleting Data removes its names; names referring to it become #REF!.
    s.execute("home.deleteSheet", json!({"sheet": "Data"})).unwrap();
    assert_eq!(
        names(&s),
        [named("Rate", Some("Data (2)"), "'Data (2)'!$A$1"), named("Rate", Some("Notes"), "Notes!$B$1"), named("Total", None, "#REF!")]
    );
    // Deleting a name in one scope keeps the others.
    s.execute("formulas.deleteName", json!({"name": "rate", "scope": "Notes"})).unwrap();
    assert_eq!(names(&s), [named("Rate", Some("Data (2)"), "'Data (2)'!$A$1"), named("Total", None, "#REF!")]);
    assert!(s.execute("formulas.deleteName", json!({"name": "Total", "scope": "Notes"})).is_err());
    s.execute("formulas.deleteName", json!({"name": "Total", "scope": "Workbook"})).unwrap();
    assert_eq!(names(&s).len(), 1);
}

#[test]
fn deleting_a_3d_span_end_sheet_keeps_the_rest() {
    let book = || {
        let mut s = s();
        for name in ["Sheet2", "Sheet3", "Results"] {
            s.execute("home.insertSheet", json!({"name": name})).unwrap();
        }
        for (sheet, n) in [("Sheet1", 3), ("Sheet2", 5), ("Sheet3", 7)] {
            s.execute("sheet.activate", json!({"sheet": sheet})).unwrap();
            s.execute("cell.set", json!({"cell": "A1", "input": n.to_string()})).unwrap();
        }
        s.execute("sheet.activate", json!({"sheet": "Results"})).unwrap();
        s.execute("cell.set", json!({"cell": "A1", "input": "=SUM(Sheet1:Sheet3!A1)"})).unwrap();
        s.execute("cell.set", json!({"cell": "B1", "input": "=Sheet1!A1"})).unwrap();
        s
    };
    let gone = Value::Error(cella_core::CellError::Ref);
    for (deleted, total, direct) in [("Sheet1", 12.0, gone), ("Sheet3", 8.0, Value::Number(3.0)), ("Sheet2", 10.0, Value::Number(3.0))] {
        let mut s = book();
        s.execute("home.deleteSheet", json!({"sheet": deleted})).unwrap();
        s.execute("sheet.activate", json!({"sheet": "Results"})).unwrap();
        assert_eq!(v(&s, "A1"), Value::Number(total), "deleting {deleted}");
        assert_eq!(v(&s, "B1"), direct, "deleting {deleted}");
    }
}

#[test]
fn xlsx_roundtrip_through_engine() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["a", 1], ["b", 2]]})).unwrap();
    s.execute("cell.set", json!({"cell": "B3", "input": "=SUM(B1:B2)"})).unwrap();
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "x.xlsx", "base64": b64})).unwrap();
    assert_eq!(v(&s, "B3"), Value::Number(3.0));
}

fn ods_fixture() -> Vec<u8> {
    use std::io::{Cursor, Write};
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in [
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        (
            "META-INF/manifest.xml",
            r#"<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#,
        ),
        (
            "content.xml",
            r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2" office:version="1.3"><office:body><office:spreadsheet><table:table table:name="Data"><table:table-row><table:table-cell office:value-type="float" office:value="42" table:formula="of:=SUM([.B1:.B2])"/><table:table-cell office:value-type="string"><text:p>Original data</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#,
        ),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn ods_import_keeps_cached_values_and_reports_limits() {
    let bytes = ods_fixture();
    assert_eq!(cella_xlsx::sniff(&bytes), cella_xlsx::Format::Ods);
    for name in ["source.ods", "source.xlsx"] {
        let mut s = s();
        let r = s.execute("file.open", json!({"name": name, "base64": crate::io::base64_encode(&bytes)})).unwrap();
        assert!(!r["warnings"].as_array().unwrap().is_empty());
        assert!(s.take_ui_requests().iter().any(|r| matches!(r, crate::UiRequest::Message(_))));
        assert!(s.doc().unwrap().path.is_none());
        assert!(s.doc().unwrap().display_title().ends_with(".xlsx"));
        assert_eq!(v(&s, "A1"), Value::Number(42.0));
        assert_eq!(v(&s, "B1"), Value::from("Original data"));
        assert!(s.doc().unwrap().wb.active().unwrap().cell(CellRef::parse("A1").unwrap()).unwrap().formula.is_none());
        let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
        s.execute("file.open", json!({"name": "imported.xlsx", "base64": saved["base64"]})).unwrap();
        assert_eq!(v(&s, "A1"), Value::Number(42.0));
    }
}

#[test]

fn ods_import_never_reuses_source_as_save_target() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-ods-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let bytes = ods_fixture();
    for name in ["source.ods", "disguised.xlsx"] {
        let path = dir.join(name);
        std::fs::write(&path, &bytes).unwrap();
        let mut s = s();
        s.execute("file.open", json!({"path": path})).unwrap();
        s.take_ui_requests();
        s.execute("cell.set", json!({"cell": "A1", "input": "43"})).unwrap();
        s.execute("file.save", json!({})).unwrap();
        assert!(s.take_ui_requests().iter().any(|r| matches!(r, crate::UiRequest::Dialog(name, _) if name == "saveAs")));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(s.execute("file.saveAs", json!({"path": dir.join("source.ods")})).is_err());
        assert!(s.execute("file.saveBytes", json!({"format": "ods"})).is_err());
        let output = dir.join("converted.xlsx");
        s.execute("file.saveAs", json!({"path": output})).unwrap();
        assert!(!s.doc().unwrap().is_dirty());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        s.execute("file.open", json!({"name": "converted.xlsx", "base64": crate::io::base64_encode(&std::fs::read(output).unwrap())})).unwrap();
        assert_eq!(v(&s, "A1"), Value::Number(43.0));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Open a `;` CSV by path (a double-click), edit, Save: the file keeps its `;` separator.
#[test]

fn saving_an_opened_semicolon_csv_keeps_semicolons() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-csv-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("cut list.csv");
    std::fs::write(&path, "1;511;184;P3_L1_led;2162PE;16;;1244121406FB\r\n1;562;510;P3_pod;2162PE;19;;124412140710\r\n").unwrap();
    let mut s = s();
    s.execute("file.open", json!({"path": path})).unwrap();
    s.execute("cell.set", json!({"cell": "B2", "input": "600"})).unwrap();
    s.execute("file.save", json!({})).unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "1;511;184;P3_L1_led;2162PE;16;;1244121406FB\r\n1;600;510;P3_pod;2162PE;19;;124412140710\r\n"
    );
    let exported = dir.join("export.csv");
    s.execute("file.exportCsv", json!({"path": exported})).unwrap();
    assert!(std::fs::read_to_string(&exported).unwrap().starts_with("1;511;184;"));
    let saved = s.execute("file.saveBytes", json!({"format": "csv"})).unwrap();
    let bytes = crate::io::base64_decode(saved["base64"].as_str().unwrap()).unwrap();
    assert!(bytes.starts_with(b"1;511;184;"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// `file.exportParquet` writes a typed columnar file for the active sheet, and `saveAs` with a
/// `.parquet` name goes through the same writer.
#[test]

fn exporting_a_sheet_as_parquet_types_its_columns() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-parquet-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut s = s();
    for (cell, input) in [("A1", "id"), ("B1", "units"), ("C1", "note"), ("A2", "1"), ("B2", "2.5"), ("C2", "x"), ("A3", "4")] {
        s.execute("cell.set", json!({"cell": cell, "input": input})).unwrap();
    }
    let path = dir.join("export.parquet");
    let out = s.execute("file.exportParquet", json!({"path": path})).unwrap();
    assert_eq!(out["rows"], 2);
    assert_eq!(out["columns"][0], json!({"name": "id", "type": "INT64"}));
    assert_eq!(out["columns"][1], json!({"name": "units", "type": "DOUBLE"}));
    assert_eq!(out["columns"][2], json!({"name": "note", "type": "STRING"}));
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..4], b"PAR1");
    assert_eq!(&bytes[bytes.len() - 4..], b"PAR1");

    // Save As reaches the same writer.
    let saved = dir.join("saved.parquet");
    s.execute("file.saveAs", json!({"path": saved})).unwrap();
    assert_eq!(&std::fs::read(&saved).unwrap()[..4], b"PAR1");

    // A name without the extension gets one.
    let bare = dir.join("bare");
    let out = s.execute("file.exportParquet", json!({"path": bare, "header": false})).unwrap();
    assert_eq!(out["path"], json!(format!("{}.parquet", bare.display())));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A workbook whose B1 is `=[1]Sheet1!A1`, linked to `link` (an external relationship target).
fn linked_workbook(link: &str) -> Vec<u8> {
    use std::io::{Cursor, Write};
    const NS_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let types = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/externalLinks/externalLink1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml"/></Types>"#.to_string();
    let rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    let book = format!(
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets><externalReferences><externalReference r:id="rId2"/></externalReferences></workbook>"#
    );
    let book_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{NS_REL}/externalLink" Target="externalLinks/externalLink1.xml"/></Relationships>"#
    );
    let sheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="B1"><f>[1]Sheet1!A1</f><v>10</v></c></row></sheetData></worksheet>"#.to_string();
    let link_part = format!(
        r#"<externalLink xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><externalBook r:id="rId1"><sheetNames><sheetName val="Sheet1"/></sheetNames><sheetDataSet><sheetData sheetId="0"><row r="1"><cell r="A1"><v>10</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>"#
    );
    let link_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/externalLinkPath" Target="{link}" TargetMode="External"/></Relationships>"#
    );
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in [
        ("[Content_Types].xml", types),
        ("_rels/.rels", rels),
        ("xl/workbook.xml", book),
        ("xl/_rels/workbook.xml.rels", book_rels),
        ("xl/worksheets/sheet1.xml", sheet),
        ("xl/externalLinks/externalLink1.xml", link_part),
        ("xl/externalLinks/_rels/externalLink1.xml.rels", link_rels),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The target of the linked workbook in a saved file.
fn link_target(path: &std::path::Path) -> String {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(std::fs::read(path).unwrap())).unwrap();
    let mut rels = String::new();
    zip.by_name("xl/externalLinks/_rels/externalLink1.xml.rels").unwrap().read_to_string(&mut rels).unwrap();
    let (_, after) = rels.split_once("Target=\"").unwrap();
    after.split_once('"').unwrap().0.to_string()
}

/// Save As into another folder keeps the link on the same file, as Excel does: the relative path
/// is rewritten from the new folder (#801).
#[test]

fn save_as_into_another_folder_keeps_linked_workbooks_on_the_same_file() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let a = std::env::temp_dir().join(format!("cella-links-{}-{nonce}", std::process::id()));
    let b = a.join("b");
    std::fs::create_dir_all(&b).unwrap();
    let dest = a.join("Dest.xlsx");
    std::fs::write(&dest, linked_workbook("Source.xlsx")).unwrap();
    let mut s = s();
    s.execute("file.open", json!({"path": dest})).unwrap();
    s.execute("file.saveAs", json!({"path": b.join("Dest.xlsx")})).unwrap();
    assert_eq!(link_target(&b.join("Dest.xlsx")), "../Source.xlsx");
    // Saved again into the folder it was read from, the path is the one it was read with.
    s.execute("file.saveAs", json!({"path": a.join("Copy.xlsx")})).unwrap();
    assert_eq!(link_target(&a.join("Copy.xlsx")), "Source.xlsx");
    // Read from a subfolder and saved into its parent, the path goes down into the subfolder.
    let deep = b.join("Deep.xlsx");
    std::fs::write(&deep, linked_workbook("Source.xlsx")).unwrap();
    let mut s = Session::new();
    s.execute("file.open", json!({"path": deep})).unwrap();
    s.execute("file.saveAs", json!({"path": a.join("Deep.xlsx")})).unwrap();
    assert_eq!(link_target(&a.join("Deep.xlsx")), "b/Source.xlsx");
    std::fs::remove_dir_all(a).unwrap();
}

/// External-cache fixture: sheet `Data` rows as given, `books[i]` the
/// sheetDataSet rows of external book i+1 (`None` = the part is absent although
/// the relationship names it). The target is a synthetic path that does not
/// exist; nothing may read it.
fn ext_zip(sheet_rows: &str, books: &[Option<&str>], full_calc: bool) -> Vec<u8> {
    use std::io::{Cursor, Write};
    const NS_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let ext_types: String = books
        .iter()
        .enumerate()
        .map(|(i, _)| {
            format!(
                r#"<Override PartName="/xl/externalLinks/externalLink{}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml"/>"#,
                i + 1
            )
        })
        .collect();
    let types = format!(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>{ext_types}</Types>"#
    );
    let rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    let ext_refs: String = books.iter().enumerate().map(|(i, _)| format!(r#"<externalReference r:id="rIdExt{i}"/>"#)).collect();
    let calc = if full_calc { r#"<calcPr fullCalcOnLoad="1"/>"# } else { "<calcPr/>" };
    let book = format!(
        r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets><externalReferences>{ext_refs}</externalReferences>{calc}</workbook>"#
    );
    let mut book_rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/worksheet" Target="worksheets/sheet1.xml"/>"#
    );
    for i in 0..books.len() {
        book_rels
            .push_str(&format!(r#"<Relationship Id="rIdExt{i}" Type="{NS_REL}/externalLink" Target="externalLinks/externalLink{}.xml"/>"#, i + 1));
    }
    book_rels.push_str("</Relationships>");
    let sheet =
        format!(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{sheet_rows}</sheetData></worksheet>"#);
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut parts: Vec<(String, String)> = vec![
        ("[Content_Types].xml".into(), types),
        ("_rels/.rels".into(), rels),
        ("xl/workbook.xml".into(), book),
        ("xl/_rels/workbook.xml.rels".into(), book_rels),
        ("xl/worksheets/sheet1.xml".into(), sheet),
    ];
    for (i, rows) in books.iter().enumerate() {
        if let Some(rows) = rows {
            let part = format!(
                r#"<externalLink xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{NS_REL}"><externalBook r:id="rId1"><sheetNames><sheetName val="SrcSheet"/></sheetNames><sheetDataSet><sheetData sheetId="0">{rows}</sheetData></sheetDataSet></externalBook></externalLink>"#
            );
            let lrels = format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{NS_REL}/externalLinkPath" Target="file:///C:/never/opened/Book{}.xlsx" TargetMode="External"/></Relationships>"#,
                i + 1
            );
            parts.push((format!("xl/externalLinks/externalLink{}.xml", i + 1), part));
            parts.push((format!("xl/externalLinks/_rels/externalLink{}.xml.rels", i + 1), lrels));
        }
    }
    for (name, data) in &parts {
        zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The standard four cells: A1 external numeric, A2 external text, A3 external
/// zero, A4 =A1+8 always carrying its last-calculated cache 50.
fn ext_rows(cell_cache: bool) -> String {
    let a1v = if cell_cache { "<v>42</v>" } else { "" };
    let (a2t, a2v) = if cell_cache { (" t=\"str\"", "<v>ext-text</v>") } else { ("", "") };
    let a3v = if cell_cache { "<v>0</v>" } else { "" };
    format!(
        r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f>{a1v}</c><c r="A2"{a2t}><f>'[1]SrcSheet'!$B$3</f>{a2v}</c><c r="A3"><f>'[1]SrcSheet'!$B$4</f>{a3v}</c><c r="A4"><f>A1+8</f><v>50</v></c></row>"#
    )
}

const EXT_PART_ROWS: &str = r#"<row r="2"><cell r="B2"><v>42</v></cell></row><row r="3"><cell r="B3" t="str"><v>ext-text</v></cell></row><row r="4"><cell r="B4"><v>0</v></cell></row>"#;

fn ext_open(bytes: &[u8]) -> (Session, serde_json::Value) {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("cella-extcache-{}-{nonce}.xlsx", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let mut s = Session::new();
    let opened = s.execute("file.open", json!({"path": path})).unwrap();
    let _ = std::fs::remove_file(&path);
    (s, opened)
}

#[test]
fn external_both_caches_resolve_on_load() {
    let (s, _) = ext_open(&ext_zip(&ext_rows(true), &[Some(EXT_PART_ROWS)], true));
    assert_eq!(v(&s, "A1"), Value::Number(42.0));
    assert_eq!(v(&s, "A2"), Value::text("ext-text"));
    assert_eq!(v(&s, "A3"), Value::Number(0.0));
    assert_eq!(v(&s, "A4"), Value::Number(50.0));
}

#[test]
fn external_cell_cache_only_fallback_on_load_then_local_edit() {
    let (mut s, opened) = ext_open(&ext_zip(&ext_rows(true), &[Some("")], true));
    assert_eq!(v(&s, "A1"), Value::Number(42.0), "open warnings: {opened}");
    s.execute("cell.set", json!({"cell": "A4", "input": "=A1+9"})).unwrap();
    assert_eq!(v(&s, "A4"), Value::Number(51.0));
}

#[test]
fn external_part_cache_only_resolves_on_load_then_local_edit() {
    let (mut s, _) = ext_open(&ext_zip(&ext_rows(false), &[Some(EXT_PART_ROWS)], true));
    assert_eq!(v(&s, "A1"), Value::Number(42.0));
    assert_eq!(v(&s, "A2"), Value::text("ext-text"));
    assert_eq!(v(&s, "A3"), Value::Number(0.0));
    assert_eq!(v(&s, "A4"), Value::Number(50.0));
    s.execute("cell.set", json!({"cell": "A4", "input": "=A1+9"})).unwrap();
    assert_eq!(v(&s, "A4"), Value::Number(51.0));
}

#[test]
fn external_no_cache_propagates_error_not_stale_local_cache() {
    let (s, _) = ext_open(&ext_zip(&ext_rows(false), &[Some("")], true));
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Ref));
    assert_eq!(v(&s, "A4"), Value::Error(cella_core::CellError::Ref), "the stale 50 must not survive");
}

#[test]
fn external_conflict_keeps_saved_cell_value_and_warns() {
    let part43 = r#"<row r="2"><cell r="B2"><v>43</v></cell></row>"#;
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f><v>42</v></c></row>"#;
    let (s, opened) = ext_open(&ext_zip(rows, &[Some(part43)], true));
    assert_eq!(v(&s, "A1"), Value::Number(42.0), "the saved cell value wins the conflict");
    let warnings = opened["warnings"].to_string();
    assert!(warnings.contains("external link [1]") && warnings.contains("differ"), "conflict warning: {warnings}");
}

#[test]
fn external_mixed_expression_uses_part_value_only() {
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2+B1</f></c><c r="B1"><v>1</v></c></row>"#;
    let part = r#"<row r="2"><cell r="B2"><v>42</v></cell></row>"#;
    let (s, _) = ext_open(&ext_zip(rows, &[Some(part)], true));
    assert_eq!(v(&s, "A1"), Value::Number(43.0));
    let (s, _) = ext_open(&ext_zip(rows, &[Some("")], true));
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Ref), "no part data: the mixed formula errors whole");
}

#[test]
fn external_part_error_empty_string_and_false_are_values() {
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f><v>42</v></c><c r="A2"><f>'[1]SrcSheet'!$B$3</f></c><c r="A3"><f>'[1]SrcSheet'!$B$4</f></c></row>"#;
    let part = r#"<row r="2"><cell r="B2" t="e"><v>#DIV/0!</v></cell></row><row r="3"><cell r="B3" t="str"><v></v></cell></row><row r="4"><cell r="B4" t="b"><v>0</v></cell></row>"#;
    let (s, opened) = ext_open(&ext_zip(rows, &[Some(part)], true));
    assert!(opened["warnings"].to_string().contains("saved errors from external data"), "the structured error gets its own summary: {opened}");
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Div0), "a real part error is not masked by the cell cache");
    assert_eq!(v(&s, "A2"), Value::text(""), "an explicitly empty string is a value");
    assert_eq!(v(&s, "A3"), Value::Bool(false));
}

#[test]
fn external_manual_recalc_keeps_resolved_values() {
    let (mut s, _) = ext_open(&ext_zip(&ext_rows(false), &[Some(EXT_PART_ROWS)], true));
    assert_eq!(v(&s, "A1"), Value::Number(42.0));
    s.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(42.0));
    assert_eq!(v(&s, "A4"), Value::Number(50.0));
}

#[test]
fn external_missing_first_book_keeps_second_index() {
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f></c><c r="A2"><f>'[2]SrcSheet'!$B$2</f></c></row>"#;
    let part2 = r#"<row r="2"><cell r="B2"><v>43</v></cell></row>"#;
    let (s, opened) = ext_open(&ext_zip(rows, &[None, Some(part2)], true));
    assert_eq!(v(&s, "A2"), Value::Number(43.0), "book 2 must not be renumbered into book 1: {opened}");
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Ref));
}

#[test]
fn external_damaged_second_book_keeps_first() {
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f></c><c r="A2"><f>'[2]SrcSheet'!$B$2</f></c></row>"#;
    let part1 = r#"<row r="2"><cell r="B2"><v>42</v></cell></row>"#;
    let (s, _) = ext_open(&ext_zip(rows, &[Some(part1), Some("<<not xml")], true));
    assert_eq!(v(&s, "A1"), Value::Number(42.0));
    assert_eq!(v(&s, "A2"), Value::Error(cella_core::CellError::Ref));
}

#[test]
fn external_undo_restores_saved_result() {
    let (mut s, _) = ext_open(&ext_zip(&ext_rows(true), &[Some("")], true));
    assert_eq!(v(&s, "A1"), Value::Number(42.0));
    s.execute("cell.set", json!({"cell": "B1", "input": "5"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "=B1"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(5.0));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(42.0), "undo restores the file's saved result with the formula");
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(5.0));
}

#[test]
fn external_edit_away_and_back_does_not_resurrect() {
    let (mut s, _) = ext_open(&ext_zip(&ext_rows(true), &[Some("")], true));
    s.execute("cell.set", json!({"cell": "B1", "input": "5"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "=B1"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "='[1]SrcSheet'!$B$2"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Ref), "the edit dropped the saved result for good");
}

#[test]
fn external_copy_does_not_carry_saved_result_but_cut_does() {
    let (mut s, _) = ext_open(&ext_zip(&ext_rows(true), &[Some("")], true));
    s.execute("edit.copy", json!({"range": "A1"})).unwrap();
    s.execute("selection.set", json!({"range": "C1"})).unwrap();
    s.execute("edit.paste", json!({"at": "C1"})).unwrap();
    assert_eq!(v(&s, "C1"), Value::Error(cella_core::CellError::Ref), "a copy has no saved result of its own");
    assert_eq!(v(&s, "A1"), Value::Number(42.0));
    s.execute("edit.cut", json!({"range": "A1"})).unwrap();
    s.execute("selection.set", json!({"range": "D1"})).unwrap();
    s.execute("edit.paste", json!({"at": "D1"})).unwrap();
    assert_eq!(v(&s, "D1"), Value::Number(42.0), "a cut carries the saved result with the cell");
}

#[test]
fn external_style_only_change_keeps_saved_result() {
    let (mut s, _) = ext_open(&ext_zip(&ext_rows(true), &[Some("")], true));
    s.execute("home.bold", json!({"range": "A1"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(42.0));
    s.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(42.0), "restyling must not drop the saved external result");
}

#[test]
fn external_insert_row_carries_saved_result() {
    let (mut s, _) = ext_open(&ext_zip(&ext_rows(true), &[Some("")], true));
    s.execute("home.insertRows", json!({"rows": "1:1"})).unwrap();
    assert_eq!(v(&s, "A2"), Value::Number(42.0), "the cell moved down with its saved result");
    assert_eq!(v(&s, "A5"), Value::Number(50.0), "the local dependent followed");
}

#[test]
fn external_two_documents_resolve_independently() {
    let part42 = r#"<row r="2"><cell r="B2"><v>42</v></cell></row>"#;
    let part43 = r#"<row r="2"><cell r="B2"><v>43</v></cell></row>"#;
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2</f></c></row>"#;
    let (mut s, _) = ext_open(&ext_zip(rows, &[Some(part42)], true));
    let bytes43 = ext_zip(rows, &[Some(part43)], true);
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let path = std::env::temp_dir().join(format!("cella-extcache2-{}-{nonce}.xlsx", std::process::id()));
    std::fs::write(&path, &bytes43).unwrap();
    s.execute("file.open", json!({"path": path})).unwrap();
    let _ = std::fs::remove_file(&path);
    let at = CellRef::parse("A1").unwrap();
    let values: Vec<Value> = s.documents().iter().map(|d| d.wb.sheet(0).unwrap().value(at)).collect();
    assert_eq!(values, vec![Value::Number(42.0), Value::Number(43.0)], "each document keeps its own book 1");
}

#[test]
fn external_unquoted_form_resolves() {
    let rows = r#"<row r="1"><c r="A1"><f>[1]SrcSheet!$B$2</f><v>42</v></c><c r="A2"><f>-[1]SrcSheet!$B$2</f></c></row>"#;
    let part42 = r#"<row r="2"><cell r="B2"><v>42</v></cell></row>"#;
    let (s, _) = ext_open(&ext_zip(rows, &[Some(part42)], true));
    assert_eq!(v(&s, "A1"), Value::Number(42.0));
    assert_eq!(v(&s, "A2"), Value::Number(-42.0));
}

#[test]
fn external_unary_is_not_a_pure_reference() {
    // Negation with a conflicting part value: the negation applies to the structured
    // value; the saved whole-cell result (-42) must not be treated as the reference's.
    let rows = r#"<row r="1"><c r="A1"><f>-'[1]SrcSheet'!$B$2</f><v>-42</v></c></row>"#;
    let part43 = r#"<row r="2"><cell r="B2"><v>43</v></cell></row>"#;
    let (s, _) = ext_open(&ext_zip(rows, &[Some(part43)], true));
    assert_eq!(v(&s, "A1"), Value::Number(-43.0));
    // Negation without part data: no fallback to the old whole-cell result.
    let (s, _) = ext_open(&ext_zip(rows, &[Some("")], true));
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Ref));
    // Percent likewise reads the structured value only.
    let rows = r#"<row r="1"><c r="A1"><f>'[1]SrcSheet'!$B$2%</f></c></row>"#;
    let part42 = r#"<row r="2"><cell r="B2"><v>42</v></cell></row>"#;
    let (s, _) = ext_open(&ext_zip(rows, &[Some(part42)], true));
    assert_eq!(v(&s, "A1"), Value::Number(0.42));
}

#[test]
fn external_error_only_cache_counts_unresolved_not_fallback() {
    let rows = r#"<row r="1"><c r="A1" t="e"><f>'[1]SrcSheet'!$B$2</f><v>#REF!</v></c><c r="A2" t="e"><f>'[1]SrcSheet'!$B$3</f><v>#REF!</v></c><c r="A3" t="e"><f>'[1]SrcSheet'!$B$4</f><v>#REF!</v></c></row>"#;
    let (s, opened) = ext_open(&ext_zip(rows, &[Some("")], true));
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Ref));
    let warnings = opened["warnings"].to_string();
    assert!(warnings.contains("external link [1]: 3 references have no cached data"), "{warnings}");
    assert!(!warnings.contains("kept from saved cell caches"), "{warnings}");
}

#[test]
fn external_fallback_survives_save_and_reopen() {
    let (mut s, _) = ext_open(&ext_zip(&ext_rows(true), &[Some("")], true));
    assert_eq!(v(&s, "A1"), Value::Number(42.0));
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let out = std::env::temp_dir().join(format!("cella-extcache-out-{}-{nonce}.xlsx", std::process::id()));
    s.execute("file.saveAs", json!({"path": out})).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    let _ = std::fs::remove_file(&out);
    let (s2, _) = ext_open(&bytes);
    assert_eq!(v(&s2, "A1"), Value::Number(42.0), "the written cache is the next open's saved result");
    assert_eq!(v(&s2, "A4"), Value::Number(50.0));
}

/// A typo like `report.cvs` must not quietly write an XLSX under that name and adopt it as the
/// document's file.
#[test]

fn saving_to_an_unknown_extension_is_refused() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-unknown-ext-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    for name in ["report.cvs", "report"] {
        let path = dir.join(name);
        let e = s.execute("file.save", json!({"path": path})).unwrap_err().to_string();
        assert!(e.contains(".xlsx"), "{name}: {e}");
        assert!(!path.exists(), "{name} was written");
    }
    let d = s.doc().unwrap();
    assert!(d.path.is_none());
    assert!(d.is_dirty());
    assert!(s.execute("file.saveBytes", json!({"format": "foo"})).is_err());
    s.execute("file.save", json!({"path": dir.join("report.csv")})).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

/// An XLSX opened by its content under an unknown extension (`budget.dat`) saves back to its own
/// file as XLSX; a Save As to another unknown extension is still refused.
#[test]

fn an_xlsx_opened_under_an_unknown_extension_saves_back_as_xlsx() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-dat-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("budget.dat");
    let mut src = s();
    src.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    std::fs::write(&path, crate::io::save_bytes(&src.doc().unwrap().wb, "book.xlsx").unwrap()).unwrap();
    let mut s = s();
    s.execute("file.open", json!({"path": path})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "2"})).unwrap();
    s.execute("file.save", json!({})).unwrap();
    assert!(!s.doc().unwrap().is_dirty());
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(cella_xlsx::sniff(&bytes), cella_xlsx::Format::Xlsx);
    let (wb, _) = crate::io::open_bytes("book.xlsx", &bytes).unwrap();
    assert_eq!(wb.active().unwrap().value(CellRef::parse("A1").unwrap()), Value::Number(2.0));
    assert!(s.execute("file.saveAs", json!({"path": dir.join("copy.foo")})).is_err());
    assert!(!dir.join("copy.foo").exists());
    // A text file under an unknown extension opens as CSV: Save doesn't turn it into an XLSX.
    let notes = dir.join("notes.dat");
    std::fs::write(&notes, "a,b\r\n").unwrap();
    s.execute("file.open", json!({"path": notes})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "c"})).unwrap();
    assert!(s.execute("file.save", json!({})).is_err());
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "a,b\r\n");
    std::fs::remove_dir_all(dir).unwrap();
}

/// The spill files `stem` leaves in `dir`. On Unix the name is removed as soon as the page file is
/// open, so a listing only ever sees one on Windows and on platforms that keep the name.
fn spill_files(dir: &std::path::Path, stem: &str) -> Vec<std::path::PathBuf> {
    let prefix = format!(".cella-spill-{stem}-");
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with(&prefix)))
        .collect()
}

/// A workbook that pages is spilled beside the document, not into the temp directory (which may be
/// a tmpfs, silently negating paging), and the spill is gone when the document closes.
#[test]

fn opening_a_paged_workbook_spills_beside_it_and_not_in_temp() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-spill-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("quarterly.xlsx");
    let mut src = s();
    src.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3]]})).unwrap();
    src.execute("cell.set", json!({"cell": "B1", "input": "=A1*2"})).unwrap();
    std::fs::write(&path, crate::io::save_bytes(&src.doc().unwrap().wb, "quarterly.xlsx").unwrap()).unwrap();
    assert!(spill_files(&dir, "quarterly").is_empty(), "the folder starts clean");
    assert!(spill_files(&std::env::temp_dir(), "quarterly").is_empty(), "and so does the temp directory");

    let mut s = s();
    {
        let _forced = crate::io::ForcedPaging::on();
        s.execute("file.open", json!({"path": path})).unwrap();
    }
    let spill = {
        let d = s.doc().unwrap();
        let sheet = d.wb.active().unwrap();
        let spill = sheet.cells.page_file_path().expect("the opened sheet pages").to_path_buf();
        assert_eq!(spill.parent(), Some(dir.as_path()), "the spill went beside the workbook");
        let name = spill.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        assert!(name.starts_with(".cella-spill-quarterly-"), "{name}");
        assert_eq!(sheet.cells.iter().count(), 4, "every cell is still there");
        assert_eq!(sheet.cells.get(CellRef::parse("B1").unwrap()).map(|cell| cell.value), Some(Value::Number(2.0)));
        spill
    };
    assert!(spill_files(&std::env::temp_dir(), "quarterly").is_empty(), "nothing of ours landed in temp");
    // Windows keeps the name while the handle is open (delete-on-close); Unix unlinked it at birth,
    // so the folder is clean even before the document closes.
    #[cfg(unix)]
    {
        assert!(!spill.exists(), "the spill has no name once it is open");
        assert!(spill_files(&dir, "quarterly").is_empty(), "the folder is clean while the workbook is open");
    }
    #[cfg(windows)]
    {
        assert!(spill.exists(), "the spill exists while it is open");
        assert_eq!(spill_files(&dir, "quarterly"), vec![spill.clone()], "the spill is in the workbook's folder");
    }

    assert_eq!(s.execute("file.close", json!({})).unwrap()["closed"], true, "closing is clean");
    assert!(!spill.exists(), "closing the document removes the spill");
    assert!(spill_files(&dir, "quarterly").is_empty());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "only the workbook is left");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A document folder the spill cannot be created in is not a reason to open without paging: the
/// temp directory answers. (Root ignores the folder's permissions, so the test skips itself there.)
#[test]
#[cfg(unix)]
fn a_read_only_document_folder_falls_back_to_temp() {
    use std::os::unix::fs::PermissionsExt;
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-spill-ro-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("book.xlsx");
    let mut src = s();
    src.execute("cell.set", json!({"cell": "A1", "input": "7"})).unwrap();
    std::fs::write(&path, crate::io::save_bytes(&src.doc().unwrap().wb, "book.xlsx").unwrap()).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let probe = dir.join("probe");
    if std::fs::write(&probe, b"root can write here").is_ok() {
        let _ = std::fs::remove_file(&probe);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        return;
    }
    let mut s = s();
    {
        let _forced = crate::io::ForcedPaging::on();
        s.execute("file.open", json!({"path": path})).unwrap();
    }
    {
        let d = s.doc().unwrap();
        let sheet = d.wb.active().unwrap();
        let spill = sheet.cells.page_file_path().expect("the sheet pages anyway");
        assert_eq!(spill.parent(), Some(std::env::temp_dir().as_path()), "the temp directory answered");
        assert_eq!(sheet.cells.get(CellRef::parse("A1").unwrap()).map(|cell| cell.value), Some(Value::Number(7.0)));
    }
    drop(s);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn validation_formulas_are_relative_and_see_the_new_value() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "B1", "values": [[1], [100]]})).unwrap();
    s.execute("data.validation", json!({"range": "A1:A2", "type": "custom", "formula1": "=A1>10"})).unwrap();
    s.execute("data.validation", json!({"range": "C1:C2", "type": "whole", "operator": "lessOrEqual", "formula1": "=B1"})).unwrap();
    let ok = |s: &mut Session, cell: &str, input: &str| s.execute("data.validate", json!({"cell": cell, "input": input})).unwrap()["ok"] == true;
    assert!(ok(&mut s, "A1", "20"));
    assert!(!ok(&mut s, "A2", "5"));
    assert!(ok(&mut s, "C2", "50"));
    assert!(!ok(&mut s, "C1", "50"));
}

#[test]
fn samples_build() {
    for (name, _) in crate::sample::SAMPLES {
        let wb = crate::sample::build(name).unwrap_or_else(|| panic!("sample {name}"));
        assert!(!wb.sheets[0].cells.is_empty());
    }
}

/// Original minimal BIFF12 records, built in source rather than a vendor workbook fixture.
fn xlsb_fixture() -> Vec<u8> {
    use std::io::{Cursor, Write};
    fn wide(s: &str) -> Vec<u8> {
        let units: Vec<_> = s.encode_utf16().collect();
        (units.len() as u32).to_le_bytes().into_iter().chain(units.into_iter().flat_map(u16::to_le_bytes)).collect()
    }
    fn record(out: &mut Vec<u8>, id: u16, payload: &[u8]) {
        if id < 128 {
            out.push(id as u8);
        } else {
            out.extend([(id as u8 & 127) | 128, (id >> 7) as u8]);
        }
        let mut size = payload.len();
        while size >= 128 {
            out.push((size as u8 & 127) | 128);
            size >>= 7;
        }
        out.push(size as u8);
        out.extend(payload);
    }
    let mut book = vec![];
    record(&mut book, 131, &[]); // BeginBook
    record(&mut book, 143, &[]); // BeginBundleShs
    let mut bundle = vec![0; 4]; // Visible
    bundle.extend(1u32.to_le_bytes());
    bundle.extend(wide("rId1"));
    bundle.extend(wide("Imported"));
    record(&mut book, 156, &bundle);
    record(&mut book, 144, &[]);
    record(&mut book, 132, &[]);
    let mut sheet = vec![];
    record(&mut sheet, 129, &[]); // BeginSheet
    record(&mut sheet, 145, &[]); // BeginSheetData
    record(&mut sheet, 0, &[0; 17]); // Row 0, no spans
    let mut numeric = vec![0; 8]; // A1, default style
    numeric.extend(42.0f64.to_le_bytes());
    numeric.extend([0; 2]); // Formula flags
    numeric.extend(3u32.to_le_bytes());
    numeric.extend([0x1e, 42, 0]); // PtgInt(42)
    numeric.extend(0u32.to_le_bytes());
    record(&mut sheet, 9, &numeric); // FmlaNum
    let mut text = 1u32.to_le_bytes().to_vec(); // B1
    text.extend(0u32.to_le_bytes());
    text.extend(wide("Original data"));
    record(&mut sheet, 6, &text);
    // C1: 42^2 (PtgPow is outside the decoded subset), cached as 1764. The cache is
    // kept and a warning reports the unsupported formula instead of decoding it.
    let mut added = 2u32.to_le_bytes().to_vec(); // C1
    added.extend([0; 4]);
    added.extend(1764.0f64.to_le_bytes());
    added.extend([0; 2]); // Formula flags
    added.extend(7u32.to_le_bytes());
    added.extend([0x1e, 42, 0, 0x1e, 2, 0, 0x07]); // PtgInt(42) PtgInt(2) PtgPow
    added.extend(0u32.to_le_bytes());
    record(&mut sheet, 9, &added); // FmlaNum
    record(&mut sheet, 146, &[]);
    record(&mut sheet, 130, &[]);
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let types = br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/xl/workbook.bin" ContentType="application/vnd.ms-excel.sheet.binary.macroEnabled.main"/><Override PartName="/xl/worksheets/sheet1.bin" ContentType="application/vnd.ms-excel.worksheet"/></Types>"#;
    let rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.bin"/></Relationships>"#;
    let book_rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.bin"/></Relationships>"#;
    for (name, data) in [
        ("[Content_Types].xml", types.as_slice()),
        ("_rels/.rels", rels.as_slice()),
        ("xl/_rels/workbook.bin.rels", book_rels.as_slice()),
        ("xl/workbook.bin", book.as_slice()),
        ("xl/worksheets/sheet1.bin", sheet.as_slice()),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn replacing_a_spilling_formula_clears_its_spill() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "=SEQUENCE(3)"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=SUM(A1:A3)"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "2"})).unwrap();
    assert_eq!((v(&s, "A2"), v(&s, "A3"), v(&s, "B1")), (Value::Empty, Value::Empty, Value::Number(2.0)));
    s.execute("cell.set", json!({"cell": "A1", "input": "=SEQUENCE(3)"})).unwrap();
    s.execute("edit.clearContents", json!({"range": "A1"})).unwrap();
    assert_eq!((v(&s, "A2"), v(&s, "B1")), (Value::Empty, Value::Number(0.0)));
}

#[test]
fn clearing_a_spill_past_65536_cells_updates_a_late_dependent() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "=SEQUENCE(65537)"})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "=A65536"})).unwrap();
    s.execute("cell.set", json!({"cell": "C2", "input": "=A65537"})).unwrap();
    assert_eq!(v(&s, "C2"), Value::Number(65537.0));
    s.execute("cell.set", json!({"cell": "A1", "input": "5"})).unwrap();
    assert_eq!((v(&s, "C1"), v(&s, "C2")), (Value::Number(0.0), Value::Number(0.0)));
}

#[test]
fn range_ending_in_index_recalculates() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "B6", "input": "=SUM(C3:INDEX(B9:C11,2,2))"})).unwrap();
    s.execute("cell.set", json!({"cell": "C5", "input": "2"})).unwrap();
    assert_eq!(v(&s, "B6"), Value::Number(2.0));
}

#[test]
fn structural_edits_move_spills_with_their_formula() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A5", "input": "=SEQUENCE(3)"})).unwrap();
    s.execute("home.deleteRows", json!({"rows": "1:1"})).unwrap();
    let col = |s: &Session| (4..=7).map(|r| v(s, &format!("A{r}"))).collect::<Vec<_>>();
    assert_eq!(col(&s), [Value::Number(1.0), Value::Number(2.0), Value::Number(3.0), Value::Empty]);
    s.execute("home.deleteRows", json!({"rows": "4:4"})).unwrap();
    assert_eq!(col(&s), [Value::Empty, Value::Empty, Value::Empty, Value::Empty]);
}

#[test]
fn a_full_recalc_leaves_a_contested_spill_with_the_array_that_owned_it() {
    // Two arrays whose areas overlap: the one that got there first keeps the cells, the later one
    // is #SPILL!. A full recalculation used to lay them out in row-major order instead, handing
    // the cells to L2 and changing what K7 showed (found by the command-sequence fuzzer).
    let mut s = s();
    s.execute("cell.set", json!({"cell": "K7", "input": "=SEQUENCE(7,4)"})).unwrap();
    s.execute("cell.set", json!({"cell": "L2", "input": "=SEQUENCE(6,5)"})).unwrap();
    assert_eq!((v(&s, "K7"), v(&s, "L2")), (Value::Number(1.0), Value::Error(cella_core::CellError::Spill)));
    s.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!((v(&s, "K7"), v(&s, "L2")), (Value::Number(1.0), Value::Error(cella_core::CellError::Spill)));
    // The other order: the array entered first owns L2:Q7, and F9 keeps it there.
    let mut s = self::s();
    s.execute("cell.set", json!({"cell": "L2", "input": "=SEQUENCE(6,5)"})).unwrap();
    s.execute("cell.set", json!({"cell": "K7", "input": "=SEQUENCE(7,4)"})).unwrap();
    assert_eq!((v(&s, "L2"), v(&s, "K7")), (Value::Number(1.0), Value::Error(cella_core::CellError::Spill)));
    s.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!((v(&s, "L2"), v(&s, "K7")), (Value::Number(1.0), Value::Error(cella_core::CellError::Spill)));
}

#[test]
fn an_array_that_reads_its_own_spill_is_circular() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["H1", "H2"], [1, 2], [3, 4], [5, 6], [7, 8], [9, 10]]})).unwrap();
    // TRANSPOSE(A1:B6) at A2 would spill over A2:B6, which its own source reads: Excel calls that
    // a circular reference, and the values it would write must not replace the source.
    s.execute("cell.set", json!({"cell": "A2", "input": "=TRANSPOSE(A1:B6)"})).unwrap();
    assert_eq!(v(&s, "A2"), Value::Error(cella_core::CellError::Circ));
    assert_eq!(v(&s, "B2"), Value::Number(2.0));
    s.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!(v(&s, "A2"), Value::Error(cella_core::CellError::Circ));
    // A formula away from its source still spills, and reads the #CIRC! the other cell holds.
    s.execute("cell.set", json!({"cell": "D1", "input": "=TRANSPOSE(A1:B6)"})).unwrap();
    assert_eq!((v(&s, "D1"), v(&s, "D2")), (Value::Text("H1".into()), Value::Text("H2".into())));
    assert_eq!((v(&s, "E1"), v(&s, "E2")), (Value::Error(cella_core::CellError::Circ), Value::Number(2.0)));
}

#[test]
fn clearing_a_distant_blocker_unblocks_the_spill() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "=SEQUENCE(100)"})).unwrap();
    s.execute("cell.set", json!({"cell": "A90", "input": "x"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Spill));
    s.execute("edit.clearContents", json!({"range": "A90"})).unwrap();
    assert_eq!((v(&s, "A1"), v(&s, "A100")), (Value::Number(1.0), Value::Number(100.0)));
}

#[test]
fn a_spill_that_goes_away_unblocks_another() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "F8", "input": "=SEQUENCE(5)"})).unwrap();
    s.execute("cell.set", json!({"cell": "E10", "input": "=SEQUENCE(1,3)"})).unwrap();
    assert_eq!(v(&s, "E10"), Value::Error(cella_core::CellError::Spill));
    // Blocking F8's array frees F10 for E10's.
    s.execute("cell.set", json!({"cell": "F9", "input": "0"})).unwrap();
    assert_eq!(v(&s, "F8"), Value::Error(cella_core::CellError::Spill));
    assert_eq!((v(&s, "E10"), v(&s, "G10")), (Value::Number(1.0), Value::Number(3.0)));
}

#[test]
fn an_array_reading_another_arrays_spill_is_updated() {
    // G5 is evaluated before D11 in the same pass, so it first reads D11's old spill.
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "1"})).unwrap();
    s.execute("cell.set", json!({"cell": "D11", "input": "=SEQUENCE(1,3,A1)"})).unwrap();
    s.execute("cell.set", json!({"cell": "G5", "input": "=UNIQUE(VSTACK(F9:F12,A1))"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "10"})).unwrap();
    assert_eq!((v(&s, "G6"), v(&s, "G7")), (Value::Number(12.0), Value::Number(10.0)));
    s.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!((v(&s, "G6"), v(&s, "G7")), (Value::Number(12.0), Value::Number(10.0)));
}

#[test]
fn indirect_reads_a_spill_laid_out_in_the_same_pass() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "F5", "input": "=SEQUENCE(2,2,7)"})).unwrap();
    s.execute("home.insertRows", json!({"rows": "3:3"})).unwrap();
    s.execute("cell.set", json!({"cell": "E5", "input": "=INDIRECT(\"F7\")"})).unwrap();
    assert_eq!(v(&s, "E5"), Value::Number(9.0));
    s.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!(v(&s, "E5"), Value::Number(9.0));
}

#[test]
fn every_command_survives_empty_params() {
    let mut s = Session::new();
    s.execute("file.new", json!({"sample": "sales"})).unwrap();
    for spec in crate::command_specs() {
        if matches!(
            spec.id,
            "file.close" | "file.open" | "file.save" | "file.saveAs" | "file.exportCsv" | "file.exportHtml" | "insert.picture" | "view.closeWindow"
        ) {
            continue;
        }
        let _ = s.execute(spec.id, json!({}));
        let _ = s.execute(spec.id, json!([1, 2]));
        let _ = s.execute(spec.id, json!({"range": "ZZZ999999999", "cell": "", "sheet": 99}));
    }
}

#[test]
fn non_object_params_do_not_panic_in_wrapper_commands() {
    // Issue #516.
    for cmd in ["pageLayout.themeColors", "pageLayout.background", "home.drawBorder"] {
        for params in [json!([]), json!(5), json!("x"), json!(true)] {
            let mut s = s();
            let r = s.execute(cmd, params.clone());
            assert!(!matches!(r, Err(crate::EngineError::Internal(..))), "{cmd} {params}: {r:?}");
        }
    }
    // A saved script step forwards its params unchanged into the same call.
    let mut s = s();
    s.execute("automate.newScript", json!({"name": "bad", "commands": [{"command": "home.drawBorder", "params": []}]})).unwrap();
    let r = s.execute("automate.runScript", json!({"name": "bad"}));
    assert!(!matches!(r, Err(crate::EngineError::Internal(..))), "script: {r:?}");
}

fn fmt_of(s: &Session, a: &str) -> String {
    let wb = &s.doc().unwrap().wb;
    let sh = wb.active().unwrap();
    wb.styles.get(sh.style_id(CellRef::parse(a).unwrap())).num_fmt.as_str().to_string()
}

#[test]
fn checkboxes_keep_values_toggle_and_delete_in_two_passes() {
    // Issue #196.
    let mut s = s();
    s.execute("cell.set", json!({"cell": "B1", "input": "hi"})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "TRUE"})).unwrap();
    s.execute("insert.checkbox", json!({"range": "A1:B2"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Bool(false), "an empty cell starts unchecked");
    assert_eq!(v(&s, "B1"), Value::from("hi"), "other values stay");
    s.execute("cell.toggleCheckbox", json!({"cell": "A1"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Bool(true));
    // Space over a selection toggles only checkbox cells; an emptied checkbox counts as FALSE.
    s.execute("cell.set", json!({"cell": "A2", "input": ""})).unwrap();
    s.execute("selection.set", json!({"range": "A2:C2"})).unwrap();
    s.execute("cell.toggleCheckbox", json!({})).unwrap();
    assert_eq!(v(&s, "A2"), Value::Bool(true));
    s.execute("selection.set", json!({"range": "C1"})).unwrap();
    s.execute("cell.toggleCheckbox", json!({})).unwrap();
    assert_eq!(v(&s, "C1"), Value::Bool(true), "a plain TRUE is not a checkbox");
    // Delete: checked boxes are unchecked first, then the boxes go.
    s.execute("edit.clearContents", json!({"range": "A1:A2"})).unwrap();
    assert_eq!((v(&s, "A1"), v(&s, "A2")), (Value::Bool(false), Value::Bool(false)));
    assert_eq!(fmt_of(&s, "A1"), "checkbox");
    s.execute("edit.clearContents", json!({"range": "A1:A2"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Empty);
    assert_ne!(fmt_of(&s, "A1"), "checkbox");
    // Clear Formats removes the box and keeps the value (B2 was checked by the selection toggle).
    s.execute("edit.clearFormats", json!({"range": "B2"})).unwrap();
    assert_eq!(v(&s, "B2"), Value::Bool(true));
    assert_ne!(fmt_of(&s, "B2"), "checkbox");
}

#[test]
fn checkboxes_survive_xlsx_as_cell_controls() {
    let mut s = s();
    s.execute("insert.checkbox", json!({"range": "A1:A2"})).unwrap();
    s.execute("cell.toggleCheckbox", json!({"cell": "A1"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "0.5"})).unwrap();
    reopen(&mut s);
    assert_eq!(fmt_of(&s, "A1"), "checkbox");
    assert_eq!(fmt_of(&s, "A2"), "checkbox");
    assert_eq!(fmt_of(&s, "B1"), "General");
    assert_eq!(v(&s, "A1"), Value::Bool(true));
    assert_eq!(v(&s, "A2"), Value::Bool(false));
}

#[test]
fn file_options_reports_settings_and_asks_for_the_options_page() {
    let mut s = Session::new();
    // No workbook: nothing to report, but still no error.
    assert_eq!(s.execute("file.options", json!({})).unwrap(), json!({"calculation": null}));
    s.take_ui_requests();
    s.new_workbook();
    s.execute("formulas.calculationOptions", json!({"mode": "manual", "iterative": true})).unwrap();
    let before = s.active().unwrap().wb.clone();
    let r = s.execute("file.options", json!({})).unwrap();
    assert_eq!(r["calculation"]["mode"], "manual");
    assert_eq!(r["calculation"]["iterative"], true);
    assert!(matches!(s.take_ui_requests().as_slice(), [crate::UiRequest::Dialog(name, _)] if name == "options"));
    assert_eq!(s.active().unwrap().wb, before, "Options never changes the workbook");
}

fn reopen(s: &mut Session) {
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "x.xlsx", "base64": b64})).unwrap();
}

#[test]
fn calculation_options_enable_iterative_calculation() {
    let mut s = s();
    let near = |s: &Session, a: &str, want: f64| {
        let got = v(s, a).as_f64().unwrap_or(f64::NAN);
        assert!((got - want).abs() < 0.002, "{a} = {:?}", v(s, a));
    };
    s.execute("cell.set", json!({"cell": "A1", "input": "=(A2+10)/2"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "=A1"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Circ));
    assert!(!s.doc().unwrap().calc.circular.is_empty());
    // Switching it on recalculates the loop.
    let r = s.execute("formulas.calculationOptions", json!({"iterative": true})).unwrap();
    assert_eq!(r, json!({"mode": "Automatic", "iterative": true, "maxIterations": 100, "maxChange": 0.001, "precisionAsDisplayed": false}));
    near(&s, "A1", 10.0);
    near(&s, "A2", 10.0);
    assert!(s.doc().unwrap().calc.circular.is_empty());
    // Empty params change nothing and report the settings.
    let r = s.execute("formulas.calculationOptions", json!({})).unwrap();
    assert_eq!(r["iterative"], true);
    // Limits are kept within Excel's: 1–32767 iterations, a non-negative change.
    let r = s.execute("formulas.calculationOptions", json!({"maxIterations": 0, "maxChange": -0.5})).unwrap();
    assert_eq!((r["maxIterations"].as_u64(), r["maxChange"].as_f64()), (Some(1), Some(0.5)));
    let r = s.execute("formulas.calculationOptions", json!({"maxIterations": 100000, "maxChange": 0.0001})).unwrap();
    assert_eq!((r["maxIterations"].as_u64(), r["maxChange"].as_f64()), (Some(32767), Some(0.0001)));
    // Saved with the workbook.
    reopen(&mut s);
    let calc = s.doc().unwrap().wb.calc.clone();
    assert_eq!((calc.iterative, calc.max_iterations, calc.max_change), (true, 32767, 0.0001));
    near(&s, "A1", 10.0);
    // Undo brings the previous settings back.
    s.execute("formulas.calculationOptions", json!({"iterative": false})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Error(cella_core::CellError::Circ));
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.doc().unwrap().wb.calc.iterative);
    near(&s, "A1", 10.0);
}

fn chart_data(s: &mut Session) {
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [["", "Open", "High", "Low", "Close"], ["Mon", 10, 14, 9, 12], ["Tue", 12, 15, 11, 14], ["Wed", 14, 16, 10, 11], ["Thu", 11, 13, 8, 9], ["Fri", 9, 12, 7, 11], ["Sat", 11, 15, 10, 14]]}),
    )
    .unwrap();
}

#[test]
fn every_chart_kind_survives_xlsx() {
    use cella_model::ChartKind;
    let kinds = [
        ("combo", ChartKind::Combo),
        ("stock", ChartKind::Stock),
        ("histogram", ChartKind::Histogram),
        ("boxWhisker", ChartKind::BoxWhisker),
        ("waterfall", ChartKind::Waterfall),
        ("funnel", ChartKind::Funnel),
        ("treemap", ChartKind::Treemap),
        ("sunburst", ChartKind::Sunburst),
        ("column", ChartKind::ColumnClustered),
        ("line", ChartKind::Line),
        ("scatter", ChartKind::Scatter),
    ];
    for (t, kind) in kinds {
        let mut s = s();
        chart_data(&mut s);
        s.execute("insert.chart", json!({"type": t, "range": "A1:E7", "title": "Week"})).unwrap();
        let before = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
        assert_eq!(before.kind, kind);
        reopen(&mut s);
        assert!(s.doc().unwrap().wb.names.is_empty(), "{t}");
        let after = &s.doc().unwrap().wb.active().unwrap().charts[0];
        assert_eq!(after.kind, kind, "{t}");
        assert_eq!(after.title.as_deref(), Some("Week"), "{t}");
        // Chartex kinds have no classic style number in the file, so a new one starts at the style
        // its reader reports (2) rather than changing from 1 on the first save.
        assert_eq!(after.style, before.style, "{t}");
        assert_eq!(after.series.len(), before.series.len(), "{t}");
        for (a, b) in after.series.iter().zip(&before.series) {
            assert_eq!((&a.name, &a.values, &a.color), (&b.name, &b.values, &b.color), "{t}");
            // A histogram bins its values; it has no categories in the file.
            if kind != ChartKind::Histogram {
                assert_eq!(a.categories, b.categories, "{t}");
            }
        }
    }
}

#[test]
fn a_stock_chart_needs_three_or_four_series() {
    use cella_model::ChartKind;
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["", "High", "Low"], ["Mon", 14, 9], ["Tue", 15, 11]]})).unwrap();
    // Two series cannot be written as a stock chart (the file format wants 3 or 4), so the command
    // refuses instead of saving a line chart under the same name.
    let err = s.execute("insert.chart", json!({"type": "stock", "range": "A1:C3"})).unwrap_err().to_string();
    assert!(err.contains("3 or 4 columns"), "{err}");
    assert!(s.doc().unwrap().wb.active().unwrap().charts.is_empty());
    // Changing an existing chart to stock is checked before the edit, so it keeps its kind.
    s.execute("insert.chart", json!({"type": "line", "range": "A1:C3"})).unwrap();
    let err = s.execute("chart.set", json!({"type": "stock"})).unwrap_err().to_string();
    assert!(err.contains("3 or 4 columns"), "{err}");
    assert_eq!(s.doc().unwrap().wb.active().unwrap().charts[0].kind, ChartKind::Line);
    // Three columns of numbers (high, low, close) is a stock chart, and the file keeps the kind.
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "stock", "range": "A1:E7"})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().charts[1].kind, ChartKind::Stock);
    reopen(&mut s);
    assert_eq!(s.doc().unwrap().wb.active().unwrap().charts[1].kind, ChartKind::Stock);
}

#[test]
fn scatter_of_two_columns_is_one_series_with_the_first_as_x() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["X", "Y"], [1, 10], [2, 20], [3, 30]]})).unwrap();
    s.execute("insert.chart", json!({"type": "scatter", "range": "A1:B4"})).unwrap();
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    assert_eq!(c.series.len(), 1);
    assert_eq!(c.series[0].values, "Sheet1!$B$2:$B$4");
    assert_eq!(c.series[0].categories.as_deref(), Some("Sheet1!$A$2:$A$4"));
    // Select Data on the scatter chart and Switch Row/Column rebuild the series the same way.
    s.execute("chart.selectData", json!({"range": "A2:B4"})).unwrap();
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    assert_eq!(c.series.len(), 1);
    assert_eq!(c.series[0].categories.as_deref(), Some("Sheet1!$A$2:$A$4"));
    s.execute("range.setValues", json!({"range": "D1", "values": [[1, 2, 3, 4], [10, 20, 30, 40]]})).unwrap();
    s.execute("chart.selectData", json!({"range": "D1:G2"})).unwrap();
    s.execute("chart.switchRowColumn", json!({})).unwrap();
    s.execute("chart.switchRowColumn", json!({})).unwrap();
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    assert!(c.by_rows);
    assert_eq!(c.series.len(), 1);
    assert_eq!(c.series[0].values, "Sheet1!$D$2:$G$2");
    assert_eq!(c.series[0].categories.as_deref(), Some("Sheet1!$D$1:$G$1"));
}

#[test]
fn whole_sheet_selection_stays_within_the_data() {
    // On an empty sheet with everything selected these filled or scanned every cell of the
    // sheet, running out of memory or time.
    let mut s = s();
    s.execute("edit.selectAll", json!({})).unwrap();
    for cmd in ["edit.fillDown", "edit.fillRight", "edit.fillUp", "edit.fillLeft", "data.removeDuplicates"] {
        s.execute(cmd, json!({})).unwrap();
    }
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2], [3, 4], [5, 6]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1:XFD1048576"})).unwrap();
    s.execute("edit.fillUp", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Number(5.0));
    assert!(s.execute("edit.fillDown", json!({"range": "A1:Z1000000"})).is_err(), "too large to fill");
    assert!(s.execute("edit.autoFill", json!({"source": "A1:XFD1048576", "target": "A1"})).is_err(), "too large to fill");
    s.execute("range.setValues", json!({"range": "D1", "values": [[1], [1], [2]]})).unwrap();
    let r = s.execute("data.removeDuplicates", json!({"range": "D:D", "header": false})).unwrap();
    assert_eq!((r["removed"].clone(), r["remaining"].clone()), (json!(1), json!(2)));
    assert!(s.execute("data.removeDuplicates", json!({"range": "A1:XFD1048576", "header": false})).is_ok());
}

#[test]
fn whole_columns_and_rows_ignore_merges_but_cell_ranges_take_them_whole() {
    // As in Excel: a merged A2:C2 doesn't widen a click on column B's header to A:C, nor a
    // merged B2:B4 a click on row 3's header to rows 2:4; a cell range still takes them whole.
    let mut s = s();
    s.execute("home.mergeCenter", json!({"range": "A2:C2"})).unwrap();
    s.execute("home.mergeCenter", json!({"range": "E2:E4"})).unwrap();
    let sel = |s: &mut Session, range: &str| s.execute("selection.set", json!({"range": range})).unwrap()["selection"].clone();
    assert_eq!(sel(&mut s, "B:B"), "B:B");
    assert_eq!(sel(&mut s, "A:B"), "A:B");
    assert_eq!(sel(&mut s, "3:3"), "3:3");
    assert_eq!(sel(&mut s, "B1:B3"), "A1:C3");
    assert_eq!(sel(&mut s, "E3"), "E2:E4");
}

#[test]
fn parity_counts() {
    let (done, total) = crate::catalog::parity();
    assert!(total > 250);
    assert!(done > 150, "parity {done}/{total}");
}

#[test]
fn switch_row_column_on_a_chart_read_from_a_file() {
    let mut s = s();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [["", "North", "South", "East", "West"], ["Mon", 10, 14, 9, 12], ["Tue", 12, 15, 11, 14], ["Wed", 14, 16, 10, 11], ["Thu", 11, 13, 8, 9], ["Fri", 9, 12, 7, 11], ["Sat", 11, 15, 10, 14]]}),
    )
    .unwrap();
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "x.xlsx", "base64": b64})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    assert_eq!((chart(&s).source, chart(&s).series.len()), (None, 4));
    s.execute("chart.switchRowColumn", json!({})).unwrap();
    let c = chart(&s);
    assert!(c.by_rows);
    assert_eq!(c.source.as_deref(), Some("Sheet1!A1:E7"));
    assert_eq!(c.series.len(), 6);
    assert_eq!(c.series[0].name.as_deref(), Some("Sheet1!$A$2"));
    assert_eq!(c.series[0].categories.as_deref(), Some("Sheet1!$B$1:$E$1"));
    assert_eq!(c.series[0].values, "Sheet1!$B$2:$E$2");
    s.execute("chart.switchRowColumn", json!({})).unwrap();
    assert_eq!(chart(&s).series.len(), 4);
}

#[test]
fn chart_trendlines_are_added_saved_and_removed() {
    use cella_model::TrendlineKind;
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "line", "range": "A1:E7"})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    s.execute("chart.addElement", json!({"element": "trendline", "series": 1, "type": "linearForecast", "displayEquation": true})).unwrap();
    s.execute("chart.addElement", json!({"element": "trendline", "series": 1, "type": "polynomial", "order": 9})).unwrap();
    s.execute("chart.addElement", json!({"element": "trendline", "series": 3, "type": "movingAverage", "period": 3})).unwrap();
    let c = chart(&s);
    assert!(c.series[0].trendlines.is_empty());
    let t = &c.series[1].trendlines;
    assert_eq!((t.len(), t[0].kind, t[0].forward, t[0].display_equation), (2, TrendlineKind::Linear, 2.0, true));
    assert_eq!(t[1].kind, TrendlineKind::Polynomial(6), "order clamps to Excel's 2..6");
    assert_eq!(c.series[3].trendlines[0].kind, TrendlineKind::MovingAverage(3));
    let info = s.execute("document.inspect", json!({})).unwrap();
    assert_eq!(info["sheets"][0]["charts"][0]["trendlines"], json!(["Linear", "Polynomial(6)", "MovingAverage(3)"]));
    assert!(s.execute("chart.addElement", json!({"element": "trendline", "series": 9})).is_err());
    assert!(s.execute("chart.addElement", json!({"element": "trendline", "type": "cubic"})).is_err());
    reopen(&mut s);
    let after = chart(&s);
    assert_eq!(after.series[1].trendlines, c.series[1].trendlines);
    assert_eq!(after.series[3].trendlines, c.series[3].trendlines);
    s.execute("chart.addElement", json!({"element": "trendline", "on": false})).unwrap();
    assert!(chart(&s).series.iter().all(|se| se.trendlines.is_empty()));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(chart(&s).series[1].trendlines.len(), 2);
}

#[test]
fn trendlines_are_refused_on_charts_that_cannot_show_them() {
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "pie", "range": "A1:B7"})).unwrap();
    assert!(s.execute("chart.addElement", json!({"element": "trendline"})).is_err());
    assert!(s.doc().unwrap().wb.active().unwrap().charts[0].series[0].trendlines.is_empty());
}

#[test]
fn switch_row_column_with_whole_column_refs_is_bounded() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["", "North", "South"], ["Mon", 10, 14], ["Tue", 12, 15], ["Wed", 14, 16]]}))
        .unwrap();
    s.execute("insert.chart", json!({"type": "column", "range": "A1:C4"})).unwrap();
    // As read from a file: no source block, series over whole columns.
    let whole = |s: &mut Session| {
        let c = &mut std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb).sheet_mut(0).unwrap().charts[0];
        c.source = None;
        c.by_rows = false;
        c.series.truncate(2);
        for (i, col) in ["B", "C"].iter().enumerate() {
            c.series[i].name = None;
            c.series[i].categories = Some("Sheet1!$A:$A".into());
            c.series[i].values = format!("Sheet1!${col}:${col}");
        }
    };
    whole(&mut s);
    s.execute("chart.switchRowColumn", json!({})).unwrap();
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    assert!(c.by_rows);
    // Clipped to the used rows, not a million series.
    assert_eq!(c.series.len(), 3);
    // A used range that is itself enormous is refused rather than charted.
    s.execute("cell.set", json!({"cell": "C1048576", "input": "1"})).unwrap();
    whole(&mut s);
    assert!(s.execute("chart.switchRowColumn", json!({})).is_err());
    assert_eq!(s.doc().unwrap().wb.active().unwrap().charts[0].series.len(), 2);
}

#[test]
fn switch_row_column_follows_inserted_and_deleted_lines() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["", "Q1", "Q2"], ["North", 1, 2], ["South", 3, 4]]})).unwrap();
    s.execute("insert.chart", json!({"range": "A1:C3", "type": "column", "at": "F1"})).unwrap();
    s.execute("home.insertRows", json!({"rows": "1:1"})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().charts[0].source.as_deref(), Some("Sheet1!A2:C4"));
    s.execute("chart.switchRowColumn", json!({})).unwrap();
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    let values: Vec<&str> = c.series.iter().map(|x| x.values.as_str()).collect();
    assert_eq!(values, ["Sheet1!$B$3:$C$3", "Sheet1!$B$4:$C$4"]);
    let names: Vec<Option<&str>> = c.series.iter().map(|x| x.name.as_deref()).collect();
    assert_eq!(names, [Some("Sheet1!$A$3"), Some("Sheet1!$A$4")]);
    assert_eq!(c.series[0].categories.as_deref(), Some("Sheet1!$B$2:$C$2"));
    // Columns shift the source too.
    s.execute("home.insertColumns", json!({"cols": "A:A"})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().charts[0].source.as_deref(), Some("Sheet1!B2:D4"));
    // Deleting the whole block leaves no stale source behind.
    s.execute("home.deleteRows", json!({"rows": "2:4"})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().charts[0].source, None);
}

#[test]
fn ink_strokes_stay_ink() {
    let mut s = s();
    // A rough closed box stays an ink stroke (ink-to-shape was removed with the feature).
    let pts: Vec<[f64; 2]> = vec![[100.0, 100.0], [200.0, 102.0], [201.0, 180.0], [99.0, 181.0], [101.0, 104.0]];
    s.execute("draw.stroke", json!({"points": pts})).unwrap();
    let sh = s.doc().unwrap().wb.active().unwrap().clone();
    assert_eq!(sh.shapes.len(), 1);
    assert_eq!(sh.shapes[0].kind, cella_model::ShapeKind::Ink);
    s.execute("draw.stroke", json!({"points": [[0.0, 0.0], [50.0, 10.0], [120.0, 30.0]]})).unwrap();
    assert!(s.execute("draw.stroke", json!({"points": [[1.0, 1.0]]})).is_err());
}

#[test]
fn xlsb_import_keeps_cached_values_and_reports_limits() {
    let bytes = xlsb_fixture();
    assert_eq!(cella_xlsx::sniff(&bytes), cella_xlsx::Format::Xlsb);
    for name in ["source.xlsb", "source.xlsx"] {
        let mut s = s();
        let r = s.execute("file.open", json!({"name": name, "base64": crate::io::base64_encode(&bytes)})).unwrap();
        assert!(!r["warnings"].as_array().unwrap().is_empty());
        assert!(
            r["warnings"].as_array().unwrap().iter().any(|w| w.as_str().is_some_and(|t| t.contains("unsupported"))),
            "the unsupported PtgPow formula is reported: {r:?}"
        );
        assert!(s.take_ui_requests().iter().any(|r| matches!(r, crate::UiRequest::Message(_))));
        assert!(s.doc().unwrap().path.is_none());
        assert!(s.doc().unwrap().display_title().ends_with(".xlsx"));
        assert_eq!(v(&s, "A1"), Value::Number(42.0));
        assert_eq!(v(&s, "B1"), Value::from("Original data"));
        // A1's single PtgInt decodes to the live formula =42, cached value included.
        let a1 = CellRef::parse("A1").unwrap();
        assert_eq!(s.doc().unwrap().wb.active().unwrap().cell(a1).unwrap().formula.as_ref().and_then(|f| f.text_at(a1)).as_deref(), Some("42"));
        // C1's PtgPow formula is outside the decoded subset: its cache is kept as a
        // plain value, with the warning asserted above.
        assert_eq!(v(&s, "C1"), Value::Number(1764.0));
        assert!(s.doc().unwrap().wb.active().unwrap().cell(CellRef::parse("C1").unwrap()).unwrap().formula.is_none());
        s.execute("cell.set", json!({"cell": "B1", "input": "Changed"})).unwrap();
        assert_eq!(v(&s, "A1"), Value::Number(42.0)); // =42 recalculates to the same constant.
        let saved = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
        s.execute("file.open", json!({"name": "imported.xlsx", "base64": saved["base64"]})).unwrap();
        assert_eq!(v(&s, "A1"), Value::Number(42.0));
        // The decoded formula is still a live formula after the XLSX round-trip.
        assert_eq!(s.doc().unwrap().wb.active().unwrap().cell(a1).unwrap().formula.as_ref().and_then(|f| f.text_at(a1)).as_deref(), Some("42"));
    }
}

#[test]

fn xlsb_import_never_reuses_source_as_save_target() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-xlsb-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let bytes = xlsb_fixture();
    for name in ["source.xlsb", "disguised.xlsx"] {
        let path = dir.join(name);
        std::fs::write(&path, &bytes).unwrap();
        let mut s = s();
        s.execute("file.open", json!({"path": path})).unwrap();
        s.take_ui_requests();
        s.execute("cell.set", json!({"cell": "A1", "input": "43"})).unwrap();
        s.execute("file.save", json!({})).unwrap();
        assert!(s.take_ui_requests().iter().any(|r| matches!(r, crate::UiRequest::Dialog(name, _) if name == "saveAs")));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(s.execute("file.saveAs", json!({"path": dir.join("source.xlsb")})).is_err());
        assert!(s.execute("file.saveBytes", json!({"format": "xlsb"})).is_err());
        let output = dir.join("converted.xlsx");
        s.execute("file.saveAs", json!({"path": output})).unwrap();
        assert!(!s.doc().unwrap().is_dirty());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        s.execute("file.open", json!({"name": "converted.xlsx", "base64": crate::io::base64_encode(&std::fs::read(output).unwrap())})).unwrap();
        assert_eq!(v(&s, "A1"), Value::Number(43.0));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// A one-sheet Excel 97-2003 workbook ([MS-CFB] container, [MS-XLS] BIFF8 stream) built in code:
/// A1 = 42 and A2 = `A1*2` with its cached result.
fn xls_fixture() -> Vec<u8> {
    fn rec(id: u16, payload: &[u8]) -> Vec<u8> {
        [&id.to_le_bytes()[..], &(payload.len() as u16).to_le_bytes(), payload].concat()
    }
    let bof = |dt: u16| rec(0x0809, &[&0x0600u16.to_le_bytes()[..], &dt.to_le_bytes(), &[0; 12]].concat());
    let sheet = [
        bof(0x0010),
        rec(0x0203, &[&[0u8, 0, 0, 0, 0, 0][..], &42f64.to_le_bytes()].concat()),
        rec(0x0006, &[&[1u8, 0, 0, 0, 0, 0][..], &84f64.to_le_bytes(), &[0; 6], &[9, 0, 0x44, 0, 0, 0, 0xC0, 0x1E, 2, 0, 0x05]].concat()),
        rec(0x000A, &[]),
    ]
    .concat();
    let globals = |pos: u32| [bof(0x0005), rec(0x0085, &[&pos.to_le_bytes()[..], &[0, 0, 3, 0], b"Old"].concat()), rec(0x000A, &[])].concat();
    let stream = [globals(globals(0).len() as u32), sheet].concat();
    // Sectors: 0 FAT, 1 directory, 2 mini FAT, 3 mini stream container.
    let mut b = vec![0u8; 512 * 5];
    let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
    put(0, &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    put(26, &3u16.to_le_bytes());
    put(30, &9u16.to_le_bytes());
    put(32, &6u16.to_le_bytes());
    put(44, &1u32.to_le_bytes());
    put(48, &1u32.to_le_bytes());
    put(56, &4096u32.to_le_bytes());
    put(60, &2u32.to_le_bytes());
    put(64, &1u32.to_le_bytes());
    put(68, &0xFFFF_FFFEu32.to_le_bytes());
    for i in 1..109 {
        put(76 + i * 4, &0xFFFF_FFFFu32.to_le_bytes());
    }
    for (i, v) in [0xFFFF_FFFDu32, 0xFFFF_FFFE, 0xFFFF_FFFE, 0xFFFF_FFFE].iter().enumerate() {
        put(512 + i * 4, &v.to_le_bytes());
    }
    for i in 4..128 {
        put(512 + i * 4, &0xFFFF_FFFFu32.to_le_bytes());
    }
    let minis = stream.len().div_ceil(64);
    for i in 0..128 {
        let next = if i + 1 < minis {
            i as u32 + 1
        } else if i + 1 == minis {
            0xFFFF_FFFE
        } else {
            0xFFFF_FFFF
        };
        put(512 * 3 + i * 4, &next.to_le_bytes());
    }
    let entry = |k: usize, name: &str, kind: u8, child: u32, start: u32, size: u32, put: &mut dyn FnMut(usize, &[u8])| {
        let at = 512 * 2 + k * 128;
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        put(at, &units);
        put(at + 64, &(units.len() as u16 + 2).to_le_bytes());
        put(at + 66, &[kind, 1]);
        put(at + 68, &[0xFF; 8]);
        put(at + 76, &child.to_le_bytes());
        put(at + 116, &start.to_le_bytes());
        put(at + 120, &size.to_le_bytes());
    };
    entry(0, "Root Entry", 5, 1, 3, 512, &mut put);
    entry(1, "Workbook", 2, 0xFFFF_FFFF, 0, stream.len() as u32, &mut put);
    put(512 * 4, &stream);
    b
}

#[test]
fn xls_import_keeps_formulas_and_never_saves_back_to_xls() {
    let bytes = xls_fixture();
    assert_eq!(cella_xlsx::sniff(&bytes), cella_xlsx::Format::Xls);
    let mut s = s();
    let r = s.execute("file.open", json!({"name": "legacy.xls", "base64": crate::io::base64_encode(&bytes)})).unwrap();
    assert!(r["warnings"][0].as_str().unwrap().contains("97-2003"));
    assert_eq!(r["sheets"], json!(["Old"]));
    let d = s.doc().unwrap();
    assert!(d.path.is_none());
    assert_eq!(d.display_title(), "legacy (imported).xlsx");
    assert_eq!(v(&s, "A2"), Value::Number(84.0));
    // The formula is live: editing its input recalculates it.
    s.execute("cell.set", json!({"cell": "A1", "input": "50"})).unwrap();
    assert_eq!(v(&s, "A2"), Value::Number(100.0));
    assert!(s.execute("file.saveBytes", json!({"format": "xls"})).is_err());
    assert!(s.execute("file.saveBytes", json!({"format": "xlsx"})).is_ok());
}

#[test]
fn malformed_xlsb_keeps_the_current_workbook() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "Keep me"})).unwrap();
    assert!(s.execute("file.open", json!({"name": "bad.xlsb", "base64": crate::io::base64_encode(b"not a workbook")})).is_err());
    assert_eq!(s.documents().len(), 1);
    assert_eq!(v(&s, "A1"), Value::from("Keep me"));
    assert!(s.doc().unwrap().is_dirty());
}

/// A 2×2 PNG, so objects can be injected into a workbook in tests.
fn tiny_png() -> Vec<u8> {
    let img = image::RgbaImage::from_raw(2, 2, vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 0, 0, 0, 0]).unwrap();
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    png
}

fn add_image(s: &mut Session, cell: &str, mode: cella_model::AnchorMode) -> u32 {
    let d = s.doc_mut().unwrap();
    let wb = std::sync::Arc::make_mut(&mut d.wb);
    let id = wb.next_object_id();
    wb.sheet_mut(0).unwrap().images.push(cella_model::Image {
        id,
        anchor: cella_model::Anchor { cell: CellRef::parse(cell).unwrap(), dx: 0.0, dy: 0.0, width: 40.0, height: 40.0, mode },
        data: tiny_png().into(),
        mime: "image/png".into(),
        alt: String::new(),
    });
    id
}

fn image_cell(s: &Session, id: u32) -> Option<CellRef> {
    s.doc().unwrap().wb.active().unwrap().images.iter().find(|i| i.id == id).map(|i| i.anchor.cell)
}

/// Every undo step holds a copy of the workbook. A picture's bytes and the VBA project are shared
/// between those copies instead of copied into each: a 20 MB picture used to cost another 20 MB
/// for every cell typed on its sheet, up to 100 steps (2 GB).
#[test]
fn undo_steps_share_picture_and_macro_bytes() {
    let mut s = s();
    s.execute("insert.picture", json!({"base64": crate::io::base64_encode(&tiny_png()), "at": "C3"})).unwrap();
    std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb).vba_project = Some(b"vba".to_vec().into());
    for i in 1..=3 {
        s.execute("cell.set", json!({"cell": format!("A{i}"), "input": i.to_string()})).unwrap();
    }
    let d = s.doc().unwrap();
    let live = &d.wb.active().unwrap().images[0].data;
    let vba = d.wb.vba_project.as_ref().unwrap();
    assert_eq!(**live, tiny_png());
    assert!(d.undo.len() >= 3);
    for step in d.undo.iter().filter(|h| !h.wb.active().unwrap().images.is_empty()) {
        assert!(std::sync::Arc::ptr_eq(&step.wb.active().unwrap().images[0].data, live), "{}", step.label);
    }
    for step in d.undo.iter().rev().take(3) {
        assert!(std::sync::Arc::ptr_eq(step.wb.vba_project.as_ref().unwrap(), vba), "{}", step.label);
    }
    // Undo and redo still give the picture back as it was.
    s.execute("edit.undo", json!({"steps": 3})).unwrap();
    assert_eq!(*s.doc().unwrap().wb.active().unwrap().images[0].data, tiny_png());
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(*s.doc().unwrap().wb.active().unwrap().images[0].data, tiny_png());
}

/// Issue #5: images anchored in cells follow their row when the sheet is sorted.
#[test]
fn sort_moves_anchored_images_with_their_rows() {
    use cella_model::AnchorMode;
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Score"], ["b", 2], ["c", 3], ["a", 1]]})).unwrap();
    // One picture per data row, in its own row.
    let ib = add_image(&mut s, "A2", AnchorMode::MoveAndSize);
    let ic = add_image(&mut s, "A3", AnchorMode::MoveAndSize);
    let ia = add_image(&mut s, "A4", AnchorMode::MoveAndSize);
    s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
    s.execute("data.sortAscending", json!({"header": true, "column": "A"})).unwrap();
    // Ascending by name: b, c, a → a, b, c. Each picture lands in its row's new home.
    assert_eq!(image_cell(&s, ib), Some(CellRef::parse("A3").unwrap()));
    assert_eq!(image_cell(&s, ic), Some(CellRef::parse("A4").unwrap()));
    assert_eq!(image_cell(&s, ia), Some(CellRef::parse("A2").unwrap()));
}

/// An `absolute`-pinned object stays exactly where it was drawn across a sort and a row delete.
#[test]
fn absolute_objects_ignore_sort_and_structural_edits() {
    use cella_model::AnchorMode;
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Score"], ["b", 2], ["c", 3], ["a", 1]]})).unwrap();
    let pinned = add_image(&mut s, "A3", AnchorMode::Absolute);
    s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
    s.execute("data.sortAscending", json!({"header": true, "column": "A"})).unwrap();
    assert_eq!(image_cell(&s, pinned), Some(CellRef::parse("A3").unwrap()));
    s.execute("home.deleteRows", json!({"rows": "2:2"})).unwrap();
    assert_eq!(image_cell(&s, pinned), Some(CellRef::parse("A3").unwrap()));
}

/// A "move but don't size" object follows its row across a sort but keeps its size.
#[test]
fn move_only_objects_follow_but_do_not_resize() {
    use cella_model::AnchorMode;
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "N"], ["b", 2], ["a", 1]]})).unwrap();
    let id = add_image(&mut s, "A2", AnchorMode::MoveOnly);
    s.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    s.execute("data.sortAscending", json!({"column": "A"})).unwrap();
    // "a" moved to row 2 and "b" to row 3, so the image follows from A2 to A3.
    assert_eq!(image_cell(&s, id), Some(CellRef::parse("A3").unwrap()));
    let a = s.doc().unwrap().wb.active().unwrap().images.iter().find(|i| i.id == id).unwrap().anchor;
    assert_eq!((a.width, a.height), (40.0, 40.0));
}

/// `object.setAnchorMode` changes how an object follows its cells.
#[test]
fn set_anchor_mode_changes_following() {
    use cella_model::AnchorMode;
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "N"], ["b", 2], ["a", 1]]})).unwrap();
    let id = add_image(&mut s, "A2", AnchorMode::MoveAndSize);
    let r = s.execute("object.setAnchorMode", json!({"kind": "image", "id": id, "mode": "dontMoveOrSizeWithCells"})).unwrap();
    assert_eq!(r["mode"], "absolute");
    s.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    s.execute("data.sortAscending", json!({"column": "A"})).unwrap();
    // Pinned absolute: it stays put even though its row moved.
    assert_eq!(image_cell(&s, id), Some(CellRef::parse("A2").unwrap()));
    // A bad mode is rejected, not silently ignored.
    assert!(s.execute("object.setAnchorMode", json!({"kind": "image", "id": id, "mode": "sideways"})).is_err());
}

/// A sort moves only objects anchored inside the sorted block on both axes: a picture beside
/// the block (same rows, other columns) stays where it is.
#[test]
fn sort_leaves_objects_outside_the_block_alone() {
    use cella_model::AnchorMode;
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Name", "Score"], ["b", 2], ["c", 3], ["a", 1]]})).unwrap();
    let beside = add_image(&mut s, "Z3", AnchorMode::MoveAndSize);
    let inside = add_image(&mut s, "B3", AnchorMode::MoveAndSize);
    s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
    s.execute("data.sortAscending", json!({"header": true, "column": "A"})).unwrap();
    assert_eq!(image_cell(&s, beside), Some(CellRef::parse("Z3").unwrap()));
    // "c" moved from row 3 to row 4, taking the picture in B3 with it.
    assert_eq!(image_cell(&s, inside), Some(CellRef::parse("B4").unwrap()));
}

/// Inserted pictures default to Excel's "Move but don't size with cells".
#[test]
fn inserted_pictures_move_but_do_not_size() {
    let mut s = s();
    let b64 = crate::io::base64_encode(&tiny_png());
    let id = s.execute("insert.picture", json!({"base64": b64, "at": "C3"})).unwrap()["image"].as_u64().unwrap() as u32;
    let mode = |s: &Session| s.doc().unwrap().wb.active().unwrap().images.iter().find(|i| i.id == id).unwrap().anchor.mode;
    assert_eq!(mode(&s), cella_model::AnchorMode::MoveOnly);
    let b64 = crate::io::base64_encode(&tiny_png());
    let id2 = s.execute("insert.picture", json!({"base64": b64, "mode": "absolute"})).unwrap()["image"].as_u64().unwrap() as u32;
    let m2 = s.doc().unwrap().wb.active().unwrap().images.iter().find(|i| i.id == id2).unwrap().anchor.mode;
    assert_eq!(m2, cella_model::AnchorMode::Absolute);
}

/// `object.setAnchorMode` needs a real object kind.
#[test]
fn set_anchor_mode_rejects_unknown_kind() {
    use cella_model::AnchorMode;
    let mut s = s();
    let id = add_image(&mut s, "A2", AnchorMode::MoveAndSize);
    for kind in [json!(""), json!("widget"), serde_json::Value::Null] {
        assert!(s.execute("object.setAnchorMode", json!({"kind": kind, "id": id, "mode": "absolute"})).is_err());
    }
    let mode = |s: &Session| s.doc().unwrap().wb.active().unwrap().images[0].anchor.mode;
    assert_eq!(mode(&s), AnchorMode::MoveAndSize);
    s.execute("object.setAnchorMode", json!({"kind": "image", "id": id, "mode": "moveOnly"})).unwrap();
    assert_eq!(mode(&s), AnchorMode::MoveOnly);
}

fn original_cell_picture() -> Vec<u8> {
    let image = image::RgbaImage::from_fn(4, 2, |x, _| if x < 2 { image::Rgba([240, 60, 40, 255]) } else { image::Rgba([20, 100, 240, 128]) });
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    png
}

fn insert_cell_picture(s: &mut Session, at: &str, alt: &str) {
    s.execute("insert.picture", json!({"placement": "cell", "at": at, "base64": crate::io::base64_encode(&original_cell_picture()), "alt": alt}))
        .unwrap();
}

fn cell_picture(s: &Session, at: &str) -> Option<std::sync::Arc<cella_model::CellPicture>> {
    s.doc().unwrap().wb.active().unwrap().cell_pictures.get(&CellRef::parse(at).unwrap()).cloned()
}

#[test]
fn cell_picture_insert_validates_content_preserves_style_and_replaces_with_undo() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "B2", "input": "old"})).unwrap();
    s.execute("home.bold", json!({"range": "B2"})).unwrap();
    for bytes in [b"not an image".as_slice(), b"GIF89a", &original_cell_picture()[..24]] {
        assert!(s.execute("insert.picture", json!({"placement": "cell", "at": "B2", "base64": crate::io::base64_encode(bytes)})).is_err());
        assert_eq!(v(&s, "B2"), Value::from("old"));
    }
    insert_cell_picture(&mut s, "B2", "Original picture");
    assert_eq!(v(&s, "B2"), Value::Error(cella_core::CellError::Value));
    let state = s.execute("cell.get", json!({"cell": "B2"})).unwrap();
    assert_eq!(state["type"], "picture");
    assert_eq!(state["text"], "#VALUE!");
    assert_eq!(state["input"], "");
    assert_eq!(state["picture"]["alt"], "Original picture");
    assert!(state["picture"].get("data").is_none());
    assert_eq!(state["style"]["font"]["bold"], true);
    assert!(s.doc().unwrap().wb.active().unwrap().images.is_empty());
    s.execute("cell.set", json!({"cell": "B2", "input": "=2+3"})).unwrap();
    assert!(cell_picture(&s, "B2").is_none());
    assert_eq!(v(&s, "B2"), Value::Number(5.0));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(cell_picture(&s, "B2").unwrap().alt, "Original picture");
    s.execute("range.setValues", json!({"range": "B2", "values": [[7]]})).unwrap();
    assert!(cell_picture(&s, "B2").is_none());
    let mut jpeg = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(2, 1, image::Rgb([60, 80, 100])))
        .write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
        .unwrap();
    s.execute("insert.picture", json!({"placement": "cell", "at": "D2", "base64": crate::io::base64_encode(&jpeg), "mime": "wrong/client-mime"}))
        .unwrap();
    assert_eq!(cell_picture(&s, "D2").unwrap().mime, "image/jpeg");
}

#[test]
fn cell_picture_clipboard_clear_and_structural_edits_keep_complete_payload() {
    let mut s = s();
    insert_cell_picture(&mut s, "B2", "moves with the row");
    let original = cell_picture(&s, "B2").unwrap();
    s.execute("edit.copy", json!({"range": "B2"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "values", "at": "D2"})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&original, &cell_picture(&s, "D2").unwrap()));
    s.execute("home.bold", json!({"range": "C1"})).unwrap();
    s.execute("edit.copy", json!({"range": "C1"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "formats", "at": "D2"})).unwrap();
    assert_eq!(cell_picture(&s, "D2").unwrap().alt, original.alt);
    s.execute("edit.clearFormats", json!({"range": "D2"})).unwrap();
    assert!(cell_picture(&s, "D2").is_some());
    s.execute("edit.clearContents", json!({"range": "D2"})).unwrap();
    assert!(cell_picture(&s, "D2").is_none());
    s.execute("cell.set", json!({"cell": "C1", "input": "3"})).unwrap();
    s.execute("edit.copy", json!({"range": "B2"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "values", "at": "C1", "operation": "add"})).unwrap();
    assert!(cell_picture(&s, "C1").is_none());
    assert_eq!(v(&s, "C1"), Value::Error(cella_core::CellError::Value));
    s.execute("home.insertRows", json!({"rows": "2:2"})).unwrap();
    s.execute("home.insertColumns", json!({"cols": "B:B"})).unwrap();
    assert_eq!(cell_picture(&s, "C3").unwrap().alt, original.alt);
    s.execute("edit.cut", json!({"range": "C3"})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Destination"})).unwrap();
    s.execute("edit.paste", json!({"at": "E4"})).unwrap();
    assert_eq!(cell_picture(&s, "E4").unwrap().alt, original.alt);
    assert!(s.doc().unwrap().wb.sheet(0).unwrap().cell(CellRef::parse("C3").unwrap()).is_none());
    s.execute("home.deleteColumns", json!({"cols": "E:E"})).unwrap();
    assert!(cell_picture(&s, "E4").is_none());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(cell_picture(&s, "E4").unwrap().data, original.data);
}

#[test]
fn cell_picture_follows_sort_filter_and_blocks_formula_spills() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Rank", "Picture"], [2], [1]]})).unwrap();
    insert_cell_picture(&mut s, "B2", "rank two");
    insert_cell_picture(&mut s, "B3", "rank one");
    s.execute("data.sort", json!({"range": "A1:B3", "header": true, "keys": [{"column": "A", "order": "asc"}]})).unwrap();
    assert_eq!(cell_picture(&s, "B2").unwrap().alt, "rank one");
    assert_eq!(cell_picture(&s, "B3").unwrap().alt, "rank two");
    s.execute("selection.set", json!({"range": "A1:B3"})).unwrap();
    s.execute("data.filter", json!({})).unwrap();
    s.execute("data.filterBy", json!({"column": "A", "values": ["1"]})).unwrap();
    assert!(s.doc().unwrap().wb.active().unwrap().is_row_hidden(2));
    assert!(cell_picture(&s, "B3").is_some());
    insert_cell_picture(&mut s, "D2", "spill obstruction");
    s.execute("cell.set", json!({"cell": "D1", "input": "=SEQUENCE(2)"})).unwrap();
    assert_eq!(v(&s, "D1"), Value::Error(cella_core::CellError::Spill));
    s.execute("edit.clearContents", json!({"range": "D2"})).unwrap();
    assert_eq!(v(&s, "D1"), Value::Number(1.0));
    assert_eq!(v(&s, "D2"), Value::Number(2.0));
}

#[test]
fn cell_picture_json_save_retains_content_and_pdf_draws_without_error_text() {
    let mut s = s();
    insert_cell_picture(&mut s, "B2", "original pixels");
    let saved = s.execute("file.saveBytes", json!({"format": "json"})).unwrap();
    s.execute("file.open", json!({"name": "pictures.json", "base64": saved["base64"]})).unwrap();
    assert_eq!(cell_picture(&s, "B2").unwrap().data, original_cell_picture());
    let pdf = s.execute("file.exportPdf", json!({"range": "A1:C3"})).unwrap();
    let data = crate::io::base64_decode(pdf["base64"].as_str().unwrap()).unwrap();
    let pdf_text = String::from_utf8_lossy(&data);
    assert!(pdf_text.contains("/Subtype /Image"));
    assert!(!pdf_text.contains("(#VALUE!) Tj"));
    s.execute("home.hideRows", json!({"rows": "2:2"})).unwrap();
    let pdf = s.execute("file.exportPdf", json!({"range": "A1:C3"})).unwrap();
    let data = crate::io::base64_decode(pdf["base64"].as_str().unwrap()).unwrap();
    assert!(!String::from_utf8_lossy(&data).contains("/Subtype /Image"));
}

#[test]
fn cell_picture_side_map_follows_fill_shift_merge_and_undo() {
    let mut s = s();
    insert_cell_picture(&mut s, "B2", "shared pixels");
    let original = cell_picture(&s, "B2").unwrap();
    s.execute("edit.fillDown", json!({"range": "B2:B4"})).unwrap();
    for at in ["B2", "B3", "B4"] {
        assert!(std::sync::Arc::ptr_eq(&original, &cell_picture(&s, at).unwrap()));
    }
    s.execute("edit.autoFill", json!({"source": "A2", "target": "A2:B2", "mode": "formats"})).unwrap();
    assert!(cell_picture(&s, "B2").is_some());
    s.execute("edit.autoFill", json!({"source": "A3", "target": "A3:B3", "mode": "copy"})).unwrap();
    assert!(cell_picture(&s, "B3").is_none());
    s.execute("home.insertCells", json!({"range": "B2", "shift": "down"})).unwrap();
    assert!(cell_picture(&s, "B2").is_none());
    assert!(cell_picture(&s, "B3").is_some());
    assert!(cell_picture(&s, "B5").is_some());
    s.execute("home.deleteCells", json!({"range": "B3", "shift": "up"})).unwrap();
    assert!(cell_picture(&s, "B3").is_none());
    assert!(cell_picture(&s, "B4").is_some());
    s.execute("home.mergeCells", json!({"range": "A4:B4"})).unwrap();
    assert!(cell_picture(&s, "B4").is_none());
    s.execute("edit.undo", json!({})).unwrap();
    assert!(cell_picture(&s, "B4").is_some());
    s.execute("edit.clearAll", json!({"range": "A1:C5"})).unwrap();
    assert!(s.doc().unwrap().wb.active().unwrap().cell_pictures.is_empty());
    insert_cell_picture(&mut s, "XFD1048576", "grid edge");
    assert!(s.execute("home.insertRows", json!({"rows": "1048576:1048576"})).is_err());
    assert_eq!(cell_picture(&s, "XFD1048576").unwrap().alt, "grid edge");
}

#[test]
fn cell_picture_cut_uses_live_source_after_edit() {
    for clear in [false, true] {
        let mut s = s();
        insert_cell_picture(&mut s, "B2", "original");
        s.execute("edit.cut", json!({"range": "B2"})).unwrap();
        if clear {
            s.execute("edit.clearContents", json!({"range": "B2"})).unwrap();
        } else {
            insert_cell_picture(&mut s, "B2", "replacement");
        }
        s.execute("edit.paste", json!({"at": "D2"})).unwrap();
        assert!(cell_picture(&s, "B2").is_none());
        if clear {
            assert!(cell_picture(&s, "D2").is_none());
            assert_eq!(v(&s, "D2"), Value::Empty);
        } else {
            assert_eq!(cell_picture(&s, "D2").unwrap().alt, "replacement");
            assert_eq!(v(&s, "D2"), Value::Error(cella_core::CellError::Value));
        }
    }
}

fn ymd(y: i64, m: i64, d: i64) -> Value {
    Value::Number(cella_core::date::serial_from_ymd(cella_core::DateSystem::D1900, y, m, d).unwrap())
}

fn series_date(seed: &str, range: &str, unit: &str) -> Session {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": seed})).unwrap();
    s.execute("edit.fillSeries", json!({"range": range, "direction": "columns", "type": "date", "dateUnit": unit})).unwrap();
    s
}

#[test]
fn fill_series_month_clamps_to_month_end() {
    let s = series_date("2026-01-31", "A1:A4", "month");
    assert_eq!(v(&s, "A1"), ymd(2026, 1, 31));
    assert_eq!(v(&s, "A2"), ymd(2026, 2, 28));
    assert_eq!(v(&s, "A3"), ymd(2026, 3, 31));
    assert_eq!(v(&s, "A4"), ymd(2026, 4, 30));
    // Mid-month seeds are untouched.
    let s = series_date("2026-01-15", "A1:A4", "month");
    assert_eq!(v(&s, "A4"), ymd(2026, 4, 15));
}

#[test]
fn fill_series_weekday_out_of_range_step_errors() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "45000"})).unwrap();
    let r = s.execute("edit.fillSeries", json!({"range": "A1:A2", "direction": "columns", "type": "date", "dateUnit": "weekday", "step": 1e12}));
    assert!(r.is_err());
    assert_eq!(v(&s, "A2"), Value::Empty);
}

#[test]
fn fill_series_month_leap_year() {
    let s = series_date("2028-01-31", "A1:A3", "month");
    assert_eq!(v(&s, "A2"), ymd(2028, 2, 29));
    assert_eq!(v(&s, "A3"), ymd(2028, 3, 31));
    let s = series_date("1996-01-31", "A1:A3", "month");
    assert_eq!(v(&s, "A2"), ymd(1996, 2, 29));
}

#[test]
fn fill_series_year_clamps_leap_day() {
    let s = series_date("2028-02-29", "A1:A5", "year");
    assert_eq!(v(&s, "A2"), ymd(2029, 2, 28));
    assert_eq!(v(&s, "A5"), ymd(2032, 2, 29));
}

#[test]
fn autofill_month_pattern_uses_workbook_date_system() {
    use std::sync::Arc;

    use cella_core::date::serial_from_ymd;
    use cella_core::{DateSystem, RangeRef};

    for sys in [DateSystem::D1900, DateSystem::D1904] {
        for (source, target, seeds, expected) in [
            ("A1:A2", "A1:A6", ["2026-01-31", "2026-03-31"], ["2026-01-31", "2026-03-31", "2026-05-31", "2026-07-31", "2026-09-30", "2026-11-30"]),
            ("A5:A6", "A1:A6", ["2026-09-30", "2026-11-30"], ["2026-01-30", "2026-03-30", "2026-05-30", "2026-07-30", "2026-09-30", "2026-11-30"]),
        ] {
            let mut s = s();
            Arc::make_mut(&mut s.doc_mut().unwrap().wb).date_system = sys;
            let start = RangeRef::parse(source).unwrap().start.a1();
            s.execute("range.setValues", json!({"range": start, "values": [[seeds[0]], [seeds[1]]]})).unwrap();
            s.execute("edit.autoFill", json!({"source": source, "target": target})).unwrap();
            for (row, date) in expected.iter().enumerate() {
                let parts: Vec<i64> = date.split('-').map(|p| p.parse().unwrap()).collect();
                let expected = Value::Number(serial_from_ymd(sys, parts[0], parts[1], parts[2]).unwrap());
                let cell = CellRef::new(row as u32, 0).a1();
                assert_eq!(v(&s, &cell), expected, "{sys:?} {source} -> {target}, {cell}: {date}");
            }
        }
    }
}

#[test]
fn autofill_month_pattern_clamps_to_month_end() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["2026-01-31"], ["2026-03-31"]]})).unwrap();
    s.execute("edit.autoFill", json!({"source": "A1:A2", "target": "A1:A6"})).unwrap();
    assert_eq!(v(&s, "A3"), ymd(2026, 5, 31));
    assert_eq!(v(&s, "A4"), ymd(2026, 7, 31));
    assert_eq!(v(&s, "A5"), ymd(2026, 9, 30));
    assert_eq!(v(&s, "A6"), ymd(2026, 11, 30));
}

#[test]
fn json_import_rebuilds_cell_store_bands_and_counts() {
    // #1008: the JSON reader trusted serialized band keys and the cached length. A file written
    // with a cell in the wrong band lost it from lookup, and a forged count underflowed on the
    // next removal.
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A5", "input": "keep"})).unwrap();
    let wb = &s.doc().unwrap().wb;
    let mut v: serde_json::Value = serde_json::to_value(&**wb).unwrap();
    {
        let cells = v["sheets"][0]["cells"].as_object_mut().unwrap();
        let bands = cells["bands"].as_object_mut().unwrap();
        let band = bands.remove("0").expect("the cell is in band 0");
        let cell = band["rows"]["4"]["0"].clone();
        // Off-grid rows never belong in a sheet, whatever band holds them.
        bands.insert("1".into(), band);
        bands.insert("16384".into(), json!({"rows": {"1048576": {"0": cell}}}));
        cells.insert("len".into(), json!(0));
    }
    let bytes = serde_json::to_vec(&v).unwrap();
    let (back, warnings) = crate::io::open_bytes("book.json", &bytes).unwrap();
    let sh = back.active().unwrap();
    let cell = sh.cell(CellRef::parse("A5").unwrap());
    assert_eq!(cell.map(|c| c.value.clone()), Some(Value::text("keep")), "the cell is found where its row says");
    assert_eq!(sh.cells.len(), 1, "the count is rebuilt from the cells");
    assert!(warnings.iter().any(|w| w.contains("outside the 1,048,576")), "{warnings:?}");
    // Removal stays consistent: the forged count used to underflow.
    let mut cells = sh.cells.clone();
    cells.remove(CellRef::parse("A5").unwrap());
    assert_eq!(cells.len(), 0);
}

#[test]
fn notes_comments_and_links_survive_a_json_save() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
    s.execute("review.newNote", json!({"cell": "A1", "text": "note", "author": "Example"})).unwrap();
    s.execute("review.newComment", json!({"cell": "B2", "text": "comment", "author": "Example"})).unwrap();
    s.execute("insert.link", json!({"cell": "C3", "target": "Sheet1!A1", "tooltip": "jump"})).unwrap();
    let wb = &s.doc().unwrap().wb;
    let bytes = crate::io::save_bytes(wb, "book.json").unwrap();
    let (back, _) = crate::io::open_bytes("book.json", &bytes).unwrap();
    let (before, after) = (wb.active().unwrap(), back.active().unwrap());
    assert_eq!((before.comments.len(), before.hyperlinks.len()), (2, 1));
    assert_eq!(after.comments, before.comments);
    assert_eq!(after.hyperlinks, before.hyperlinks);
    assert_eq!(after.cells, before.cells);
}

/// A cut moves the block's notes, hyperlinks and merged areas with it. The source's cells and
/// pictures were removed but the block's merges and notes were not, so one merged block became
/// two (an empty one left at the old place) and a note ended up on both the old and the new
/// cell. Hyperlinks were not transferred at all.
#[test]
fn a_cut_moves_the_sources_notes_hyperlinks_and_merges() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "x"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "y"})).unwrap();
    s.execute("review.newNote", json!({"cell": "A1", "text": "note", "author": "Example"})).unwrap();
    s.execute("insert.link", json!({"cell": "A1", "target": "https://example.com"})).unwrap();
    s.execute("home.mergeCells", json!({"range": "A1:B1"})).unwrap();

    s.execute("edit.cut", json!({"range": "A1:B1"})).unwrap();
    s.execute("edit.paste", json!({"at": "D1"})).unwrap();

    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    let (a1, d1) = (CellRef::parse("A1").unwrap(), CellRef::parse("D1").unwrap());
    assert_eq!(sh.merges, vec![cella_core::RangeRef::parse("D1:E1").unwrap()], "the old merge must not stay behind");
    assert!(!sh.comments.contains_key(&a1), "the note moved");
    assert!(sh.comments.contains_key(&d1), "the note is at the new cell");
    assert!(!sh.hyperlinks.contains_key(&a1), "the hyperlink moved");
    assert!(sh.hyperlinks.contains_key(&d1), "the hyperlink is at the new cell");
    // The cells themselves moved as before; E1 is covered by the pasted merge (merging
    // A1:B1 cleared B1, so only the anchor's content travels).
    assert_eq!(v(&s, "D1"), Value::text("x"));
    assert!(v(&s, "A1").is_empty() && v(&s, "B1").is_empty());
}

/// Page Layout ▸ Print Titles: naming one axis must not clear the other. `print_titles` read
/// both `rows` and `cols` into `Option`s and assigned both unconditionally, so
/// `{"rows":"2:2"}` silently dropped the repeated columns from every printed page.
#[test]
fn print_titles_keeps_the_axis_it_is_not_given() {
    let mut s = s();
    s.execute("pageLayout.printTitles", json!({"rows": "1:1", "cols": "A:A"})).unwrap();
    let titles = |s: &Session| {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        (sh.print.title_rows, sh.print.title_cols)
    };
    assert_eq!(titles(&s), (Some((0, 0)), Some((0, 0))));
    // Only rows: the columns stay.
    s.execute("pageLayout.printTitles", json!({"rows": "2:2"})).unwrap();
    assert_eq!(titles(&s), (Some((1, 1)), Some((0, 0))), "rows alone must not clear the columns");
    // Only columns: the rows stay.
    s.execute("pageLayout.printTitles", json!({"cols": "B:B"})).unwrap();
    assert_eq!(titles(&s), (Some((1, 1)), Some((1, 1))), "columns alone must not clear the rows");
    // An empty value clears that axis on purpose.
    s.execute("pageLayout.printTitles", json!({"cols": ""})).unwrap();
    assert_eq!(titles(&s), (Some((1, 1)), None));
    // A bad range is an error, not a silent wipe.
    assert!(s.execute("pageLayout.printTitles", json!({"rows": "not a range"})).is_err());
    assert_eq!(titles(&s), (Some((1, 1)), None));
}

/// Sorting and removing duplicates rewrite the rows of a range. The cells, pictures, row heights
/// and anchors travel with them, but the notes and hyperlinks hung off their old cells: a note
/// describing one record ended up annotating whatever landed on that row, and on a removed row it
/// annotated blank cells.
#[test]
fn sort_and_remove_duplicates_move_the_rows_notes_and_links() {
    fn setup(values: [&str; 5]) -> Session {
        let mut s = s();
        for (row, text) in values.iter().enumerate() {
            s.execute("cell.set", json!({"cell": format!("A{}", row + 1), "input": text})).unwrap();
        }
        s.execute("review.newNote", json!({"cell": "B5", "text": "late", "author": "Example"})).unwrap();
        s.execute("insert.link", json!({"cell": "B4", "target": "https://example.com/4"})).unwrap();
        s
    }
    let notes_and_links = |s: &Session| {
        let sh = s.doc().unwrap().wb.active().unwrap().clone();
        let cells = ["B2", "B3", "B4", "B5"].map(|c| CellRef::parse(c).unwrap());
        (cells.map(|c| sh.comments.get(&c).map(|m| m.text.clone())), cells.map(|c| sh.hyperlinks.get(&c).map(|h| h.target.clone())))
    };

    // Sort ascending with unique keys d,a,e,b,c: the order becomes a(2), b(4), c(5), d(1), e(3).
    // The note on B5 describes row 5's record ("c"), which lands on row 3; the link on B4
    // describes row 4's record ("b"), which lands on row 2. Both must travel with their record.
    let mut s = setup(["d", "a", "e", "b", "c"]);
    s.execute("data.sort", json!({"range": "A1:B5", "keys": [{"column": "A"}]})).unwrap();
    assert_eq!(v(&s, "A3"), Value::text("c"));
    assert_eq!(v(&s, "A5"), Value::text("e"));
    let (notes, links) = notes_and_links(&s);
    assert_eq!(notes[1], Some("late".to_string()), "the note moved with its record: {notes:?}");
    assert_eq!(links[0], Some("https://example.com/4".to_string()), "the link moved with its record: {links:?}");

    // Remove duplicates keeps the first of each value: rows 3 and 5 go, and row 4's record moves
    // to row 3. The note on B5 described row 5 and goes with it.
    let mut s = setup(["a", "b", "a", "c", "a"]);
    s.execute("data.removeDuplicates", json!({"range": "A1:B5"})).unwrap();
    assert_eq!(v(&s, "A3"), Value::text("c"));
    let (notes, _) = notes_and_links(&s);
    assert!(notes.iter().all(Option::is_none), "a note on a removed row goes with it: {notes:?}");
}

/// Rich-text runs hang off their cell: inserting a row above them moves them with it (same
/// allocation), deleting the row brings them back, and a neighbouring cell with the same plain
/// text never picks them up.
#[test]
fn rich_runs_follow_insert_and_delete_rows() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "B2", "input": "same"})).unwrap();
    s.execute("cell.set", json!({"cell": "B3", "input": "same"})).unwrap();
    s.execute("cell.set", json!({"cell": "B4", "input": "same"})).unwrap();
    let runs: std::sync::Arc<[cella_model::RichRun]> = std::sync::Arc::from(
        vec![
            cella_model::RichRun { text: "sa".to_string(), bold: true, ..Default::default() },
            cella_model::RichRun { text: "me".to_string(), ..Default::default() },
        ]
        .into_boxed_slice(),
    );
    {
        let wb = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb);
        let sh = wb.sheet_mut(0).unwrap();
        sh.rich_texts.insert(CellRef::parse("B2").unwrap(), runs.clone());
        sh.rich_texts.insert(CellRef::parse("B3").unwrap(), runs.clone());
    }
    let at = |a: &str| CellRef::parse(a).unwrap();
    let rich_at = |s: &Session, a: &str| s.doc().unwrap().wb.active().unwrap().rich_texts.get(&at(a)).cloned();
    assert!(std::sync::Arc::ptr_eq(&rich_at(&s, "B2").unwrap(), &runs));

    s.execute("home.insertRows", json!({"rows": "1:1"})).unwrap();
    assert!(rich_at(&s, "B2").is_none(), "the inserted row is blank");
    assert!(std::sync::Arc::ptr_eq(&rich_at(&s, "B3").unwrap(), &runs), "B2's runs moved to B3, same allocation");
    assert!(std::sync::Arc::ptr_eq(&rich_at(&s, "B4").unwrap(), &runs), "B3's runs moved to B4");
    assert!(rich_at(&s, "B5").is_none(), "the plain same-text cell below did not gain runs");

    s.execute("home.deleteRows", json!({"rows": "1:1"})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_at(&s, "B2").unwrap(), &runs), "deleting the row brings B2's runs back");
    assert!(std::sync::Arc::ptr_eq(&rich_at(&s, "B3").unwrap(), &runs));
    assert!(rich_at(&s, "B4").is_none(), "the plain cell is plain again at B4");
    assert_eq!(v(&s, "B2"), Value::text("same"));
}

// ---- rich-text runs through copy/paste and fill (HANDOFF-AFTER-XLSX-FIX §2) ----

/// Runs spelling `a` bold followed by `b` plain.
fn rich_bold_split(a: &str, b: &str) -> std::sync::Arc<[cella_model::RichRun]> {
    std::sync::Arc::from(
        vec![
            cella_model::RichRun { text: a.to_string(), bold: true, ..Default::default() },
            cella_model::RichRun { text: b.to_string(), ..Default::default() },
        ]
        .into_boxed_slice(),
    )
}

/// Runs spelling `a` plain followed by `b` italic: the same words as [`rich_bold_split`], other segments.
fn rich_plain_italic_split(a: &str, b: &str) -> std::sync::Arc<[cella_model::RichRun]> {
    std::sync::Arc::from(
        vec![
            cella_model::RichRun { text: a.to_string(), ..Default::default() },
            cella_model::RichRun { text: b.to_string(), italic: true, ..Default::default() },
        ]
        .into_boxed_slice(),
    )
}

fn put_rich_on(s: &mut Session, sheet: usize, cell: &str, runs: std::sync::Arc<[cella_model::RichRun]>) {
    let wb = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb);
    wb.sheet_mut(sheet).unwrap().rich_texts.insert(CellRef::parse(cell).unwrap(), runs);
}

fn rich_on(s: &Session, sheet: usize, cell: &str) -> Option<std::sync::Arc<[cella_model::RichRun]>> {
    s.doc().unwrap().wb.sheet(sheet).unwrap().rich_texts.get(&CellRef::parse(cell).unwrap()).cloned()
}

fn style_on(s: &Session, sheet: usize, cell: &str) -> cella_model::StyleId {
    s.doc().unwrap().wb.sheet(sheet).unwrap().cell(CellRef::parse(cell).unwrap()).map(|c| c.style).unwrap_or_default()
}

/// Ordinary copy (All): value and rich runs travel, the destination shares the source's
/// allocation, the source and a same-text neighbour keep their own segments, and the paste
/// reads the clipboard snapshot taken at copy time — editing the source afterwards (which
/// drops the source's own runs) does not change what the paste writes.
#[test]
fn rich_paste_all_carries_runs_snapshot_and_shares_arc() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "same"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "same"})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "old"})).unwrap();
    let runs_a = rich_bold_split("sa", "me");
    let runs_b = rich_plain_italic_split("sa", "me");
    put_rich_on(&mut s, 0, "A1", runs_a.clone());
    put_rich_on(&mut s, 0, "B1", runs_b.clone());

    s.execute("edit.copy", json!({"range": "A1"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "all", "at": "C1"})).unwrap();
    assert_eq!(v(&s, "C1"), Value::text("same"));
    let c1 = rich_on(&s, 0, "C1").expect("All paste carries the source runs");
    assert_eq!(c1.as_ref(), runs_a.as_ref(), "segments travel verbatim");
    assert!(std::sync::Arc::ptr_eq(&c1, &runs_a), "the paste clones the Arc, never the segment array");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A1").unwrap(), &runs_a), "the source is unchanged");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B1").unwrap(), &runs_b), "the same-text twin keeps its own segments");

    // All except borders carries the runs too.
    s.execute("edit.pasteSpecial", json!({"what": "allExceptBorders", "at": "D1"})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "D1").unwrap(), &runs_a));

    // Snapshot at copy time: retyping the source drops its runs there, not in the clipboard.
    s.execute("edit.copy", json!({"range": "A1"})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "changed"})).unwrap();
    assert!(rich_on(&s, 0, "A1").is_none(), "retyping the source drops its runs");
    s.execute("edit.paste", json!({"at": "E1"})).unwrap();
    assert_eq!(v(&s, "E1"), Value::text("same"), "the paste writes the copy-time text, not the edited source");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "E1").unwrap(), &runs_a), "and its copy-time segments");
}

/// Values paste: the text travels without runs and the target's own runs are cleared;
/// Formats paste: only the whole-cell style travels, the target keeps its text and its
/// segments (also on the transposed, unbatched write path).
#[test]
fn rich_paste_values_strips_runs_and_formats_keeps_target() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "same"})).unwrap();
    s.execute("cell.set", json!({"cell": "D1", "input": "dest"})).unwrap();
    s.execute("cell.set", json!({"cell": "E1", "input": "keep"})).unwrap();
    s.execute("cell.set", json!({"cell": "F1", "input": "dest"})).unwrap();
    let runs_a = rich_bold_split("sa", "me");
    let runs_e = rich_plain_italic_split("ke", "ep");
    put_rich_on(&mut s, 0, "A1", runs_a);
    put_rich_on(&mut s, 0, "D1", rich_bold_split("de", "st"));
    put_rich_on(&mut s, 0, "E1", runs_e.clone());
    put_rich_on(&mut s, 0, "F1", rich_bold_split("de", "st"));
    s.execute("home.bold", json!({"range": "A1"})).unwrap();
    let src_style = style_on(&s, 0, "A1");

    s.execute("edit.copy", json!({"range": "A1"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "values", "at": "D1"})).unwrap();
    assert_eq!(v(&s, "D1"), Value::text("same"));
    assert!(rich_on(&s, 0, "D1").is_none(), "Values pastes no runs and clears the target's");

    s.execute("edit.pasteSpecial", json!({"what": "valuesAndNumberFormats", "at": "F1"})).unwrap();
    assert!(rich_on(&s, 0, "F1").is_none(), "Values+number formats strips runs too");

    s.execute("edit.pasteSpecial", json!({"what": "formats", "at": "E1"})).unwrap();
    assert_eq!(v(&s, "E1"), Value::text("keep"), "Formats paste keeps the target text");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "E1").unwrap(), &runs_e), "and its segments");
    assert_eq!(style_on(&s, 0, "E1"), src_style, "only the whole-cell style travelled");

    // Transposed paste writes cell by cell (no row batch): Formats still keeps the segments.
    s.execute("cell.set", json!({"cell": "G1", "input": "stay"})).unwrap();
    let runs_g = rich_bold_split("st", "ay");
    put_rich_on(&mut s, 0, "G1", runs_g.clone());
    s.execute("edit.pasteSpecial", json!({"what": "formats", "at": "G1", "transpose": true})).unwrap();
    assert_eq!(v(&s, "G1"), Value::text("stay"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "G1").unwrap(), &runs_g), "transposed Formats paste keeps the segments");
}

/// Pasting a plain cell (All) over a rich-text cell clears the target's entry outright:
/// no orphan runs whose concatenation no longer spells the cell.
#[test]
fn rich_paste_all_from_plain_source_clears_dest_runs() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "G1", "input": "same"})).unwrap();
    s.execute("cell.set", json!({"cell": "H1", "input": "plain"})).unwrap();
    put_rich_on(&mut s, 0, "G1", rich_bold_split("sa", "me"));
    s.execute("edit.copy", json!({"range": "H1"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "all", "at": "G1"})).unwrap();
    assert_eq!(v(&s, "G1"), Value::text("plain"));
    assert!(s.doc().unwrap().wb.active().unwrap().rich_texts.is_empty(), "no orphan runs remain anywhere");
}

/// Cut-and-paste to another sheet moves the runs with the cell and leaves nothing behind.
#[test]
fn rich_paste_cut_moves_runs_cross_sheet() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "same"})).unwrap();
    let runs_a = rich_bold_split("sa", "me");
    put_rich_on(&mut s, 0, "A1", runs_a.clone());
    s.execute("edit.cut", json!({"range": "A1"})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Dest"})).unwrap();
    s.execute("edit.paste", json!({"at": "B2"})).unwrap();
    assert_eq!(s.doc().unwrap().wb.sheet(1).unwrap().value(CellRef::parse("B2").unwrap()), Value::text("same"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 1, "B2").unwrap(), &runs_a), "the runs moved sheets with the cell");
    assert!(s.doc().unwrap().wb.sheet(0).unwrap().cell(CellRef::parse("A1").unwrap()).is_none(), "the source cell is gone");
    assert!(rich_on(&s, 0, "A1").is_none(), "and so are its runs");
}

/// Overlapping copy: the destination block overlaps the source, so the paste must read the
/// copy-time snapshot — C1 receives B1's original segments (runs_b), not the runs A1 just
/// wrote into B1 (runs_a).
#[test]
fn rich_paste_overlap_uses_snapshot_not_cascade() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["same", "same"]]})).unwrap();
    let runs_a = rich_bold_split("sa", "me");
    let runs_b = rich_plain_italic_split("sa", "me");
    put_rich_on(&mut s, 0, "A1", runs_a.clone());
    put_rich_on(&mut s, 0, "B1", runs_b.clone());
    s.execute("edit.copy", json!({"range": "A1:B1"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "all", "at": "B1"})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B1").unwrap(), &runs_a), "B1 now holds A1's copy");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "C1").unwrap(), &runs_b), "C1 holds B1's snapshot copy, not a cascade of A1's");
}

/// Undo restores the target's pre-paste runs; redo replays the paste's runs.
#[test]
fn rich_paste_undo_redo_restores_runs() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "same"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "keep"})).unwrap();
    let runs_a = rich_bold_split("sa", "me");
    let runs_b = rich_plain_italic_split("ke", "ep");
    put_rich_on(&mut s, 0, "A1", runs_a.clone());
    put_rich_on(&mut s, 0, "B1", runs_b.clone());
    s.execute("edit.copy", json!({"range": "A1"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "all", "at": "B1"})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B1").unwrap(), &runs_a));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "B1"), Value::text("keep"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B1").unwrap(), &runs_b), "undo brings the old segments back");
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(v(&s, "B1"), Value::text("same"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B1").unwrap(), &runs_a), "redo replays them");
}

/// A multi-area copy packs its areas into one block: each packed cell takes its own area's
/// segments, sharing the allocation.
#[test]
fn rich_paste_multi_area_copy_carries_runs() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "same"})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "same"})).unwrap();
    let runs_a = rich_bold_split("sa", "me");
    let runs_c = rich_plain_italic_split("sa", "me");
    put_rich_on(&mut s, 0, "A1", runs_a.clone());
    put_rich_on(&mut s, 0, "C1", runs_c.clone());
    s.execute("edit.copy", json!({"range": "A1,C1"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "all", "at": "E1"})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "E1").unwrap(), &runs_a), "the first area's segments");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "F1").unwrap(), &runs_c), "the second area's segments");
}

/// Copy-fill matches each target to its seed cell by position — two seeds with the same
/// text but different segments fill alternately without bleeding into each other — and
/// shares the seed's Arc. Filling upward matches by the same positions, reversed.
#[test]
fn rich_fill_down_matches_seed_position_and_shares_arc() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["same"], ["same"], ["same"]]})).unwrap();
    let runs_a = rich_bold_split("sa", "me");
    let runs_b = rich_plain_italic_split("sa", "me");
    put_rich_on(&mut s, 0, "A1", runs_a.clone());
    put_rich_on(&mut s, 0, "A2", runs_b.clone());
    put_rich_on(&mut s, 0, "A3", rich_plain_italic_split("sa", "me"));
    s.execute("edit.autoFill", json!({"source": "A1:A2", "target": "A1:A4"})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A3").unwrap(), &runs_a), "the third row repeats the first seed");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A4").unwrap(), &runs_b), "the fourth repeats the second");

    // Upward: A2 takes the nearer seed's segments (A4's), A1 the farther one's (A3's).
    let mut s = {
        let mut n = Session::new();
        n.new_workbook();
        n
    };
    s.execute("range.setValues", json!({"range": "A1", "values": [["same"], ["same"], ["same"], ["same"]]})).unwrap();
    let top = rich_bold_split("sa", "me");
    let bottom = rich_plain_italic_split("sa", "me");
    put_rich_on(&mut s, 0, "A3", top.clone());
    put_rich_on(&mut s, 0, "A4", bottom.clone());
    s.execute("edit.autoFill", json!({"source": "A3:A4", "target": "A1:A4"})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A2").unwrap(), &bottom), "upward fill: nearest seed");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A1").unwrap(), &top), "upward fill: next seed");
}

/// Rightward copy-fill is the same seed-position matching along a row: two seeds with the
/// same text but different segments land alternately, sharing their seed's Arc.
#[test]
fn rich_fill_right_matches_seed_position_and_shares_arc() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["same", "same"]]})).unwrap();
    let runs_a = rich_bold_split("sa", "me");
    let runs_b = rich_plain_italic_split("sa", "me");
    put_rich_on(&mut s, 0, "A1", runs_a.clone());
    put_rich_on(&mut s, 0, "B1", runs_b.clone());
    s.execute("edit.autoFill", json!({"source": "A1:B1", "target": "A1:D1"})).unwrap();
    assert_eq!(v(&s, "C1"), Value::text("same"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "C1").unwrap(), &runs_a), "C1 repeats the first seed's segments");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "D1").unwrap(), &runs_b), "D1 repeats the second seed's segments");
}

/// Ordinary All paste of a formula cell: the formula's relative references shift to the
/// destination, the whole-cell style travels with it, and no runs entry appears.
#[test]
fn rich_paste_all_shifts_formula_and_carries_style() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "B1", "values": [[2]]})).unwrap();
    s.execute("range.setValues", json!({"range": "D1", "values": [[4]]})).unwrap();
    s.execute("cell.set", json!({"cell": "A3", "input": "=B1*2"})).unwrap();
    s.execute("home.bold", json!({"range": "A3"})).unwrap();
    s.execute("edit.copy", json!({"range": "A3"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "all", "at": "C3"})).unwrap();
    let sh = s.doc().unwrap().wb.active().unwrap();
    let at = CellRef::parse("C3").unwrap();
    let formula = sh.cell(at).and_then(|c| c.formula).expect("the formula travelled");
    assert_eq!(formula.text_at(at).as_deref(), Some("D1*2"), "relative references shift with the paste");
    assert_eq!(v(&s, "C3"), Value::Number(8.0), "D1 is 4, so the shifted formula reads 8");
    assert_eq!(style_on(&s, 0, "C3"), style_on(&s, 0, "A3"), "the whole-cell style travelled");
    assert!(rich_on(&s, 0, "C3").is_none(), "a formula cell carries no runs");
}

/// Fill variants: a series step changes the text, so no runs survive it; Formats fill
/// changes only the style and keeps the target's segments; Values-only fill writes the
/// seed text without taking its segments (the target keeps its own style).
#[test]
fn rich_fill_series_and_values_only_drop_runs_formats_fill_keeps() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "Item 1"})).unwrap();
    put_rich_on(&mut s, 0, "A1", rich_bold_split("Item", " 1"));
    s.execute("edit.autoFill", json!({"source": "A1", "target": "A1:A3"})).unwrap();
    assert_eq!(v(&s, "A2"), Value::text("Item 2"));
    assert!(rich_on(&s, 0, "A2").is_none(), "the text changed, so the seed's segments cannot travel");
    assert!(rich_on(&s, 0, "A3").is_none());

    // Formats fill over a rich target.
    let mut s = {
        let mut n = Session::new();
        n.new_workbook();
        n
    };
    s.execute("cell.set", json!({"cell": "A1", "input": "same"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "dest"})).unwrap();
    let runs_dest = rich_bold_split("de", "st");
    put_rich_on(&mut s, 0, "A2", runs_dest.clone());
    s.execute("home.bold", json!({"range": "A1"})).unwrap();
    s.execute("edit.autoFill", json!({"mode": "formats", "source": "A1", "target": "A1:A2"})).unwrap();
    assert_eq!(v(&s, "A2"), Value::text("dest"), "Formats fill keeps the target text");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A2").unwrap(), &runs_dest), "and its segments");
    assert_eq!(style_on(&s, 0, "A2"), style_on(&s, 0, "A1"), "only the style was filled");

    // Values-only fill: same text, but no segments taken from the seed.
    let mut s = {
        let mut n = Session::new();
        n.new_workbook();
        n
    };
    s.execute("cell.set", json!({"cell": "A1", "input": "same"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "dest"})).unwrap();
    put_rich_on(&mut s, 0, "A1", rich_bold_split("sa", "me"));
    put_rich_on(&mut s, 0, "A2", rich_bold_split("de", "st"));
    s.execute("home.bold", json!({"range": "A1"})).unwrap();
    let dest_style = style_on(&s, 0, "A2");
    s.execute("edit.autoFill", json!({"mode": "values", "source": "A1", "target": "A1:A2"})).unwrap();
    assert_eq!(v(&s, "A2"), Value::text("same"));
    assert!(rich_on(&s, 0, "A2").is_none(), "Values-only fill takes no segments from the seed");
    assert_eq!(style_on(&s, 0, "A2"), dest_style, "and keeps the target's style");
}

/// Save and reopen: the pasted cell's segments come back segment for segment, and the
/// Values-pasted cell reopens plain.
#[test]
fn rich_paste_save_reopen_keeps_segments() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "same"})).unwrap();
    let runs_a = rich_bold_split("sa", "me");
    put_rich_on(&mut s, 0, "A1", runs_a.clone());
    s.execute("edit.copy", json!({"range": "A1"})).unwrap();
    s.execute("edit.paste", json!({"at": "C1"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "values", "at": "D1"})).unwrap();
    let bytes = cella_xlsx::write_xlsx(&s.doc().unwrap().wb).unwrap();
    let (wb, _report) = cella_xlsx::read_xlsx(&bytes).unwrap();
    let sh = wb.sheet(0).unwrap();
    let at = |a: &str| CellRef::parse(a).unwrap();
    assert_eq!(sh.rich_texts.get(&at("C1")).map(|r| r.as_ref()), Some(runs_a.as_ref()), "the pasted cell reopens with its segments");
    assert_eq!(sh.rich_texts.get(&at("A1")).map(|r| r.as_ref()), Some(runs_a.as_ref()), "the source reopens with the same segments");
    assert!(!sh.rich_texts.contains_key(&at("D1")), "the Values-pasted cell reopens plain");
}

/// Bulk `range.setValues` (≥64 cells, so each row flushes through `set_row_cells`) drops the
/// overwritten cells' rich runs like the per-cell path (`set_cell`) does — no orphan runs left
/// spelling nothing — while neighbours the write never reaches keep theirs. Covers all three
/// flush shapes: end-of-row (A1), the prefix flushed by a null (A2), the null itself (B2,
/// via `remove_cell`), and the same words typed back (C3).
#[test]
fn rich_bulk_set_values_clears_overwritten_runs() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "boldplain"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "prefixold"})).unwrap();
    s.execute("cell.set", json!({"cell": "B2", "input": "nullgone"})).unwrap();
    s.execute("cell.set", json!({"cell": "C3", "input": "samewords"})).unwrap();
    s.execute("cell.set", json!({"cell": "Z1", "input": "keepme"})).unwrap();
    s.execute("cell.set", json!({"cell": "A9", "input": "alsokeep"})).unwrap();
    let runs_a1 = rich_bold_split("bold", "plain");
    let runs_a2 = rich_bold_split("prefix", "old");
    let runs_b2 = rich_plain_italic_split("null", "gone");
    let runs_c3 = rich_bold_split("same", "words");
    let runs_z1 = rich_bold_split("keep", "me");
    let runs_a9 = rich_plain_italic_split("also", "keep");
    put_rich_on(&mut s, 0, "A1", runs_a1.clone());
    put_rich_on(&mut s, 0, "A2", runs_a2);
    put_rich_on(&mut s, 0, "B2", runs_b2.clone());
    put_rich_on(&mut s, 0, "C3", runs_c3);
    put_rich_on(&mut s, 0, "Z1", runs_z1.clone());
    put_rich_on(&mut s, 0, "A9", runs_a9.clone());

    // 8x8 = 64 cells: exactly the bulk threshold. A1 takes new text, B2 a null, C3 its own
    // words back; everything else is filler.
    let mut rows: Vec<serde_json::Value> = Vec::new();
    for r in 0..8 {
        let mut row: Vec<serde_json::Value> = Vec::new();
        for c in 0..8 {
            row.push(json!(format!("v{r}-{c}")));
        }
        rows.push(serde_json::Value::Array(row));
    }
    rows[0][0] = json!("newtext");
    rows[1][1] = serde_json::Value::Null;
    rows[2][2] = json!("samewords");
    s.execute("range.setValues", json!({"range": "A1", "values": rows})).unwrap();

    assert_eq!(v(&s, "A1"), Value::text("newtext"));
    assert!(rich_on(&s, 0, "A1").is_none(), "end-of-row bulk flush drops the old runs");
    assert!(rich_on(&s, 0, "A2").is_none(), "the prefix flush before the null drops the old runs");
    assert_eq!(v(&s, "B2"), Value::Empty);
    assert!(rich_on(&s, 0, "B2").is_none(), "the null-written cell keeps no runs");
    assert_eq!(v(&s, "C3"), Value::text("samewords"));
    assert!(rich_on(&s, 0, "C3").is_none(), "the same words typed back still drop the old runs");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "Z1").unwrap(), &runs_z1), "the same-row neighbour keeps its runs");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A9").unwrap(), &runs_a9), "the untouched row keeps its runs");
    let sh = s.doc().unwrap().wb.sheet(0).unwrap();
    assert_eq!(sh.rich_texts.len(), 2, "no orphan runs remain: {:?}", sh.rich_texts.keys().collect::<Vec<_>>());

    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::text("boldplain"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A1").unwrap(), &runs_a1), "undo brings the old runs back");
    assert_eq!(v(&s, "B2"), Value::text("nullgone"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B2").unwrap(), &runs_b2), "undo brings the null cell's runs back");
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::text("newtext"));
    assert!(rich_on(&s, 0, "A1").is_none(), "redo drops the runs again");
}

/// Control group for the bulk test above: a small `range.setValues` stays on the per-cell
/// path, which already drops the overwritten cell's runs.
#[test]
fn rich_small_set_values_clears_overwritten_runs() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "boldplain"})).unwrap();
    put_rich_on(&mut s, 0, "A1", rich_bold_split("bold", "plain"));
    s.execute("range.setValues", json!({"range": "A1", "values": [["newtext"]]})).unwrap();
    assert_eq!(v(&s, "A1"), Value::text("newtext"));
    assert!(rich_on(&s, 0, "A1").is_none(), "the per-cell path drops the old runs");
}

/// The invariant every bulk path must keep: a stored rich entry always spells the text of
/// the cell it sits on. Entries on emptied cells, or spelling replaced text, are orphans.
fn assert_no_orphan_runs(s: &Session) {
    let sh = s.doc().unwrap().wb.sheet(0).unwrap();
    for (c, runs) in &sh.rich_texts {
        let v = sh.value(*c);
        let Value::Text(t) = &v else { panic!("orphan rich runs at {c:?} on non-text {v:?}") };
        assert!(cella_model::rich_runs_spell(runs, t), "orphan rich runs at {c:?} do not spell {t:?}");
    }
}

/// P0 probe: a row sort is a permutation — the runs travel with their cells (like comments,
/// hyperlinks and pictures already do), cells outside the body keep theirs, and undo/redo
/// restore both positions. A save/reopen after the sort keeps the segments on the moved text.
#[test]
fn rich_path_sort_moves_runs_with_cells() {
    let mut s = s();
    for (cell, txt) in [("A1", "ccc"), ("A2", "aaa"), ("A3", "bbb"), ("B1", "b-one"), ("B2", "b-two"), ("B3", "b-three"), ("D1", "outside")] {
        s.execute("cell.set", json!({"cell": cell, "input": txt})).unwrap();
    }
    let runs_a1 = rich_bold_split("cc", "c");
    let runs_a2 = rich_plain_italic_split("aa", "a");
    let runs_b3 = rich_bold_split("b-th", "ree");
    let runs_d1 = rich_plain_italic_split("out", "side");
    put_rich_on(&mut s, 0, "A1", runs_a1.clone());
    put_rich_on(&mut s, 0, "A2", runs_a2.clone());
    put_rich_on(&mut s, 0, "B3", runs_b3.clone());
    put_rich_on(&mut s, 0, "D1", runs_d1.clone());
    s.execute("data.sort", json!({"range": "A1:B3", "header": false, "keys": [{"column": "A"}]})).unwrap();
    assert_eq!(v(&s, "A1"), Value::text("aaa"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A1").unwrap(), &runs_a2), "A1 takes former A2's runs");
    assert_eq!(v(&s, "A2"), Value::text("bbb"));
    assert!(rich_on(&s, 0, "A2").is_none(), "former A3 had no runs");
    assert_eq!(v(&s, "A3"), Value::text("ccc"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A3").unwrap(), &runs_a1), "A3 takes former A1's runs");
    assert_eq!(v(&s, "B2"), Value::text("b-three"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B2").unwrap(), &runs_b3), "B2 takes former B3's runs");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "D1").unwrap(), &runs_d1), "outside the body nothing moves");
    assert_no_orphan_runs(&s);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::text("ccc"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A1").unwrap(), &runs_a1), "undo puts the runs back");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B3").unwrap(), &runs_b3));
    assert_no_orphan_runs(&s);
    s.execute("edit.redo", json!({})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A1").unwrap(), &runs_a2), "redo sorts them again");
    let bytes = cella_xlsx::write_xlsx(&s.doc().unwrap().wb).unwrap();
    let (wb, _report) = cella_xlsx::read_xlsx(&bytes).unwrap();
    let at = CellRef::parse("A1").unwrap();
    assert_eq!(wb.sheet(0).unwrap().rich_texts.get(&at).map(|r| r.as_ref()), Some(runs_a2.as_ref()), "the sorted cell reopens with its segments");
}

/// P0 probe: a column sort permutes columns — same travel rule on the other axis (it writes
/// through the per-cell path, so this also pins that clearing-then-restoring stays consistent).
#[test]
fn rich_path_column_sort_moves_runs_with_cells() {
    let mut s = s();
    for (cell, txt) in [("A1", "ccc"), ("B1", "aaa"), ("C1", "bbb"), ("A2", "v1"), ("B2", "v2"), ("C2", "v3")] {
        s.execute("cell.set", json!({"cell": cell, "input": txt})).unwrap();
    }
    let runs_a1 = rich_bold_split("cc", "c");
    let runs_c2 = rich_plain_italic_split("v", "3");
    put_rich_on(&mut s, 0, "A1", runs_a1.clone());
    put_rich_on(&mut s, 0, "C2", runs_c2.clone());
    s.execute("data.sort", json!({"range": "A1:C2", "header": false, "orientation": "columns", "keys": [{"row": 1}]})).unwrap();
    assert_eq!(v(&s, "C1"), Value::text("ccc"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "C1").unwrap(), &runs_a1), "C1 takes former A1's runs");
    assert_eq!(v(&s, "A1"), Value::text("aaa"));
    assert!(rich_on(&s, 0, "A1").is_none());
    assert_eq!(v(&s, "B2"), Value::text("v3"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B2").unwrap(), &runs_c2), "B2 takes former C2's runs");
    assert_no_orphan_runs(&s);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A1").unwrap(), &runs_a1), "undo puts the runs back");
    assert_no_orphan_runs(&s);
}

/// P0 probe: quick sort (Sort Z→A) shares the sort core — runs follow there too.
#[test]
fn rich_path_quick_sort_moves_runs_with_cells() {
    let mut s = s();
    for (cell, txt) in [("A1", "aaa"), ("A2", "ccc"), ("A3", "bbb")] {
        s.execute("cell.set", json!({"cell": cell, "input": txt})).unwrap();
    }
    let runs_a1 = rich_bold_split("aa", "a");
    let runs_a2 = rich_plain_italic_split("cc", "c");
    put_rich_on(&mut s, 0, "A1", runs_a1.clone());
    put_rich_on(&mut s, 0, "A2", runs_a2.clone());
    s.execute("data.sortDescending", json!({"range": "A1:A3", "column": "A"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::text("ccc"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A1").unwrap(), &runs_a2));
    assert_eq!(v(&s, "A3"), Value::text("aaa"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A3").unwrap(), &runs_a1));
    assert_no_orphan_runs(&s);
}

/// P0 probe: Clear Contents over exactly the used range takes the whole-sheet fast path —
/// every content goes, so every run must go too. Undo brings values and runs back.
#[test]
fn rich_path_clear_contents_whole_used_drops_runs() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "boldplain"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "oldtext"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "plain"})).unwrap();
    s.execute("cell.set", json!({"cell": "B2", "input": "x"})).unwrap();
    let runs_a1 = rich_bold_split("bold", "plain");
    let runs_a2 = rich_plain_italic_split("old", "text");
    put_rich_on(&mut s, 0, "A1", runs_a1.clone());
    put_rich_on(&mut s, 0, "A2", runs_a2.clone());
    s.execute("edit.clearContents", json!({"range": "A1:B2"})).unwrap();
    for a in ["A1", "A2", "B1", "B2"] {
        assert_eq!(v(&s, a), Value::Empty, "{a} cleared");
    }
    assert!(rich_on(&s, 0, "A1").is_none() && rich_on(&s, 0, "A2").is_none(), "no runs survive a whole-used clear");
    assert_eq!(s.doc().unwrap().wb.sheet(0).unwrap().rich_texts.len(), 0, "no orphan runs remain");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::text("boldplain"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A1").unwrap(), &runs_a1), "undo brings the runs back");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A2").unwrap(), &runs_a2));
    assert_no_orphan_runs(&s);
}

/// P0 probe: Clear All over exactly the used range — same whole-sheet rule, runs included.
#[test]
fn rich_path_clear_all_whole_used_drops_runs() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "boldplain"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "plain"})).unwrap();
    s.execute("cell.set", json!({"cell": "B2", "input": "x"})).unwrap();
    put_rich_on(&mut s, 0, "A1", rich_bold_split("bold", "plain"));
    s.execute("edit.clearAll", json!({"range": "A1:B2"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Empty);
    assert_eq!(s.doc().unwrap().wb.sheet(0).unwrap().rich_texts.len(), 0, "no orphan runs remain");
    assert_no_orphan_runs(&s);
}

/// P0 probe (control): a partial Clear Contents drops only its cells' runs, and Clear
/// Formats changes no text so the runs stay.
#[test]
fn rich_path_clear_partial_and_formats() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "boldplain"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "keepme"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "x"})).unwrap();
    let runs_b1 = rich_plain_italic_split("keep", "me");
    put_rich_on(&mut s, 0, "A1", rich_bold_split("bold", "plain"));
    put_rich_on(&mut s, 0, "B1", runs_b1.clone());
    s.execute("edit.clearContents", json!({"range": "A1:A1"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Empty);
    assert!(rich_on(&s, 0, "A1").is_none());
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B1").unwrap(), &runs_b1), "the untouched neighbour keeps its runs");
    s.execute("edit.clearFormats", json!({"range": "B1:B1"})).unwrap();
    assert_eq!(v(&s, "B1"), Value::text("keepme"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B1").unwrap(), &runs_b1), "formats-only clear keeps the segments");
    assert_no_orphan_runs(&s);
}

/// P0 probe: Find & Replace rewrites text through `set_cell` — replaced cells drop their
/// runs (they no longer spell the new text), missed cells keep theirs.
#[test]
fn rich_path_replace_drops_runs() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "boldplain"})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "zzz"})).unwrap();
    let runs_a1 = rich_bold_split("bold", "plain");
    let runs_b1 = rich_plain_italic_split("z", "zz");
    put_rich_on(&mut s, 0, "A1", runs_a1.clone());
    put_rich_on(&mut s, 0, "B1", runs_b1.clone());
    s.execute("edit.replace", json!({"what": "bold", "with": "new"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::text("newplain"));
    assert!(rich_on(&s, 0, "A1").is_none(), "replaced text drops the old runs");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B1").unwrap(), &runs_b1), "a missed cell keeps its runs");
    assert_no_orphan_runs(&s);
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "A1"), Value::text("boldplain"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A1").unwrap(), &runs_a1), "undo brings the runs back");
}

/// P0 probe: a series fill writes fresh values over rich destinations — their runs go.
#[test]
fn rich_path_autofill_series_drops_dest_runs() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "7"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "oldtext"})).unwrap();
    s.execute("cell.set", json!({"cell": "A3", "input": "older2"})).unwrap();
    put_rich_on(&mut s, 0, "A2", rich_plain_italic_split("old", "text"));
    put_rich_on(&mut s, 0, "A3", rich_bold_split("old", "er2"));
    s.execute("edit.autoFill", json!({"source": "A1", "target": "A1:A3", "mode": "extend"})).unwrap();
    assert_eq!(v(&s, "A2"), Value::Number(8.0));
    assert_eq!(v(&s, "A3"), Value::Number(9.0));
    assert!(rich_on(&s, 0, "A2").is_none() && rich_on(&s, 0, "A3").is_none(), "series values drop the old runs");
    assert_no_orphan_runs(&s);
}

/// P0 probe: a copy fill over a rich destination replaces its runs with the seed's (the
/// destination's old segments do not survive under the new text).
#[test]
fn rich_path_autofill_copy_replaces_dest_runs() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "seedtext"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "oldtext"})).unwrap();
    let runs_seed = rich_bold_split("seed", "text");
    put_rich_on(&mut s, 0, "A1", runs_seed.clone());
    put_rich_on(&mut s, 0, "A2", rich_plain_italic_split("old", "text"));
    s.execute("edit.autoFill", json!({"source": "A1", "target": "A1:A3"})).unwrap();
    assert_eq!(v(&s, "A2"), Value::text("seedtext"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A2").unwrap(), &runs_seed), "dest takes the seed's runs, not its own old ones");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A3").unwrap(), &runs_seed));
    assert_no_orphan_runs(&s);
}

/// P0 probe: a Values-only paste over a whole 8x8 block (the bulk paste path) drops the
/// destinations' runs and leaves the neighbour below the block untouched.
#[test]
fn rich_path_paste_values_large_drops_dest_runs() {
    let mut s = s();
    let mut rows: Vec<serde_json::Value> = Vec::new();
    for r in 0..8 {
        let mut row: Vec<serde_json::Value> = Vec::new();
        for c in 0..8 {
            row.push(json!(format!("src{r}-{c}")));
        }
        rows.push(serde_json::Value::Array(row));
    }
    s.execute("range.setValues", json!({"range": "J1", "values": rows})).unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "boldplain"})).unwrap();
    s.execute("cell.set", json!({"cell": "A9", "input": "alsokeep"})).unwrap();
    let runs_a9 = rich_plain_italic_split("also", "keep");
    put_rich_on(&mut s, 0, "A1", rich_bold_split("bold", "plain"));
    put_rich_on(&mut s, 0, "A9", runs_a9.clone());
    s.execute("edit.copy", json!({"range": "J1:Q8"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "values", "at": "A1"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::text("src0-0"));
    assert!(rich_on(&s, 0, "A1").is_none(), "values paste drops dest runs");
    assert_eq!(v(&s, "A9"), Value::text("alsokeep"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A9").unwrap(), &runs_a9), "below the block nothing changes");
    assert_no_orphan_runs(&s);
}

/// P0 probe: cut+paste on one sheet moves value and runs together; the destination's own
/// old runs are replaced, the source is left empty and runless.
#[test]
fn rich_path_cut_paste_moves_runs() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "boldplain"})).unwrap();
    s.execute("cell.set", json!({"cell": "C3", "input": "destold"})).unwrap();
    let runs_a1 = rich_bold_split("bold", "plain");
    let runs_c3 = rich_plain_italic_split("dest", "old");
    put_rich_on(&mut s, 0, "A1", runs_a1.clone());
    put_rich_on(&mut s, 0, "C3", runs_c3.clone());
    s.execute("edit.cut", json!({"range": "A1"})).unwrap();
    s.execute("edit.paste", json!({"at": "C3"})).unwrap();
    assert_eq!(v(&s, "A1"), Value::Empty);
    assert!(rich_on(&s, 0, "A1").is_none(), "the source keeps no runs");
    assert_eq!(v(&s, "C3"), Value::text("boldplain"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "C3").unwrap(), &runs_a1), "the destination takes the source's runs");
    assert_no_orphan_runs(&s);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "A1").unwrap(), &runs_a1), "undo moves them back");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "C3").unwrap(), &runs_c3));
    assert_no_orphan_runs(&s);
}

/// P0 probe: deleting a column shifts the cells left — values and runs travel together,
/// undo restores the column.
#[test]
fn rich_path_delete_columns_shift_runs() {
    let mut s = s();
    for (cell, txt) in [("A1", "aaa"), ("B1", "boldplain"), ("C1", "keepme"), ("D1", "ddd")] {
        s.execute("cell.set", json!({"cell": cell, "input": txt})).unwrap();
    }
    let runs_b1 = rich_bold_split("bold", "plain");
    let runs_c1 = rich_plain_italic_split("keep", "me");
    put_rich_on(&mut s, 0, "B1", runs_b1.clone());
    put_rich_on(&mut s, 0, "C1", runs_c1.clone());
    s.execute("home.deleteColumns", json!({"cols": "B:B"})).unwrap();
    assert_eq!(v(&s, "B1"), Value::text("keepme"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B1").unwrap(), &runs_c1), "runs shift with the cells");
    assert_eq!(v(&s, "C1"), Value::text("ddd"));
    assert!(rich_on(&s, 0, "C1").is_none());
    assert_eq!(v(&s, "D1"), Value::Empty);
    assert_no_orphan_runs(&s);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B1").unwrap(), &runs_b1), "undo restores the column");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "C1").unwrap(), &runs_c1));
    assert_no_orphan_runs(&s);
}

/// P0 probe: Delete Cells (shift left) moves the trailing cells into the gap with their runs.
#[test]
fn rich_path_delete_cells_shift_runs() {
    let mut s = s();
    for (cell, txt) in [("A3", "aaa"), ("B3", "boldplain"), ("C3", "keepme"), ("D3", "ddd"), ("E3", "eee")] {
        s.execute("cell.set", json!({"cell": cell, "input": txt})).unwrap();
    }
    let runs_b3 = rich_bold_split("bold", "plain");
    let runs_c3 = rich_plain_italic_split("keep", "me");
    put_rich_on(&mut s, 0, "B3", runs_b3.clone());
    put_rich_on(&mut s, 0, "C3", runs_c3.clone());
    s.execute("home.deleteCells", json!({"range": "B3", "shift": "left"})).unwrap();
    assert_eq!(v(&s, "B3"), Value::text("keepme"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B3").unwrap(), &runs_c3), "runs shift with the cells");
    assert_eq!(v(&s, "C3"), Value::text("ddd"));
    assert!(rich_on(&s, 0, "C3").is_none());
    assert_eq!(v(&s, "E3"), Value::Empty);
    assert_no_orphan_runs(&s);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B3").unwrap(), &runs_b3), "undo restores the cells");
    assert_no_orphan_runs(&s);
}

/// P0 probe: Remove Duplicates compacts the kept rows up — their runs travel with them,
/// the removed duplicate's runs go with its row.
#[test]
fn rich_path_remove_duplicates_moves_runs_up() {
    let mut s = s();
    for (cell, txt) in [("A1", "dupone"), ("A2", "dupone"), ("A3", "uniq"), ("B1", "b-one"), ("B2", "b-two"), ("B3", "b-three")] {
        s.execute("cell.set", json!({"cell": cell, "input": txt})).unwrap();
    }
    let runs_b1 = rich_bold_split("b-", "one");
    let runs_b3 = rich_bold_split("b-", "three");
    put_rich_on(&mut s, 0, "B1", runs_b1.clone());
    put_rich_on(&mut s, 0, "B2", rich_plain_italic_split("b-", "two"));
    put_rich_on(&mut s, 0, "B3", runs_b3.clone());
    s.execute("data.removeDuplicates", json!({"range": "A1:B3", "header": false, "columns": ["A"]})).unwrap();
    assert_eq!(v(&s, "A2"), Value::text("uniq"));
    assert_eq!(v(&s, "B2"), Value::text("b-three"));
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B2").unwrap(), &runs_b3), "the kept row's runs move up with it");
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B1").unwrap(), &runs_b1));
    assert_eq!(v(&s, "A3"), Value::Empty);
    assert!(rich_on(&s, 0, "B3").is_none(), "the removed row keeps no runs behind");
    assert_eq!(s.doc().unwrap().wb.sheet(0).unwrap().rich_texts.len(), 2);
    assert_no_orphan_runs(&s);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(std::sync::Arc::ptr_eq(&rich_on(&s, 0, "B3").unwrap(), &runs_b3), "undo brings the row back");
    assert_no_orphan_runs(&s);
}

/// Insert › Link sorts a target as Excel's dialog does: a sheet reference, a defined name or `#…` is
/// a place in this document, anything else an existing file or web page. A file saved as a
/// `location` opens nothing in Excel (#800).
#[test]
fn links_to_files_are_saved_as_external_relationships() {
    use std::io::Read;
    let mut s = s();
    s.execute("formulas.defineName", json!({"name": "Price", "refersTo": "=Sheet1!$A$1"})).unwrap();
    s.execute("insert.table", json!({"range": "F1:G3", "name": "Sales"})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Q#1"})).unwrap();
    s.execute("sheet.activate", json!({"sheet": 0})).unwrap();
    let links = [
        ("A1", "Source.xlsx", true),
        ("A2", r"C:\Temp\Book.xlsx", true),
        ("A3", r"..\Reports\Q1.xlsx", true),
        ("A4", "Other.xlsx#Sheet1!A2", true),
        ("A5", "https://example.com/a.xlsx", true),
        ("A6", "Sheet1!B2", false),
        ("A7", "#Sheet1!B3", false),
        ("A8", "Price", false),
        ("A9", "'Sheet1'!C4:D5", false),
        ("A10", "Sales", false),
        ("A11", "'Q#1'!B2", false),
    ];
    for (cell, target, _) in links {
        s.execute("insert.link", json!({"cell": cell, "target": target})).unwrap();
    }
    let bytes = cella_xlsx::write_xlsx(&s.doc().unwrap().wb).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
    let mut part = |name: &str| {
        let mut text = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut text).unwrap();
        text
    };
    let (sheet, rels) = (part("xl/worksheets/sheet1.xml"), part("xl/worksheets/_rels/sheet1.xml.rels"));
    for (cell, target, external) in links {
        let file = target.split_once('#').map_or(target, |(f, _)| f);
        let as_rel = format!("Target=\"{file}\" TargetMode=\"External\"");
        let as_location = format!("location=\"{}\"", target.trim_start_matches('#'));
        assert_eq!(rels.contains(&as_rel), external, "{cell} {target}: {rels}");
        assert_eq!(sheet.contains(&as_location), !external, "{cell} {target}: {sheet}");
    }
    assert!(sheet.contains("location=\"Sheet1!A2\""), "{sheet}");
    let (back, _) = cella_xlsx::read_xlsx(&bytes).unwrap();
    for (cell, target, external) in links {
        let h = &back.sheet(0).unwrap().hyperlinks[&CellRef::parse(cell).unwrap()];
        assert_eq!((h.target.as_str(), h.external), (target.trim_start_matches('#'), external), "{cell}");
    }
}

#[test]
fn vertical_alignment_commands_and_roundtrip() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "top"})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "middle"})).unwrap();
    s.execute("cell.set", json!({"cell": "A3", "input": "bottom"})).unwrap();

    s.execute("selection.set", json!({"range": "A1"})).unwrap();
    s.execute("home.alignTop", json!({})).unwrap();

    s.execute("selection.set", json!({"range": "A2"})).unwrap();
    s.execute("home.alignMiddle", json!({})).unwrap();

    s.execute("selection.set", json!({"range": "A3"})).unwrap();
    s.execute("home.alignBottom", json!({})).unwrap();

    let style_of = |s: &Session, cell: &str| {
        let d = s.doc().unwrap();
        d.wb.styles.get(d.wb.active().unwrap().style_id(CellRef::parse(cell).unwrap())).clone()
    };

    assert_eq!(style_of(&s, "A1").align.v, cella_model::VAlign::Top);
    assert_eq!(style_of(&s, "A2").align.v, cella_model::VAlign::Center);
    assert_eq!(style_of(&s, "A3").align.v, cella_model::VAlign::Bottom);

    let d = s.doc().unwrap();
    let bytes = cella_xlsx::write_xlsx(&d.wb).unwrap();
    let (reopened, _) = cella_xlsx::read_xlsx(&bytes).unwrap();
    let reopen_style = |cell: &str| reopened.styles.get(reopened.active().unwrap().style_id(CellRef::parse(cell).unwrap())).clone();
    assert_eq!(reopen_style("A1").align.v, cella_model::VAlign::Top);
    assert_eq!(reopen_style("A2").align.v, cella_model::VAlign::Center);
    assert_eq!(reopen_style("A3").align.v, cella_model::VAlign::Bottom);
}

/// Icon-set thresholds as read from a file (one per icon, the first the lower bound) decide the
/// icon; a rule without thresholds uses Excel's defaults (percent 33 and 67) (#235).
#[test]
fn icon_set_thresholds_from_files_pick_the_icon() {
    use cella_model::{CfRule, CfValueKind, CondFormat};
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[0], [10], [20], [30], [100]]})).unwrap();
    s.execute("home.conditionalFormat", json!({"range": "A1:A5", "rule": {"type": "iconSet", "set": "3Arrows"}})).unwrap();
    let icon = |s: &Session, a: &str| {
        let wb = &s.doc().unwrap().wb;
        crate::cf::CfCache::new().look(wb, 0, CellRef::parse(a).unwrap()).and_then(|l| l.icon).map(|(_, i)| i)
    };
    // Defaults: percent of the 0..100 span, so 30 is still the lowest icon.
    assert_eq!([icon(&s, "A1"), icon(&s, "A4"), icon(&s, "A5")], [Some(0), Some(0), Some(2)]);
    let sh = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb).sheet_mut(0).unwrap();
    sh.cond_formats = vec![CondFormat {
        ranges: vec![cella_core::RangeRef::parse("A1:A5").unwrap()],
        rule: CfRule::IconSet {
            set: "3Arrows".into(),
            thresholds: vec![CfValueKind::Percent(0.0), CfValueKind::Number(10.0), CfValueKind::Number(25.0)],
            reverse: false,
            show_value: true,
        },
        priority: 1,
        stop_if_true: false,
    }];
    assert_eq!([icon(&s, "A1"), icon(&s, "A2"), icon(&s, "A3"), icon(&s, "A4")], [Some(0), Some(1), Some(1), Some(2)]);
}

/// `home.conditionalFormat` styles take colours the way the other formatting commands do, refuse
/// keys they would drop, and keep a text criterion already written as a string literal.
#[test]
fn conditional_format_styles_take_hex_colours_and_quoted_values() {
    use cella_model::{CfRule, Color, Fill, PatternType};
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Open"], ["Closed"], ["Blocked"]]})).unwrap();
    let rule = |s: &Session, i: usize| s.doc().unwrap().wb.active().unwrap().cond_formats[i].rule.clone();
    let style = |r: &CfRule| match r {
        CfRule::Expression { style, .. } | CfRule::CellIs { style, .. } => (**style).clone(),
        other => panic!("{other:?}"),
    };
    s.execute(
        "home.conditionalFormat",
        json!({"range": "A1:A3", "rule": {"type": "expression", "formula": "=A1=\"Open\"", "style": {"fill": "#FFF2CC", "font": {"bold": true, "color": "#9C0006"}}}}),
    )
    .unwrap();
    let st = style(&rule(&s, 0));
    assert_eq!(st.fill, Fill::solid(Color::Rgb(0xFFF2CC)));
    assert_eq!((st.font.bold, st.font.color), (true, Color::Rgb(0x9C0006)));
    // A fill colour without a pattern is solid; the model's own shape still works.
    s.execute(
        "home.conditionalFormat",
        json!({"range": "A1", "rule": {"type": "expression", "formula": "=TRUE", "style": {"fill": {"fg": "C6EFCE"}}}}),
    )
    .unwrap();
    assert_eq!(style(&rule(&s, 0)).fill, Fill { pattern: PatternType::Solid, fg: Color::Rgb(0xC6EFCE), bg: Color::Auto });
    let internal = json!({"fill": {"pattern": "Solid", "fg": {"Rgb": 16773836}}, "borders": {"left": {"style": "Thin", "color": "#C00000"}}});
    s.execute("home.conditionalFormat", json!({"range": "A1", "rule": {"type": "expression", "formula": "=TRUE", "style": internal}})).unwrap();
    let st = style(&rule(&s, 0));
    assert_eq!((st.fill.fg, st.borders.left.color), (Color::Rgb(0xFFF2CC), Color::Rgb(0xC00000)));
    // `"none"` is no fill (the format only sets the font), as `home.fillColor` reads it.
    s.execute(
        "home.conditionalFormat",
        json!({"range": "A1", "rule": {"type": "expression", "formula": "=TRUE", "style": {"fill": "none", "font": {"bold": true}}}}),
    )
    .unwrap();
    let st = style(&rule(&s, 0));
    assert_eq!((st.fill, st.font.bold), (Fill::default(), true));
    // Keys that would be dropped, leaving a rule that shows nothing, are refused.
    let n = s.doc().unwrap().wb.active().unwrap().cond_formats.len();
    for bad in [json!({"preset": "greenFill"}), json!({"fillColor": "#FFF2CC"}), json!({"fill": "#nothex"}), json!("bold")] {
        let e = s.execute("home.conditionalFormat", json!({"range": "A1", "rule": {"type": "expression", "formula": "=TRUE", "style": bad}}));
        assert!(e.is_err(), "{bad} should be refused");
    }
    assert_eq!(s.doc().unwrap().wb.active().unwrap().cond_formats.len(), n);

    // `"Closed"` (a string literal, as in the file) and `Closed` both match the text Closed.
    for value in ["\"Closed\"", "Closed"] {
        s.execute(
            "home.conditionalFormat",
            json!({"range": "A1:A3", "rule": {"type": "cellIs", "operator": "equal", "value": value, "preset": "greenFill"}}),
        )
        .unwrap();
        assert!(matches!(rule(&s, 0), CfRule::CellIs { ref a, .. } if a == "\"Closed\""), "{value}");
        let wb = s.doc().unwrap().wb.clone();
        let mut cache = crate::cf::CfCache::new();
        let mut fill = |c: &str| cache.look(&wb, 0, CellRef::parse(c).unwrap()).and_then(|l| l.style).map(|st| st.fill.fg);
        assert_eq!(fill("A2"), Some(Color::Rgb(0xC6EFCE)), "{value}");
        s.execute("edit.undo", json!({})).unwrap();
    }
    // Text with quotes inside that isn't one literal is still quoted as text.
    s.execute("home.conditionalFormat", json!({"range": "A1", "rule": {"type": "cellIs", "operator": "equal", "value": "say \"hi\""}})).unwrap();
    assert!(matches!(rule(&s, 0), CfRule::CellIs { ref a, .. } if a == "\"say \"\"hi\"\"\""));
}

#[test]
fn row_height_and_column_width_take_a_list_of_areas() {
    // Issue #341: header drags on a multi-area selection size every selected line in one step.
    let mut s = s();
    s.execute("home.columnWidth", json!({"cols": "B:B,D:E", "width": 120})).unwrap();
    s.execute("home.rowHeight", json!({"rows": "2:2,4:5", "height": 40})).unwrap();
    let widths: Vec<f32> = (0..6).map(|c| s.doc().unwrap().wb.active().unwrap().col_width(c)).collect();
    let heights: Vec<f32> = (0..6).map(|r| s.doc().unwrap().wb.active().unwrap().row_height(r)).collect();
    for c in [1, 3, 4] {
        assert_eq!(widths[c], 120.0, "column {c}");
    }
    for c in [0, 2, 5] {
        assert_ne!(widths[c], 120.0, "column {c}");
    }
    for r in [1, 3, 4] {
        assert_eq!(heights[r], 40.0, "row {r}");
    }
    for r in [0, 2, 5] {
        assert_ne!(heights[r], 40.0, "row {r}");
    }
    assert!(s.execute("home.columnWidth", json!({"cols": "B:B,nope", "width": 50})).is_err());
    assert_eq!(s.doc().unwrap().wb.active().unwrap().col_width(1), 120.0, "a bad list changes nothing");
}

/// Programmatic callers lay out a sheet that isn't the active one: `sheet` (or a `Sheet!` prefix on
/// `rows`, `cols` or `cell`) picks it, instead of being ignored in favour of the active sheet.
#[test]
fn line_sizes_and_freeze_panes_take_a_sheet() {
    let mut s = s();
    s.execute("home.insertSheet", json!({"name": "Data"})).unwrap();
    s.execute("sheet.activate", json!({"sheet": "Sheet1"})).unwrap();
    let sheet = |s: &Session, i: usize| s.doc().unwrap().wb.sheets[i].clone();
    let before = sheet(&s, 0);

    s.execute("view.freezePanes", json!({"sheet": "Data", "cell": "A2"})).unwrap();
    s.execute("home.columnWidth", json!({"sheet": "Data", "cols": "A:A", "width": 150})).unwrap();
    s.execute("home.columnWidth", json!({"cols": "Data!B:B,D:D", "chars": 20})).unwrap();
    // A null `sheet` is no `sheet`, as everywhere else: the prefix decides.
    s.execute("home.columnWidth", json!({"sheet": null, "cols": "Data!C:C", "chars": 20})).unwrap();
    s.execute("home.rowHeight", json!({"sheet": 1, "rows": "1:1", "height": 40})).unwrap();
    s.execute("home.hideColumns", json!({"sheet": "Data", "cols": "E:E"})).unwrap();
    s.execute("home.defaultWidth", json!({"sheet": "Data", "width": 80})).unwrap();
    let data = sheet(&s, 1);
    assert_eq!(data.freeze, Some((1, 0)));
    assert_eq!((data.col_width(0), data.col_width(1), data.col_width(2), data.col_width(3)), (150.0, 145.0, 145.0, 145.0));
    assert_eq!(data.row_height(0), 40.0);
    assert!(data.cols.get(&4).is_some_and(|c| c.hidden));
    assert_eq!(data.default_col_width, 80.0);
    assert_eq!(sheet(&s, 0), before, "the active sheet is untouched");
    assert_eq!(s.doc().unwrap().wb.active_sheet, 0);

    s.execute("view.freezePanes", json!({"cell": "Data!B3"})).unwrap();
    assert_eq!(sheet(&s, 1).freeze, Some((2, 1)));
    s.execute("view.unfreezePanes", json!({"sheet": "Data"})).unwrap();
    s.execute("view.freezeTopRow", json!({"sheet": "Data"})).unwrap();
    assert_eq!(sheet(&s, 1).freeze, Some((1, 0)));

    // The selection belongs to the active sheet: another sheet needs explicit lines or a cell, and
    // a prefix can't contradict `sheet`.
    assert!(s.execute("home.columnWidth", json!({"sheet": "Data", "width": 10})).is_err());
    s.execute("view.unfreezePanes", json!({"sheet": "Data"})).unwrap();
    assert!(s.execute("view.freezePanes", json!({"sheet": "Data"})).is_err());
    assert!(s.execute("home.columnWidth", json!({"sheet": "Sheet1", "cols": "Data!B:B", "width": 10})).is_err());
    assert!(s.execute("home.rowHeight", json!({"rows": "Nope!1:1", "height": 10})).is_err());
    assert_eq!(sheet(&s, 0), before);
}

#[test]
fn row_height_and_column_width_take_pixels_or_excel_units() {
    // `height` and `width` are pixels at 96 dpi (the model's unit); `points` and `chars` are
    // Excel's units, those of its Row Height and Column Width dialogs. A row is saved in points.
    let mut s = s();
    s.execute("home.rowHeight", json!({"rows": "1:1", "points": 30})).unwrap();
    s.execute("home.rowHeight", json!({"rows": "2:2", "height": 30})).unwrap();
    s.execute("home.rowHeight", json!({"rows": "3:3", "points": 409.5})).unwrap();
    s.execute("home.columnWidth", json!({"cols": "A:A", "chars": 8.43})).unwrap();
    s.execute("home.columnWidth", json!({"cols": "B:B", "width": 100})).unwrap();
    let sheet = s.doc().unwrap().wb.active().unwrap();
    assert_eq!([sheet.row_height(0), sheet.row_height(1), sheet.row_height(2)], [40.0, 30.0, 546.0]);
    assert_eq!([sheet.col_width(0), sheet.col_width(1)], [64.0, 100.0]);
    let bytes = cella_xlsx::write_xlsx(&s.doc().unwrap().wb).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("xl/worksheets/sheet1.xml").unwrap(), &mut xml).unwrap();
    for row in [r#"<row r="1" ht="30" customHeight="1""#, r#"<row r="2" ht="22.5" customHeight="1""#, r#"<row r="3" ht="409.5" customHeight="1""#] {
        assert!(xml.contains(row), "{row} missing from {xml}");
    }

    // Out of range, the message gives the limit in the unit that was passed. A column width the
    // file cannot store (past 255 characters, 1785 px) is refused rather than shrunk on save.
    for (id, params, message) in [
        ("home.rowHeight", json!({"height": 547}), "Row height must be between 0 and 546 pixels (409.5 points)."),
        ("home.rowHeight", json!({"points": 410}), "Row height must be between 0 and 409.5 points."),
        ("home.columnWidth", json!({"width": 1786}), "Column width must be between 0 and 1785 pixels."),
        ("home.columnWidth", json!({"chars": 256}), "Column width must be between 0 and 255 characters."),
    ] {
        assert_eq!(s.execute(id, params).unwrap_err().to_string(), message);
    }
    // 255 characters is the format's maximum stored width; the model's equivalent is 1785 px.
    s.execute("home.columnWidth", json!({"cols": "C:C", "chars": 255})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().col_width(2), 1785.0);

    // The parameter docs agents read (`list_commands`) name the unit.
    for (id, unit) in [
        ("home.rowHeight", "height: 20 (pixels) | points: 15"),
        ("home.columnWidth", "width: 64 (pixels, max 1785) | chars: 8.43"),
        ("home.defaultWidth", "width: 64 (pixels, max 1785)"),
    ] {
        let params = s.commands().into_iter().find(|c| c.id == id).map(|c| c.params).unwrap_or_default();
        assert!(params.contains(unit), "{id}: {params}");
    }
}

#[test]
fn copying_areas_that_share_rows_or_columns_pastes_them_as_one_block() {
    // Issue #348: Excel slides lined-up areas together; formulas travel as their values.
    let mut s = s();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [["a1", "b1", "c1", "d1"], [1, 2, 3, 4], ["a3", "b3", "c3", "d3"], ["a4", "b4", "c4", "d4"]]}),
    )
    .unwrap();
    s.execute("cell.set", json!({"cell": "C2", "input": "=A2+B2"})).unwrap();

    // Same rows, selected right to left: pasted left to right, B left out.
    s.execute("selection.set", json!({"range": "C1:C2,A1:A2"})).unwrap();
    let copied = s.execute("edit.copy", json!({})).unwrap();
    assert_eq!(copied["text"], "a1\tc1\n1\t3\n");
    s.execute("edit.paste", json!({"at": "F1"})).unwrap();
    assert_eq!(v(&s, "F1"), Value::text("a1"));
    assert_eq!(v(&s, "G1"), Value::text("c1"));
    assert_eq!(v(&s, "F2"), Value::Number(1.0));
    assert_eq!(v(&s, "G2"), Value::Number(3.0));
    assert!(s.doc().unwrap().wb.active().unwrap().cell(CellRef::parse("G2").unwrap()).unwrap().formula.is_none());
    assert!(v(&s, "H1").is_empty());
    assert_eq!(s.doc().unwrap().selection.current().a1(), "F1:G2");
    // The source is untouched.
    assert_eq!(v(&s, "B1"), Value::text("b1"));
    assert!(s.doc().unwrap().wb.active().unwrap().cell(CellRef::parse("C2").unwrap()).unwrap().formula.is_some());

    // Same columns: stacked, row 2 left out.
    s.execute("selection.set", json!({"range": "A1:B1,A3:B4"})).unwrap();
    assert_eq!(s.execute("edit.copy", json!({})).unwrap()["text"], "a1\tb1\na3\tb3\na4\tb4\n");
    s.execute("edit.paste", json!({"at": "F5"})).unwrap();
    for (cell, want) in [("F5", "a1"), ("G5", "b1"), ("F6", "a3"), ("G7", "b4")] {
        assert_eq!(v(&s, cell), Value::text(want), "{cell}");
    }
    assert!(v(&s, "F8").is_empty());

    // Whole columns are trimmed to the used rows like a single-area copy.
    s.execute("edit.undo", json!({"steps": 2})).unwrap();
    s.execute("selection.set", json!({"range": "B:B,D:D"})).unwrap();
    assert_eq!(s.execute("edit.copy", json!({})).unwrap()["text"], "b1\td1\n2\t4\nb3\td3\nb4\td4\n");
}

#[test]
fn copying_areas_that_do_not_line_up_is_refused_with_a_message() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2, 3], [4, 5, 6], [7, 8, 9]]})).unwrap();
    s.execute("selection.set", json!({"range": "A1"})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    for (range, cut) in [("A1:A2,C2:C3", false), ("A1:A2,C1:D3", false), ("A1:A2,A2:A3", false), ("A1:A2,A1:A2", false), ("A1:A2,C1:C2", true)] {
        s.execute("selection.set", json!({"range": range})).unwrap();
        let e = s.execute(if cut { "edit.cut" } else { "edit.copy" }, json!({})).unwrap_err().to_string();
        assert!(e.contains("This action won't work on multiple selections."), "{range}: {e}");
        assert_eq!(s.clipboard.as_ref().map(|c| c.range.a1()), Some("A1".into()), "{range}: the earlier copy stays");
    }
    // Paste Link can't point at a slid-together block.
    s.execute("selection.set", json!({"range": "A1:A2,C1:C2"})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    assert!(s.execute("edit.pasteSpecial", json!({"what": "all", "link": true, "at": "E1"})).is_err());
    assert!(v(&s, "E1").is_empty());
}

#[test]
fn editing_a_date_cell_shows_a_date_not_the_serial() {
    let mut s = s();
    let at = CellRef::parse("A1").unwrap();
    s.execute("cell.set", json!({"cell": "A1", "input": "2026-03-04"})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        assert_eq!(crate::display::edit_text(&d.wb, sh, at), "2026-03-04");
    }
    // A format whose text cannot be typed back falls back to ISO.
    s.execute("home.formatCells", json!({"range": "A1", "style": {"num_fmt": "dddd, mmmm d"}})).unwrap();
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    assert_eq!(crate::display::edit_text(&d.wb, sh, at), "2026-03-04");
    // A time alone falls back to a time, not to day 0 of 1900 ("9 AM" would lose the 36 minutes).
    let mut s3 = self::s();
    s3.execute("cell.set", json!({"cell": "A1", "input": "0.4"})).unwrap();
    s3.execute("home.formatCells", json!({"range": "A1", "style": {"num_fmt": "h AM/PM"}})).unwrap();
    let d = s3.doc().unwrap();
    assert_eq!(crate::display::edit_text(&d.wb, d.wb.active().unwrap(), at), "09:36:00");
    // Plain numbers are untouched.
    let mut s2 = self::s();
    s2.execute("cell.set", json!({"cell": "A1", "input": "42"})).unwrap();
    let d = s2.doc().unwrap();
    assert_eq!(crate::display::edit_text(&d.wb, d.wb.active().unwrap(), at), "42");
}

/// A workbook with 42 in A1, saved as `.xlsx` and encrypted with `password`.
fn encrypted_book(password: &str) -> Vec<u8> {
    let mut src = s();
    src.execute("cell.set", json!({"cell": "A1", "input": "42"})).unwrap();
    let xlsx = crate::io::save_bytes(&src.doc().unwrap().wb, "book.xlsx").unwrap();
    cella_xlsx::testing::encrypt_workbook(&xlsx, password)
}

#[test]
fn encrypted_workbooks_open_with_their_password() {
    const PW: &str = "synthetic-pw-5521";
    let b64 = crate::io::base64_encode(&encrypted_book(PW));
    let open = |s: &mut Session, password: Option<&str>| {
        let mut p = json!({"name": "Secret.xlsx", "base64": b64});
        if let Some(pw) = password {
            p["password"] = json!(pw);
        }
        s.execute("file.open", p)
    };
    let mut s = Session::new();

    // Programmatic open without a password: an error carrying the marker, never a dialog.
    let err = open(&mut s, None).unwrap_err().to_string();
    assert!(err.contains(crate::io::PASSWORD_REQUIRED), "{err}");
    assert!(err.contains("Secret.xlsx"), "{err}");
    assert!(s.take_ui_requests().is_empty(), "programmatic calls never open dialogs");
    assert!(s.documents().is_empty());

    // Wrong and empty passwords are "incorrect", and the password is never quoted.
    for wrong in ["not-it", ""] {
        let err = open(&mut s, Some(wrong)).unwrap_err().to_string();
        assert!(err.contains(crate::io::WRONG_PASSWORD), "{err}");
        assert!(wrong.is_empty() || !err.contains(wrong), "{err}");
    }
    assert!(s.documents().is_empty());

    // The right password opens it: no save path, the file name as title, the notice first.
    let r = open(&mut s, Some(PW)).unwrap();
    assert_eq!(r["warnings"][0], crate::io::DECRYPTED_NOTICE);
    assert_eq!(r["title"], "Secret.xlsx");
    assert_eq!(v(&s, "A1"), Value::Number(42.0));
    assert_eq!(s.doc().unwrap().path, None);
    // The notice belongs in the info bar, not a message box.
    assert!(!s.take_ui_requests().iter().any(|r| matches!(r, crate::UiRequest::Message(_))));
    let journal = serde_json::to_string(&s.journal).unwrap();
    assert!(!journal.contains(PW), "the password never reaches the journal");
}

#[test]

fn an_opened_encrypted_workbook_saves_back_encrypted() {
    // The old behaviour — Save asked for a new file and would have written an unprotected copy —
    // is the bug: opening with a password and saving must re-encrypt with that password.
    const PW: &str = "synthetic-pw-5522";
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-encrypted-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("Secret.xlsx");
    let original = crate::io::base64_encode(&encrypted_book(PW));
    std::fs::write(&path, crate::io::base64_decode(&original).unwrap()).unwrap();

    let mut s = s();
    let r = s.execute("file.open", json!({"path": path, "password": PW})).unwrap();
    assert_eq!(r["warnings"][0], crate::io::DECRYPTED_NOTICE);
    // The file stays the document's own, so Save writes it and not somewhere else.
    assert_eq!(s.doc().unwrap().path, Some(path.to_string_lossy().to_string()));
    s.take_ui_requests();
    s.execute("cell.set", json!({"cell": "A1", "input": "43"})).unwrap();
    let saved = s.execute("file.save", json!({})).unwrap();
    assert_eq!(saved["path"], json!(path.to_string_lossy()));
    assert!(s.take_ui_requests().is_empty(), "Save never opens the Save As dialog for an encrypted document");
    assert!(!s.doc().unwrap().is_dirty());

    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(cella_xlsx::sniff(&bytes), cella_xlsx::Format::Encrypted, "the saved file lost its protection");
    assert!(cella_xlsx::decrypt(&bytes, PW).is_ok(), "the saved file still decrypts with its password");
    let (wb, _) = crate::io::open_bytes_with_password("Secret.xlsx", &bytes, Some(PW)).unwrap();
    assert_eq!(wb.active().unwrap().value(cella_core::CellRef::parse("A1").unwrap()), Value::Number(43.0));
    // Still no password, still no workbook.
    assert!(crate::io::open_bytes_with_password("Secret.xlsx", &bytes, None).is_err());

    // Changing the password is a param; `""` removes the protection from the file.
    s.execute("file.save", json!({"password": "new-pw-5523"})).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert!(crate::io::open_bytes_with_password("Secret.xlsx", &bytes, Some("new-pw-5523")).is_ok());
    assert!(crate::io::open_bytes_with_password("Secret.xlsx", &bytes, Some(PW)).is_err());
    s.execute("file.save", json!({"password": ""})).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(cella_xlsx::sniff(&bytes), cella_xlsx::Format::Xlsx, "the file is still protected");
    // And the next Save keeps it unprotected: the document forgot the password.
    s.execute("file.save", json!({})).unwrap();
    assert_eq!(cella_xlsx::sniff(&std::fs::read(&path).unwrap()), cella_xlsx::Format::Xlsx);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]

fn save_with_a_password_round_trips_and_picks_the_right_format() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-save-pw-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("Budget.xlsx");
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "=SUM(1,2,3)"})).unwrap();

    // A password only makes sense for a format that can hold it: another one is refused, and
    // nothing is written.
    let csv = dir.join("Budget.csv");
    let err = s.execute("file.saveAs", json!({"path": csv, "password": "pw"})).unwrap_err().to_string();
    assert!(err.contains("Only .xlsx"), "{err}");
    assert!(!csv.exists(), "a refused save left a file behind");

    s.execute("file.saveAs", json!({"path": path, "password": "pw-5524"})).unwrap();
    let bytes = crate::io::read_file(&path.to_string_lossy()).unwrap();
    assert_eq!(cella_xlsx::sniff(&bytes), cella_xlsx::Format::Encrypted);
    // Reopening needs the password, and the wrong one is a clean error.
    let err = crate::io::open_bytes_with_password("Budget.xlsx", &bytes, None).unwrap_err().to_string();
    assert!(err.contains(crate::io::PASSWORD_REQUIRED), "{err}");
    let err = crate::io::open_bytes_with_password("Budget.xlsx", &bytes, Some("nope")).unwrap_err().to_string();
    assert!(err.contains(crate::io::WRONG_PASSWORD), "{err}");
    let (wb, _) = crate::io::open_bytes_with_password("Budget.xlsx", &bytes, Some("pw-5524")).unwrap();
    let sh = wb.active().unwrap();
    assert_eq!(
        sh.cell(cella_core::CellRef::parse("A1").unwrap())
            .and_then(|c| c.formula)
            .and_then(|f| f.text_at(cella_core::CellRef::parse("A1").unwrap()))
            .as_deref(),
        Some("SUM(1,2,3)")
    );

    // file.saveBytes carries the same password (and never echoes it).
    let out = s.execute("file.saveBytes", json!({"password": "pw-5524"})).unwrap();
    let b64 = out["base64"].as_str().unwrap();
    let encoded = crate::io::base64_decode(b64).unwrap();
    assert_eq!(cella_xlsx::sniff(&encoded), cella_xlsx::Format::Encrypted);
    assert!(!serde_json::to_string(&out).unwrap().contains("pw-5524"));
    // The journal never holds the password either.
    assert!(!serde_json::to_string(&s.journal).unwrap().contains("pw-5524"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]

fn the_standard_scheme_is_written_on_request_and_kept_on_save() {
    // Standard (AES-128/SHA-1, [MS-OFFCRYPTO] 2.3.2) is written only when asked for; Agile stays
    // the default, and a file written in either scheme opens with its password.
    const PW: &str = "synthetic-pw-5526";
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-save-standard-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("Legacy.xlsx");
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "=SUM(1,2,3)"})).unwrap();

    // An unknown scheme is an error naming both accepted values, and writes nothing.
    let err = s.execute("file.saveAs", json!({"path": path, "password": PW, "encryption": "rc4"})).unwrap_err().to_string();
    assert!(err.contains("agile") && err.contains("standard"), "{err}");
    assert![err.contains("file.saveAs")];
    assert!(!path.exists(), "a refused save left a file behind");
    // ... whatever the password situation is: the name is checked before anything is written.
    let err = s.execute("file.save", json!({"path": dir.join("Other.xlsx"), "encryption": "rot13"})).unwrap_err().to_string();
    assert!(err.contains("standard"), "{err}");
    assert!(!dir.join("Other.xlsx").exists());

    // Asked for, Standard is what the file gets, and it opens with its password.
    s.execute("file.saveAs", json!({"path": path, "password": PW, "encryption": "standard"})).unwrap();
    let bytes = crate::io::read_file(&path.to_string_lossy()).unwrap();
    assert_eq!(cella_xlsx::sniff(&bytes), cella_xlsx::Format::Encrypted);
    assert_eq!(cella_xlsx::encryption_scheme(&bytes), Some(cella_xlsx::EncryptionScheme::Standard));
    assert!(cella_xlsx::decrypt(&bytes, PW).is_ok(), "the saved file decrypts with its password");
    let err = crate::io::open_bytes_with_password("Legacy.xlsx", &bytes, Some("nope")).unwrap_err().to_string();
    assert!(err.contains(crate::io::WRONG_PASSWORD), "{err}");
    let (wb, _) = crate::io::open_bytes_with_password("Legacy.xlsx", &bytes, Some(PW)).unwrap();
    assert_eq!(
        wb.active()
            .unwrap()
            .cell(CellRef::parse("A1").unwrap())
            .and_then(|c| c.formula)
            .and_then(|f| f.text_at(CellRef::parse("A1").unwrap()))
            .as_deref(),
        Some("SUM(1,2,3)")
    );

    // An ordinary Save keeps the document's scheme: no silent switch to Agile.
    s.execute("file.save", json!({})).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(cella_xlsx::encryption_scheme(&bytes), Some(cella_xlsx::EncryptionScheme::Standard));

    // A workbook opened with a Standard password saves back as Standard with that password.
    let mut opened = Session::new();
    let r = opened.execute("file.open", json!({"path": path, "password": PW})).unwrap();
    assert_eq!(r["warnings"][0], crate::io::DECRYPTED_NOTICE);
    opened.execute("cell.set", json!({"cell": "A1", "input": "7"})).unwrap();
    opened.execute("file.save", json!({})).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(cella_xlsx::encryption_scheme(&bytes), Some(cella_xlsx::EncryptionScheme::Standard));
    let (wb, _) = crate::io::open_bytes_with_password("Legacy.xlsx", &bytes, Some(PW)).unwrap();
    assert_eq!(wb.active().unwrap().value(CellRef::parse("A1").unwrap()), Value::Number(7.0));
    assert!(!serde_json::to_string(&opened.journal).unwrap().contains(PW), "the password never reaches the journal");

    // An explicit scheme changes it, and the password still protects the file.
    s.execute("file.save", json!({"encryption": "agile"})).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(cella_xlsx::encryption_scheme(&bytes), Some(cella_xlsx::EncryptionScheme::Agile));
    assert!(crate::io::open_bytes_with_password("Legacy.xlsx", &bytes, Some(PW)).is_ok());

    // `file.saveBytes` honours the scheme and never echoes the password.
    let out = s.execute("file.saveBytes", json!({"password": PW, "encryption": "standard"})).unwrap();
    let encoded = crate::io::base64_decode(out["base64"].as_str().unwrap()).unwrap();
    assert_eq!(cella_xlsx::encryption_scheme(&encoded), Some(cella_xlsx::EncryptionScheme::Standard));
    assert!(!serde_json::to_string(&out).unwrap().contains(PW));

    // `""` still removes the protection from a Standard file, and the next Save keeps it off.
    opened.execute("file.save", json!({"password": ""})).unwrap();
    assert_eq!(cella_xlsx::sniff(&std::fs::read(&path).unwrap()), cella_xlsx::Format::Xlsx, "the file is still protected");
    opened.execute("file.save", json!({})).unwrap();
    assert_eq!(cella_xlsx::sniff(&std::fs::read(&path).unwrap()), cella_xlsx::Format::Xlsx);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_damaged_encrypted_file_is_a_clean_error() {
    const PW: &str = "pw-5525";
    let whole = encrypted_book(PW);
    for cut in (0..whole.len()).step_by(211) {
        let err = crate::io::open_bytes_with_password("Broken.xlsx", &whole[..cut], Some(PW));
        assert!(err.is_err(), "{cut} of {}", whole.len());
    }
    // A truncated container is damage, said as such, not a wrong password.
    let err = crate::io::open_bytes_with_password("Broken.xlsx", &whole[..whole.len() / 2], Some(PW)).unwrap_err().to_string();
    assert!(err.contains("damaged"), "{err}");
}

#[test]
fn link_open_refuses_every_scheme_but_http_https_and_mailto() {
    let mut s = s();
    s.execute("insert.link", json!({"cell": "A1", "target": "file:///etc/passwd"})).unwrap();
    s.take_ui_requests();
    for url in ["file:///etc/passwd", "smb://h/s", "\\\\h\\s", "JAVASCRIPT:1"] {
        assert!(s.execute("link.open", json!({"url": url})).is_err(), "{url}");
    }
    assert!(s.execute("link.open", json!({"cell": "A1"})).is_err());
    assert!(s.take_ui_requests().is_empty());
    s.execute("link.open", json!({"url": "HTTPS://example.org/a"})).unwrap();
    assert_eq!(s.take_ui_requests(), vec![crate::UiRequest::OpenUrl("HTTPS://example.org/a".into())]);
    s.execute("link.open", json!({"url": "B2"})).unwrap();
    assert!(s.take_ui_requests().is_empty());
}

#[test]
fn subtotal_109_recalculates_when_row_height_or_autofit_reveals_rows() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [4], [8]]})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "=SUBTOTAL(109,A1:A4)"})).unwrap();
    s.execute("home.hideRows", json!({"rows": "2:3"})).unwrap();
    assert_eq!(v(&s, "C1"), Value::Number(9.0));
    // A non-zero height unhides the rows (the fuzz found the stale SUBTOTAL).
    s.execute("home.rowHeight", json!({"rows": "2:3", "height": 60.0})).unwrap();
    assert_eq!(v(&s, "C1"), Value::Number(15.0));
    s.execute("home.hideRows", json!({"rows": "2:3"})).unwrap();
    assert_eq!(v(&s, "C1"), Value::Number(9.0));
    s.execute("home.autofitRowHeight", json!({"rows": "2:3"})).unwrap();
    assert_eq!(v(&s, "C1"), Value::Number(15.0));
}

/// Every cell's stored content: where it is, its value, its formula and its style.
fn cell_snapshot(s: &Session) -> Vec<(CellRef, Value, Option<String>, cella_model::StyleId)> {
    let wb = &s.doc().unwrap().wb;
    let sh = wb.active().unwrap();
    sh.cells.iter().map(|(c, cell)| (c, cell.value, cell.formula.as_ref().and_then(|f| f.text_at(c)), sh.style_id(c))).collect()
}

/// A filter changes which rows are shown, not what any cell holds: the only formulas such an edit
/// has to evaluate again are the ones that read that state (`SUBTOTAL`, `AGGREGATE`) and the ones
/// that read them. It used to rebuild the dependency graph and evaluate the whole workbook.
#[test]
fn a_filter_change_evaluates_the_subtotal_and_its_dependents_only() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["k", "n"], ["x", 1], ["y", 2], ["x", 4]]})).unwrap();
    s.execute("cell.set", json!({"cell": "D1", "input": "=SUBTOTAL(109,B2:B4)"})).unwrap();
    s.execute("cell.set", json!({"cell": "D2", "input": "=D1*10"})).unwrap();
    assert_eq!((v(&s, "D1"), v(&s, "D2")), (Value::Number(7.0), Value::Number(70.0)));
    s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
    s.execute("data.filter", json!({})).unwrap();

    s.doc_mut().unwrap().calc.last_recalc_cells = 0;
    s.execute("data.filterBy", json!({"column": "A", "values": ["x"]})).unwrap();
    assert_eq!(v(&s, "D1"), Value::Number(5.0), "the rows the filter hides are left out");
    assert_eq!(v(&s, "D2"), Value::Number(50.0), "a formula reading the SUBTOTAL follows it");
    assert_eq!(s.doc().unwrap().calc.last_recalc_cells, 2, "only the SUBTOTAL and its dependent were evaluated");

    s.doc_mut().unwrap().calc.last_recalc_cells = 0;
    s.execute("data.clearFilter", json!({})).unwrap();
    assert_eq!((v(&s, "D1"), v(&s, "D2")), (Value::Number(7.0), Value::Number(70.0)), "clearing the filter puts the value back");
    assert_eq!(s.doc().unwrap().calc.last_recalc_cells, 2, "clearing it evaluates the same two formulas");
}

/// A chain of formulas that no filter feeds is not evaluated again when the filter changes.
#[test]
fn a_chain_of_formulas_under_a_filter_is_not_evaluated_again() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["k", "n"], ["x", 1], ["y", 2], ["x", 4]]})).unwrap();
    s.execute("cell.set", json!({"cell": "C1", "input": "=B2+1"})).unwrap();
    s.execute("cell.set", json!({"cell": "C2", "input": "=C1*2"})).unwrap();
    s.execute("cell.set", json!({"cell": "C3", "input": "=C2+1"})).unwrap();
    s.execute("selection.set", json!({"range": "A1:B4"})).unwrap();
    s.execute("data.filter", json!({})).unwrap();

    s.doc_mut().unwrap().calc.last_recalc_cells = 0;
    s.execute("data.filterBy", json!({"column": "A", "values": ["x"]})).unwrap();
    assert_eq!(s.doc().unwrap().calc.last_recalc_cells, 0, "no formula reads which rows are shown");
    assert_eq!((v(&s, "C1"), v(&s, "C2"), v(&s, "C3")), (Value::Number(2.0), Value::Number(4.0), Value::Number(5.0)));
    s.doc_mut().unwrap().calc.last_recalc_cells = 0;
    s.execute("data.clearFilter", json!({})).unwrap();
    assert_eq!(s.doc().unwrap().calc.last_recalc_cells, 0, "nor does clearing it");
}

/// Grouping and ungrouping change the outline (and, collapsed, which lines are shown): every cell
/// keeps its value, formula and style, and nothing is evaluated.
#[test]
fn grouping_leaves_every_cell_alone_and_evaluates_nothing() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3], [4]]})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=SUBTOTAL(109,A1:A4)"})).unwrap();
    s.execute("cell.set", json!({"cell": "B2", "input": "=A2*2"})).unwrap();
    s.execute("range.setValues", json!({"range": "C1", "values": [["styled", true]]})).unwrap();
    s.execute("selection.set", json!({"range": "C1:D1"})).unwrap();
    s.execute("home.bold", json!({})).unwrap();
    let before = cell_snapshot(&s);

    s.doc_mut().unwrap().calc.last_recalc_cells = 0;
    s.execute("data.group", json!({"rows": "2:3"})).unwrap();
    assert_eq!(s.doc().unwrap().calc.last_recalc_cells, 0, "grouping evaluates nothing");
    assert_eq!(cell_snapshot(&s), before, "every cell keeps its value, formula and style");

    // Collapsing the group hides its rows, which is state `SUBTOTAL(109)` reads — and nothing else.
    s.doc_mut().unwrap().calc.last_recalc_cells = 0;
    s.execute("data.hideDetail", json!({"rows": "2:3"})).unwrap();
    assert_eq!(v(&s, "B1"), Value::Number(5.0), "the collapsed rows are left out");
    assert_eq!(s.doc().unwrap().calc.last_recalc_cells, 1, "only the SUBTOTAL was evaluated");
    s.execute("data.showDetail", json!({"rows": "2:3"})).unwrap();
    assert_eq!(v(&s, "B1"), Value::Number(10.0));

    s.execute("data.ungroup", json!({"rows": "2:3"})).unwrap();
    assert_eq!(cell_snapshot(&s), before, "ungrouping leaves every cell alone");
}

#[test]
fn paste_special_validation_copies_the_rule() {
    let mut s = s();
    let ok = |s: &mut Session, cell: &str, input: &str| s.execute("data.validate", json!({"cell": cell, "input": input})).unwrap()["ok"] == true;
    s.execute("cell.set", json!({"cell": "A1", "input": "5"})).unwrap();
    s.execute("cell.set", json!({"cell": "C3", "input": "7"})).unwrap();
    s.execute("data.validation", json!({"range": "A1", "type": "whole", "operator": "greater", "formula1": "0"})).unwrap();
    s.execute("edit.copy", json!({"range": "A1"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "formats", "at": "E5"})).unwrap();
    assert!(ok(&mut s, "E5", "-1"));
    s.execute("edit.pasteSpecial", json!({"what": "validation", "at": "C3"})).unwrap();
    assert!(!ok(&mut s, "C3", "-1"));
    assert!(ok(&mut s, "C3", "1"));
    assert!(!ok(&mut s, "A1", "-1"));
    assert_eq!(s.execute("cell.get", json!({"cell": "C3"})).unwrap()["text"], json!("7"));
}

#[test]
fn paste_special_validation_moves_relative_references() {
    let mut s = s();
    let ok = |s: &mut Session, cell: &str, input: &str| s.execute("data.validate", json!({"cell": cell, "input": input})).unwrap()["ok"] == true;
    s.execute("cell.set", json!({"cell": "A1", "input": "50"})).unwrap();
    s.execute("data.validation", json!({"range": "A1", "type": "custom", "formula1": "=A1>10"})).unwrap();
    s.execute("edit.copy", json!({"range": "A1"})).unwrap();
    s.execute("edit.pasteSpecial", json!({"what": "validation", "at": "C3"})).unwrap();
    assert!(!ok(&mut s, "C3", "5"), "the pasted rule checks C3, not A1");
    assert!(ok(&mut s, "C3", "20"));
}

#[test]
fn editing_quote_prefixed_text_keeps_it_text() {
    let mut s = s();
    for (i, input) in ["'00123", "'=1+1", "'TRUE", "''abc"].iter().enumerate() {
        let cell = format!("A{}", i + 1);
        s.execute("cell.set", json!({"cell": cell, "input": input})).unwrap();
        let at = CellRef::parse(&cell).unwrap();
        let before = v(&s, &cell);
        let edit = {
            let d = s.doc().unwrap();
            crate::display::edit_text(&d.wb, d.wb.active().unwrap(), at)
        };
        assert_eq!(&edit, input, "edit text of {cell}");
        // Committing the editor unchanged leaves the cell as it was.
        s.execute("cell.set", json!({"cell": cell, "input": edit})).unwrap();
        assert_eq!(v(&s, &cell), before, "{cell}");
    }
    // Plain text is shown as typed, without a prefix.
    s.execute("cell.set", json!({"cell": "B1", "input": "hello"})).unwrap();
    let d = s.doc().unwrap();
    assert_eq!(crate::display::edit_text(&d.wb, d.wb.active().unwrap(), CellRef::parse("B1").unwrap()), "hello");
}

#[test]
fn csv_as_text_keeps_identifier_columns_as_written() {
    let csv = "gtin,zip,flag,day\n8435392892278,01234,TRUE,2026-03-04\n";
    let open = |s: &mut Session, extra: serde_json::Value| {
        let mut p = json!({"name": "feed.csv", "base64": crate::io::base64_encode(csv.as_bytes())});
        if let (Some(p), Some(extra)) = (p.as_object_mut(), extra.as_object()) {
            p.extend(extra.clone());
        }
        s.execute("file.open", p).unwrap();
    };
    let value = |s: &mut Session, cell: &str| s.execute("cell.get", json!({"cell": cell})).unwrap()["value"].clone();
    // By default fields are typed like typed input: the leading zero is lost and the GTIN is a number.
    let mut s = s();
    open(&mut s, json!({}));
    assert!(value(&mut s, "A2").is_number());
    assert_eq!(value(&mut s, "B2").as_f64(), Some(1234.0));
    // With csvAsText every field stays the text the file holds, and saves back unchanged.
    let mut s = self::s();
    open(&mut s, json!({"csvAsText": true}));
    for (cell, text) in [("A2", "8435392892278"), ("B2", "01234"), ("C2", "TRUE"), ("D2", "2026-03-04")] {
        assert_eq!(value(&mut s, cell), json!(text), "{cell}");
    }
    let saved = s.execute("file.saveBytes", json!({"format": "csv"})).unwrap();
    assert_eq!(crate::io::base64_decode(saved["base64"].as_str().unwrap()).unwrap(), csv.replace('\n', "\r\n").as_bytes());
}

/// Open a workbook by path, and `CELL("filename")` names the file it came from, as Excel does;
/// Save As makes the new file the one it names. The sheet-name formula of #1489 depends on it.
#[test]

fn cell_filename_follows_the_file_the_workbook_lives_in() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-cellname-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let name = "=CELL(\"filename\",A1)";
    let sheet_of = "=MID(CELL(\"filename\",A1),FIND(\"]\",CELL(\"filename\",A1))+1,31)";

    // A new workbook has no file: empty, and the sheet-name formula cannot work yet.
    let mut fresh = s();
    fresh.execute("cell.set", json!({"cell": "A1", "input": name})).unwrap();
    fresh.execute("cell.set", json!({"cell": "A2", "input": sheet_of})).unwrap();
    assert_eq!(v(&fresh, "A1"), Value::from(""));
    assert_eq!(v(&fresh, "A2"), Value::Error(cella_core::CellError::Value));

    // Saved: it names the file. `CELL` is volatile, so the cells holding it answer from the next
    // recalculation (F9), the same as every other volatile function; the save itself is not one.
    let first = dir.join("book one.xlsx");
    fresh.execute("file.saveAs", json!({"path": first})).unwrap();
    let sheet = fresh.doc().unwrap().wb.active().unwrap().name.clone();
    // Saving did not leave the workbook looking modified.
    assert!(!fresh.doc().unwrap().is_dirty());
    fresh.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!(v(&fresh, "A1"), Value::from(dir.join(format!("[book one.xlsx]{sheet}")).to_string_lossy().into_owned().as_str()));
    assert_eq!(v(&fresh, "A2"), Value::from(sheet.as_str()));

    // Opened from that path in another session: the same answer, from the file alone.
    let mut opened = s();
    opened.execute("file.open", json!({"path": first})).unwrap();
    opened.take_ui_requests();
    assert_eq!(v(&opened, "A2"), Value::from(sheet.as_str()));

    // Save As into another folder: it follows the new file, not the old one.
    let other = dir.join("sub");
    std::fs::create_dir(&other).unwrap();
    opened.execute("file.saveAs", json!({"path": other.join("book two.xlsx")})).unwrap();
    assert!(!opened.doc().unwrap().is_dirty());
    opened.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!(v(&opened, "A1"), Value::from(other.join(format!("[book two.xlsx]{sheet}")).to_string_lossy().into_owned().as_str()));

    // Opened from bytes there is no folder, only a name — still splittable on the `]`.
    let saved = opened.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let mut from_bytes = s();
    from_bytes.execute("file.open", json!({"name": "from bytes.xlsx", "base64": saved["base64"]})).unwrap();
    from_bytes.take_ui_requests();
    assert_eq!(v(&from_bytes, "A1"), Value::from(format!("[from bytes.xlsx]{sheet}").as_str()));
    assert_eq!(v(&from_bytes, "A2"), Value::from(sheet.as_str()));

    std::fs::remove_dir_all(dir).unwrap();
}

/// Protect Sheet's Sort and Use AutoFilter tick boxes are obeyed. They were read from the file and
/// written back but never consulted, so a protected sheet could still be sorted and filtered.
///
/// Sorting locked cells stays refused whichever way the box is set, which is Excel's rule too
/// ("users cannot sort ranges that contain locked cells on a protected worksheet"), so the box
/// decides for a range that has been unlocked. An AutoFilter changes no cell's contents, so there
/// the box is the only thing that decides.
#[test]
fn a_protected_sheet_allows_sorting_and_filtering_only_when_it_says_so() {
    let allow = |s: &mut Session, f: fn(&mut cella_model::SheetProtection)| {
        let d = s.doc_mut().unwrap();
        let mut wb = (*d.wb).clone();
        if let Some(p) = wb.sheet_mut(0).and_then(|sh| sh.protection.as_mut()) {
            f(p);
        }
        d.wb = std::sync::Arc::new(wb);
    };
    // Three rows under a header, and the cells unlocked so that the tick box is what decides.
    let book = || {
        let mut s = s();
        for (c, v) in [("A1", "Head"), ("A2", "2"), ("A3", "1")] {
            s.execute("cell.set", json!({"cell": c, "input": v})).unwrap();
        }
        s.execute("home.lockCell", json!({"range": "A1:A3", "on": false})).unwrap();
        s
    };
    let order = |s: &Session| (v(s, "A2"), v(s, "A3"));

    // Unprotected: both work, so the guard has not made the ordinary case stricter.
    let mut s = book();
    s.execute("data.sortAscending", json!({})).unwrap();
    assert_eq!(order(&s), (Value::Number(1.0), Value::Number(2.0)));
    s.execute("data.filter", json!({})).unwrap();

    // Protected with nothing ticked, which is what Excel's dialog opens with: both refused.
    let mut s = book();
    s.execute("review.protectSheet", json!({})).unwrap();
    for (cmd, args) in [
        ("data.sortAscending", json!({})),
        ("data.sortDescending", json!({})),
        // Sort… needs a key to be a sort at all: with none it does nothing either way.
        ("data.sort", json!({"keys": [{"column": "A", "order": "asc"}]})),
        ("data.filter", json!({})),
        ("data.filterBy", json!({})),
    ] {
        let e = s.execute(cmd, args).expect_err(cmd).to_string();
        assert!(e.contains("protected sheet"), "{cmd}: {e}");
    }
    // Refused, not half-applied: the rows are where they were.
    assert_eq!(order(&s), (Value::Number(2.0), Value::Number(1.0)));
    assert!(s.doc().unwrap().wb.sheet(0).unwrap().autofilter.is_none());

    // Sort ticked: sorting works on the unlocked range; filtering is still refused.
    let mut s = book();
    s.execute("review.protectSheet", json!({})).unwrap();
    allow(&mut s, |p| p.sort = true);
    s.execute("data.sortAscending", json!({})).unwrap();
    assert_eq!(order(&s), (Value::Number(1.0), Value::Number(2.0)), "sorted under the header");
    assert!(s.execute("data.filter", json!({})).is_err(), "Use AutoFilter is still off");

    // Use AutoFilter ticked: the filter goes on, and sorting is refused.
    let mut s = book();
    s.execute("review.protectSheet", json!({})).unwrap();
    allow(&mut s, |p| p.autofilter = true);
    s.execute("data.filter", json!({})).unwrap();
    assert!(s.doc().unwrap().wb.sheet(0).unwrap().autofilter.is_some(), "the AutoFilter is on");
    assert!(s.execute("data.sortAscending", json!({})).is_err(), "Sort is still off");
    // Unprotecting gives sorting back.
    s.execute("review.unprotectSheet", json!({})).unwrap();
    s.execute("data.sortAscending", json!({})).unwrap();

    // Locked cells: ticking Sort does not let them be reordered, as in Excel.
    let mut s = {
        let mut t = super::tests::s();
        for (c, v) in [("A1", "Head"), ("A2", "2"), ("A3", "1")] {
            t.execute("cell.set", json!({"cell": c, "input": v})).unwrap();
        }
        t
    };
    s.execute("review.protectSheet", json!({})).unwrap();
    allow(&mut s, |p| p.sort = true);
    assert!(s.execute("data.sortAscending", json!({})).is_err(), "locked cells cannot be sorted");
    assert_eq!(order(&s), (Value::Number(2.0), Value::Number(1.0)));
}

#[test]
fn convert_to_number_turns_numbers_stored_as_text_into_numbers() {
    let mut s = s();
    let value = |s: &mut Session, cell: &str| s.execute("cell.get", json!({"cell": cell})).unwrap()["value"].clone();
    for (cell, input) in [("A1", "'123"), ("A2", "'1,000.5"), ("A3", "'abc"), ("A4", "'3/4/2026"), ("A5", "=\"7\"")] {
        s.execute("cell.set", json!({"cell": cell, "input": input})).unwrap();
    }
    s.execute("home.bold", json!({"range": "A1", "on": true})).unwrap();
    let r = s.execute("formulas.convertToNumber", json!({"range": "A1:A5"})).unwrap();
    assert_eq!(r["converted"], 2);
    assert_eq!(value(&mut s, "A1"), json!(123.0));
    assert_eq!(value(&mut s, "A2"), json!(1000.5));
    // Words, date text and a formula's text result stay as they are.
    assert_eq!(value(&mut s, "A3"), json!("abc"));
    assert_eq!(value(&mut s, "A4"), json!("3/4/2026"));
    assert_eq!(value(&mut s, "A5"), json!("7"));
    assert_eq!(s.execute("cell.get", json!({"cell": "A1"})).unwrap()["style"]["font"]["bold"], true, "the format is kept");
    // SUM now counts them; undo brings the text back in one step.
    s.execute("cell.set", json!({"cell": "B1", "input": "=SUM(A1:A2)"})).unwrap();
    assert_eq!(value(&mut s, "B1"), json!(1123.5));
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(value(&mut s, "A1"), json!("123"));
    // With no range it works on the selection.
    s.execute("selection.set", json!({"range": "A2"})).unwrap();
    assert_eq!(s.execute("formulas.convertToNumber", json!({})).unwrap()["converted"], 1);
    assert_eq!(value(&mut s, "A1"), json!("123"));
}

#[test]
fn saving_csv_keeps_leading_empty_columns_and_rows() {
    let wb = cella_xlsx::read_csv(b",x\r\n\r\n,,y\r\n", &cella_xlsx::CsvOptions::default()).unwrap();
    let out = crate::io::save_bytes(&wb, "a.csv").unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), ",x,\r\n,,\r\n,,y\r\n");
}

#[test]
fn rotate_rejects_flip_param_instead_of_swapping_size() {
    let mut s = s();
    let id = s.execute("insert.shape", json!({"kind": "rectangle"})).unwrap()["shape"].clone();
    let size = |s: &Session| {
        let a = &s.doc().unwrap().wb.active().unwrap().shapes[0].anchor;
        (a.width, a.height)
    };
    let (w, h) = size(&s);
    assert_ne!(w, h);
    let before = s.doc().unwrap().wb.clone();
    for flip in ["horizontal", "vertical", "sideways"] {
        let r = s.execute("arrange.rotate", json!({"kind": "shape", "id": id, "flip": flip}));
        assert!(matches!(r, Err(crate::EngineError::BadParams { .. })), "flip {flip}: {r:?}");
        assert_eq!(size(&s), (w, h));
        assert!(std::sync::Arc::ptr_eq(&s.doc().unwrap().wb, &before));
    }
    s.execute("arrange.rotate", json!({"kind": "shape", "id": id})).unwrap();
    assert_eq!(size(&s), (h, w));
}

#[test]
fn box_whisker_quartile_methods_survive_xlsx() {
    use cella_model::QuartileMethod;
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"range": "A1:C5", "type": "boxWhisker"})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().charts[0].series[0].quartiles, QuartileMethod::Exclusive);
    s.execute("chart.set", json!({"quartiles": "inclusive"})).unwrap();
    assert!(s.doc().unwrap().wb.active().unwrap().charts[0].series.iter().all(|s| s.quartiles == QuartileMethod::Inclusive));
    for invalid in [json!("median"), json!(null), json!(1)] {
        assert!(s.execute("chart.set", json!({"quartiles": invalid, "title": "Changed"})).is_err());
    }
    assert_ne!(s.doc().unwrap().wb.active().unwrap().charts[0].title.as_deref(), Some("Changed"));
    // Imported series can differ; changing a chart's setting applies to all its series.
    let mut wb = (*s.doc().unwrap().wb).clone();
    let sh = wb.sheet_mut(0).unwrap();
    assert!(sh.charts[0].series.len() > 1);
    sh.charts[0].series[1].quartiles = QuartileMethod::Exclusive;
    let bytes = cella_xlsx::write_xlsx(&wb).unwrap();
    let (back, _) = cella_xlsx::read_xlsx(&bytes).unwrap();
    let series = &back.active().unwrap().charts[0].series;
    assert_eq!(series[0].quartiles, QuartileMethod::Inclusive);
    assert_eq!(series[1].quartiles, QuartileMethod::Exclusive);
    s.execute("chart.set", json!({"quartiles": "exclusive"})).unwrap();
    assert!(s.doc().unwrap().wb.active().unwrap().charts[0].series.iter().all(|s| s.quartiles == QuartileMethod::Exclusive));
}

#[test]
fn journal_is_capped_by_serialized_size() {
    let mut s = s();
    s.execute("cell.set", json!({"cell": "A1", "input": "5"})).unwrap();
    // Many fat entries: the oldest go once the byte cap is passed. (One huge string cannot do it
    // any more — a string past JOURNAL_MAX_STRING is boxed down to a marker, see journal_params.)
    let pad = "x".repeat(crate::cmd::JOURNAL_MAX_STRING - 64);
    let n = crate::JOURNAL_MAX_BYTES / pad.len() + 100;
    for i in 0..n {
        s.execute("selection.set", json!({"range": "B2", "pad": pad, "n": i})).unwrap();
    }
    let bytes: usize = s.journal.iter().map(|e| serde_json::to_vec(e).unwrap().len()).sum();
    assert!(bytes <= crate::JOURNAL_MAX_BYTES, "{bytes}");
    assert!(s.journal.len() < n, "{}", s.journal.len());
    assert_eq!(s.journal.last().unwrap().1["n"], json!(n - 1), "the newest entries stay");
    // Small entries are kept as they were.
    s.execute("cell.set", json!({"cell": "A2", "input": "=SUM(A1)"})).unwrap();
    assert_eq!(s.journal.last().unwrap(), &("cell.set".to_string(), json!({"cell": "A2", "input": "=SUM(A1)"})));
}

#[test]
fn recording_keeps_its_steps_when_the_journal_is_trimmed() {
    let mut s = s();
    for _ in 0..9_990 {
        s.execute("selection.set", json!({"range": "A1"})).unwrap();
    }
    s.execute("automate.recordActions", json!({})).unwrap();
    // The 10th entry past the start overflows the 10,000-entry cap and drops the oldest half.
    for i in 0..20 {
        s.execute("cell.set", json!({"cell": "B1", "input": format!("step{i}")})).unwrap();
    }
    let r = s.execute("automate.recordActions", json!({"stop": true, "name": "Steps"})).unwrap();
    assert_eq!(r["steps"], 20, "{r}");
    let script = crate::cmd::stash::get(&s.doc().unwrap().wb, "scripts").unwrap();
    assert!(script.contains("step0") && script.contains("step19") && !script.contains("selection.set"), "{script}");
}

#[test]
fn html_export_draws_charts_as_inline_svg_with_their_text() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Month", "Sales"], ["Jan", 5], ["Feb", 7], ["Mar", 9]]})).unwrap();
    s.execute("insert.chart", json!({"range": "A1:B4", "type": "column", "title": "Quarterly <Sales>", "at": "D2", "width": 300, "height": 200}))
        .unwrap();
    let html = crate::io::to_html(&s.doc().unwrap().wb, 0).unwrap();
    assert!(html.contains("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"300\" height=\"200\""), "{html}");
    assert!(html.contains(">Quarterly &lt;Sales&gt;</text>"), "the title is drawn as escaped text: {html}");
    assert!(html.contains("position:absolute;left:"), "{html}");
    assert!(html.contains("<rect "), "{html}");
}

#[test]
fn html_export_draws_pie_wedges_as_svg_paths() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["Region", "Share"], ["North", 60], ["South", 40]]})).unwrap();
    s.execute("insert.chart", json!({"range": "A1:B3", "type": "pie", "title": "Share"})).unwrap();
    let html = crate::io::to_html(&s.doc().unwrap().wb, 0).unwrap();
    assert!(html.matches("<path d=\"M").count() >= 2, "one wedge per slice: {html}");
    assert!(html.contains(">North</text>") && html.contains(">South</text>"), "the legend names the slices: {html}");
}

#[test]
fn html_export_without_pictures_or_charts_has_no_fixed_geometry() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["a", "b"]]})).unwrap();
    let html = crate::io::to_html(&s.doc().unwrap().wb, 0).unwrap();
    assert!(!html.contains("<colgroup>") && !html.contains("table-layout") && !html.contains("<svg") && !html.contains("<img"), "{html}");
}

#[test]
fn a_table_filter_survives_a_save_and_reload() {
    // A sheet AutoFilter may not overlap a table, so the table part is the only place its
    // criteria can go. On opening, the table's filter is the sheet's active filter again: the
    // rows it hides count as filtered by SUBTOTAL, and the dropdown shows the selected values.
    let mut s = s();
    s.execute("range.setValues", json!({"range": "B2", "values": [["Name", "Qty"], ["a", 1], ["b", 2], ["c", 3], ["d", -1]]})).unwrap();
    s.execute("insert.table", json!({"range": "B2:C6", "header": true, "name": "T"})).unwrap();
    s.execute("cell.set", json!({"cell": "E1", "input": "=SUBTOTAL(9,T[Qty])"})).unwrap();
    assert_eq!(v(&s, "E1"), Value::Number(5.0));
    s.execute("data.filterBy", json!({"column": "C", "custom": {"op": ">", "value": "0"}})).unwrap();
    let hidden = |s: &Session| s.doc().unwrap().wb.active().unwrap().is_row_hidden(5);
    let filtered = |s: &Session| s.doc().unwrap().wb.active().unwrap().is_row_filtered(5);
    assert!(hidden(&s) && filtered(&s), "the -1 row is hidden by the filter");
    assert_eq!(v(&s, "E1"), Value::Number(6.0));
    reopen(&mut s);
    assert!(hidden(&s) && filtered(&s), "the filter (not a hand-hidden row) came back");
    assert_eq!(v(&s, "E1"), Value::Number(6.0), "after reopening");
    s.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!(v(&s, "E1"), Value::Number(6.0), "after F9");
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    use cella_model::FilterCriterion;
    // The file holds the criteria in the table part (a sheet AutoFilter may not overlap a table);
    // opening moves them back to the sheet's one live filter, so Clear Filter and the dropdown
    // work on them, and not a second copy left on the table to drift out of step.
    let af = sh.autofilter.as_ref().expect("the filter came back as the sheet's");
    assert!(
        matches!(af.criteria.as_slice(), [(1, FilterCriterion::Custom { a, b: None, .. })] if a == &(">".to_string(), "0".to_string())),
        "{:?}",
        af.criteria
    );
    assert!(sh.tables[0].filter.is_empty(), "the table part's criteria are not duplicated on the table");
}

#[test]
fn a_column_count_that_reads_its_own_cells_is_circular() {
    // `=COUNTIF(I:I,">0")` in a cell of column I reads its own cell. The read returns #CIRC!, but
    // COUNTIF ignores non-matching values, so the result used to be a number that depended on the
    // order the pass computed the column in (and F9 gave a different one). It is a circular
    // reference, and stays explicit (found by the command-sequence fuzzer).
    let mut s = s();
    s.execute("range.setValues", json!({"range": "H1", "values": [[163, 101], [null, 159]]})).unwrap();
    // The fill's origin is the selection, so a whole-column reference stays in its own column.
    s.execute("selection.set", json!({"range": "I:I"})).unwrap();
    s.execute("range.fill", json!({"input": "=COUNTIF(I:I,\">0\")", "range": "G8:I15"})).unwrap();
    // A formula that reads a loop cell sees the #CIRC! too, before and after F9.
    s.execute("cell.set", json!({"cell": "G14", "input": "=I12*J18"})).unwrap();
    for row in 8..=15 {
        assert_eq!(v(&s, &format!("I{row}")), Value::Error(cella_core::CellError::Circ), "I{row}");
    }
    assert_eq!(v(&s, "G14"), Value::Error(cella_core::CellError::Circ));
    s.execute("formulas.calculateNow", json!({})).unwrap();
    for row in 8..=15 {
        assert_eq!(v(&s, &format!("I{row}")), Value::Error(cella_core::CellError::Circ), "I{row} after F9");
    }
    assert_eq!(v(&s, "G14"), Value::Error(cella_core::CellError::Circ), "G14 after F9");
}

#[test]
fn a_formula_never_reads_the_watch_list() {
    // The Watch Window list is view state kept in the workbook's private names: the chunked
    // `_gc_watch_<n>` store now, and `_sc_watch` in a file written before it. It survives undo
    // (deleting it is not an edit), so a formula that read it would keep a stale value when the
    // name came or went (found by the command-sequence fuzzer). Private names are invisible to
    // formulas: the reference is `#NAME?` before and after, and a full recalc agrees.
    for name in ["_gc_watch_0", "_sc_watch"] {
        let mut s = s();
        s.execute("formulas.watchWindow", json!({"add": "C12:E15"})).unwrap();
        if name == "_sc_watch" {
            // An older file holds the same list in one `_sc_` name.
            s.execute("formulas.defineName", json!({"name": name, "refersTo": "\"[\"\"C12:E15\"\"]\""})).unwrap();
        } else {
            assert!(s.doc().unwrap().wb.names.iter().any(|n| n.name == name), "{name} is the store");
        }
        s.execute("cell.set", json!({"cell": "C3", "input": format!("=SUM({name})")})).unwrap();
        assert_eq!(v(&s, "C3"), Value::Error(cella_core::CellError::Name), "{name}");
        // `force`: the name commands refuse a chunk of the store unless told twice, and this test
        // is about what a formula sees, so it clears the name the way its own writer would.
        s.execute("formulas.deleteName", json!({"name": name, "force": true})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(v(&s, "C3"), Value::Error(cella_core::CellError::Name), "{name} after undo");
        s.execute("formulas.calculateNow", json!({})).unwrap();
        assert_eq!(v(&s, "C3"), Value::Error(cella_core::CellError::Name), "{name} after recalc");
    }
}

#[test]
fn reopening_a_file_keeps_the_array_that_won_a_spill_contest() {
    // K7 spills over L7:M10 and L2 wants the same cells: whichever was entered first keeps them
    // and the other is #SPILL!. The file records the winner's range and its values, so opening it
    // must not lay the arrays out in row-major order and hand the cells to the other one (found
    // by the command-sequence fuzzer).
    for (order, anchor) in [(["K7", "L2"], "K7"), (["L2", "K7"], "L2")] {
        let mut s = self::s();
        for cell in order {
            let input = if cell == "K7" { "=SEQUENCE(4,3)" } else { "=SEQUENCE(9,3)" };
            s.execute("cell.set", json!({"cell": cell, "input": input})).unwrap();
        }
        let other = if anchor == "K7" { "L2" } else { "K7" };
        assert_eq!(v(&s, anchor), Value::Number(1.0), "{order:?}");
        assert_eq!(v(&s, other), Value::Error(cella_core::CellError::Spill), "{order:?}");
        reopen(&mut s);
        assert_eq!(v(&s, anchor), Value::Number(1.0), "{order:?}, reopened");
        assert_eq!(v(&s, other), Value::Error(cella_core::CellError::Spill), "{order:?}, reopened");
        s.execute("formulas.calculateNow", json!({})).unwrap();
        assert_eq!(v(&s, anchor), Value::Number(1.0), "{order:?}, after F9");
        assert_eq!(v(&s, other), Value::Error(cella_core::CellError::Spill), "{order:?}, after F9");
    }
}

#[test]
fn reopening_a_file_keeps_a_spilled_array_that_reads_its_own_source() {
    // #CIRC! at the anchor is not spilled state; the file caches it as 0 (`#CIRC!` is not an error
    // code of the format) and opening has to find it again, not spill part of the source.
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["H1", "H2"], [1, 2], [3, 4], [5, 6], [7, 8], [9, 10]]})).unwrap();
    s.execute("cell.set", json!({"cell": "A2", "input": "=TRANSPOSE(A1:B6)"})).unwrap();
    assert_eq!(v(&s, "A2"), Value::Error(cella_core::CellError::Circ));
    reopen(&mut s);
    assert_eq!(v(&s, "A2"), Value::Error(cella_core::CellError::Circ));
    assert_eq!(v(&s, "B2"), Value::Number(2.0), "the source is not covered by a spill");
    s.execute("formulas.calculateNow", json!({})).unwrap();
    assert_eq!(v(&s, "A2"), Value::Error(cella_core::CellError::Circ));
    assert_eq!(v(&s, "B2"), Value::Number(2.0));
}

// ---------------------------------------------------------------- line metadata through physical ids

/// A sheet's line metadata as logical entries, the way the document format stores it.
fn line_entries(map: &cella_model::LineMap) -> Vec<(u32, cella_model::LineInfo)> {
    map.iter().map(|(line, info)| (line, *info)).collect()
}

/// The entries a file keeps: a line that is entirely default has nothing to write, so the format
/// drops it (a mapped line map and an identity one read back the same either way).
fn stored_line_entries(map: &cella_model::LineMap) -> Vec<(u32, cella_model::LineInfo)> {
    line_entries(map).into_iter().filter(|(_, info)| *info != cella_model::LineInfo::default()).collect()
}

#[test]
fn inserted_lines_inherit_the_line_before_and_reset_group_state() {
    let mut s = s();
    s.execute("home.rowHeight", json!({"rows": "2:2", "height": 40})).unwrap();
    s.execute("home.rowHeight", json!({"rows": "3:3", "height": 70})).unwrap();
    s.execute("home.bold", json!({"range": "2:2"})).unwrap();
    s.execute("home.columnWidth", json!({"cols": "B:B", "width": 120})).unwrap();
    s.execute("home.columnWidth", json!({"cols": "C:C", "width": 200})).unwrap();
    s.execute("home.bold", json!({"range": "B:B"})).unwrap();
    {
        // The line above the insert is grouped, hidden and collapsed; the inserted line must not
        // copy those three (Excel's "Format Same As Above" brings the format, not the group).
        let wb = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb);
        let sh = wb.sheet_mut(0).unwrap();
        let row = sh.rows.entry(1).or_default();
        row.hidden = true;
        row.outline = 2;
        row.collapsed = true;
        let col = sh.cols.entry(1).or_default();
        col.hidden = true;
        col.outline = 2;
        col.collapsed = true;
    }
    let (above, below, left, right) = {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        (*sh.rows.get(&1).unwrap(), *sh.rows.get(&2).unwrap(), *sh.cols.get(&1).unwrap(), *sh.cols.get(&2).unwrap())
    };
    s.execute("home.insertRows", json!({"rows": "3:3"})).unwrap();
    s.execute("home.insertColumns", json!({"cols": "C:C"})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        assert_eq!(sh.rows.get(&0), None, "row 1 had nothing to inherit");
        assert_eq!(sh.rows.get(&1), Some(&above), "the line above is untouched");
        let row = *sh.rows.get(&2).unwrap();
        assert_eq!(row.size, Some(40.0), "the inserted row takes the height above");
        assert!(row.custom, "and the user-set flag");
        assert_eq!(row.style, above.style, "and the row format");
        assert!(!row.hidden && row.outline == 0 && !row.collapsed, "group state is reset: {row:?}");
        assert_eq!(sh.rows.get(&3), Some(&below), "the row that was below kept its own metadata");
        let col = *sh.cols.get(&2).unwrap();
        assert_eq!(col.size, Some(120.0), "the inserted column takes the width to its left");
        assert_eq!(col.style, left.style);
        assert!(!col.hidden && col.outline == 0 && !col.collapsed, "group state is reset: {col:?}");
        assert_eq!(sh.cols.get(&3), Some(&right), "the column that was right of it kept its own metadata");
    }
    // Inserting at the top has no line before it: the new line stays bare.
    let mut s = self::s();
    s.execute("home.rowHeight", json!({"rows": "1:1", "height": 40})).unwrap();
    s.execute("home.insertRows", json!({"rows": "1:1"})).unwrap();
    let d = s.doc().unwrap();
    let sh = d.wb.active().unwrap();
    assert!(sh.rows.get(&0).is_none(), "row 1 at the top inherits nothing");
    assert_eq!(sh.rows.get(&1).and_then(|i| i.size), Some(40.0), "and the old row 1 moved down");
}

#[test]
fn deleted_lines_drop_their_metadata_and_shift_the_rest() {
    let mut s = s();
    for (lines, height) in [("2:2", 30.0), ("3:3", 50.0), ("4:4", 70.0)] {
        s.execute("home.rowHeight", json!({"rows": lines, "height": height})).unwrap();
    }
    for (lines, width) in [("B:B", 100.0), ("C:C", 200.0), ("D:D", 300.0)] {
        s.execute("home.columnWidth", json!({"cols": lines, "width": width})).unwrap();
    }
    s.execute("home.hideRows", json!({"rows": "5:5"})).unwrap();
    assert_eq!(line_entries(&s.doc().unwrap().wb.active().unwrap().rows).len(), 4);

    s.execute("home.deleteRows", json!({"rows": "3:3"})).unwrap();
    s.execute("home.deleteColumns", json!({"cols": "B:B"})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        // Row index 2 (height 50) was deleted; the row below moved up with its own height.
        assert_eq!(sh.rows.get(&2).and_then(|i| i.size), Some(70.0), "row 3 took the deleted row's place");
        assert!(sh.rows.get(&3).is_some_and(|i| i.hidden), "the hidden row moved up too");
        assert!(sh.rows.get(&4).is_none(), "nothing is left below it");
        assert_eq!(sh.rows.len(), 3);
        // Column B was deleted; C and D moved left.
        assert_eq!((sh.cols.get(&1).and_then(|i| i.size), sh.cols.get(&2).and_then(|i| i.size)), (Some(200.0), Some(300.0)));
        assert!(sh.cols.get(&3).is_none());
        assert_eq!(sh.cols.len(), 2);
        assert_eq!((sh.col_width(1), sh.col_width(2)), (200.0, 300.0), "the sheet draws the shifted widths");
    }
}

#[test]
fn undo_restores_line_metadata_after_structural_edits() {
    let mut s = s();
    s.execute("home.rowHeight", json!({"rows": "2:3", "height": 40})).unwrap();
    s.execute("home.hideRows", json!({"rows": "5:5"})).unwrap();
    s.execute("home.columnWidth", json!({"cols": "B:C", "width": 120})).unwrap();
    s.execute("home.hideColumns", json!({"cols": "E:E"})).unwrap();
    let (rows, cols) = {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        (line_entries(&sh.rows), line_entries(&sh.cols))
    };

    s.execute("home.insertRows", json!({"rows": "2:4"})).unwrap();
    s.execute("home.insertColumns", json!({"cols": "B:B"})).unwrap();
    let inserted = {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        (line_entries(&sh.rows), line_entries(&sh.cols))
    };
    assert_ne!(inserted.0, rows);
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        assert_eq!((line_entries(&sh.rows), line_entries(&sh.cols)), (rows.clone(), cols.clone()), "undo restores the metadata exactly");
    }
    s.execute("edit.redo", json!({})).unwrap();
    s.execute("edit.redo", json!({})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        assert_eq!((line_entries(&sh.rows), line_entries(&sh.cols)), inserted, "redo restores it too");
    }

    let before_delete = inserted.clone();
    s.execute("home.deleteRows", json!({"rows": "3:3"})).unwrap();
    s.execute("home.deleteColumns", json!({"cols": "B:B"})).unwrap();
    let deleted = {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        (line_entries(&sh.rows), line_entries(&sh.cols))
    };
    assert_ne!(deleted.0, before_delete.0);
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        assert_eq!((line_entries(&sh.rows), line_entries(&sh.cols)), before_delete, "undo restores a deleted line's metadata");
    }
    s.execute("edit.redo", json!({})).unwrap();
    s.execute("edit.redo", json!({})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        assert_eq!((line_entries(&sh.rows), line_entries(&sh.cols)), deleted, "redo deletes it again");
    }
}

#[test]
fn moved_columns_take_their_metadata_along_and_undo_puts_it_back() {
    let mut s = s();
    for (col, width) in [("A:A", 50.0), ("B:B", 60.0), ("C:C", 70.0), ("D:D", 80.0)] {
        s.execute("home.columnWidth", json!({"cols": col, "width": width})).unwrap();
    }
    let before = line_entries(&s.doc().unwrap().wb.active().unwrap().cols);
    s.execute("sheet.moveColumns", json!({"cols": "B:C", "before": 0})).unwrap();
    let widths = |s: &Session| (0..4).map(|c| s.doc().unwrap().wb.active().unwrap().col_width(c)).collect::<Vec<f32>>();
    assert_eq!(widths(&s), [60.0, 70.0, 50.0, 80.0], "B:C moved before A with their widths");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(widths(&s), [50.0, 60.0, 70.0, 80.0]);
    assert_eq!(line_entries(&s.doc().unwrap().wb.active().unwrap().cols), before, "undo restores the column metadata");
}

#[test]
fn a_mapped_sheet_saves_and_reopens_with_its_line_metadata() {
    let mut s = s();
    s.execute("home.rowHeight", json!({"rows": "2:3", "height": 40})).unwrap();
    s.execute("home.hideRows", json!({"rows": "4:4"})).unwrap();
    s.execute("home.columnWidth", json!({"cols": "B:C", "width": 120})).unwrap();
    s.execute("home.hideColumns", json!({"cols": "D:D"})).unwrap();
    // A structural edit moves the metadata onto a non-identity line map, which is what the file
    // has to flatten back to logical lines.
    s.execute("home.insertRows", json!({"rows": "2:2"})).unwrap();
    s.execute("home.insertColumns", json!({"cols": "B:B"})).unwrap();
    let (rows, cols) = {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        (stored_line_entries(&sh.rows), stored_line_entries(&sh.cols))
    };
    assert!(!rows.is_empty() && !cols.is_empty());
    reopen(&mut s);
    let (back_rows, back_cols) = {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        (stored_line_entries(&sh.rows), stored_line_entries(&sh.cols))
    };
    assert_eq!(back_rows, rows, "row metadata after an XLSX round trip");
    assert_eq!(back_cols, cols, "column metadata after an XLSX round trip");
}

/// `document.compact` reclaims what no logical row or column reaches without changing content,
/// adding a history entry or moving the dirty bit. A clean document stays clean, a dirty one stays
/// dirty, and `document.inspect`'s `cells` count ends up equal to what `sheet.read` shows.
#[test]
fn document_compact_preserves_content() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1], [2], [3]]})).unwrap();
    s.execute("cell.set", json!({"cell": "B1", "input": "=A1*2"})).unwrap();
    // Save and reopen so the document starts clean, like a freshly opened file.
    reopen(&mut s);
    let read = |s: &mut Session| s.execute("sheet.read", json!({})).unwrap();
    let inspect = |s: &mut Session| s.execute("document.inspect", json!({})).unwrap();
    let history = |s: &mut Session| s.execute("history.list", json!({})).unwrap();
    let (before_read, before_inspect, before_history) = (read(&mut s), inspect(&mut s), history(&mut s));
    assert!(!s.doc().unwrap().is_dirty());
    assert_eq!(s.execute("document.compact", json!({})).unwrap(), json!({"cells": 0, "bands": 0, "pages": 0, "pageBytes": 0, "changed": false}));
    assert_eq!(
        s.execute("document.compact", json!({"sheet": 0})).unwrap(),
        json!({"cells": 0, "bands": 0, "pages": 0, "pageBytes": 0, "changed": false})
    );
    assert!(s.execute("document.compact", json!({"sheet": 9})).is_err(), "a sheet that does not exist is refused");
    assert_eq!(read(&mut s), before_read);
    assert_eq!(inspect(&mut s), before_inspect);
    assert_eq!(history(&mut s), before_history);
    assert!(!s.doc().unwrap().is_dirty(), "a clean document stays clean");

    // A direct model shift leaves cells no logical row can reach; the engine's own delete pairs
    // every shift with a take, so only a direct shift can inject an orphan.
    {
        let d = s.doc_mut().unwrap();
        let wb = std::sync::Arc::make_mut(&mut d.wb);
        std::sync::Arc::make_mut(&mut wb.sheets[0]).cells.shift_rows(1, -1);
    }
    assert!(s.doc().unwrap().is_dirty(), "the injected shift changed the workbook");
    let (dirty_read, dirty_inspect, dirty_history) = (read(&mut s), inspect(&mut s), history(&mut s));
    let orphaned = dirty_inspect["sheets"][0]["cells"].as_u64().unwrap();
    assert_eq!(orphaned, 4, "the two cells of the dropped row still count");
    let out = s.execute("document.compact", json!({})).unwrap();
    assert_eq!(out, json!({"cells": 2, "bands": 0, "pages": 0, "pageBytes": 0, "changed": true}));
    assert_eq!(read(&mut s), dirty_read, "the reachable content is unchanged");
    assert_eq!(history(&mut s), dirty_history, "compaction is not an edit");
    assert!(s.doc().unwrap().is_dirty(), "a dirty document stays dirty");
    let after = inspect(&mut s);
    assert_eq!(after["sheets"][0]["usedRange"], dirty_inspect["sheets"][0]["usedRange"]);
    assert_eq!(after["sheets"][0]["cells"], json!(orphaned - 2));
    let rows = read(&mut s)["values"].as_array().unwrap().len();
    assert_eq!(rows, 2, "sheet.read sees the two surviving rows");
}

/// Saving folds away an orphan before the file becomes the document's baseline, and the bytes do
/// not change: a save, a reopen and a second save produce the same file.
#[test]

fn file_save_compacts_without_changing_the_bytes() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("cella-compact-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut s = s();
    let values: Vec<Vec<i32>> = (0..200).map(|i| vec![i]).collect();
    s.execute("range.setValues", json!({"range": "A1", "values": values})).unwrap();
    // Page the sheet and leave the last row without an inverse: only compaction can reclaim it.
    {
        let d = s.doc_mut().unwrap();
        let wb = std::sync::Arc::make_mut(&mut d.wb);
        let sh = std::sync::Arc::make_mut(&mut wb.sheets[0]);
        assert!(sh.cells.enable_paging());
        sh.cells.shift_rows(200, -1);
        assert_eq!(sh.cells.len(), 200);
        assert_eq!(sh.cells.iter().count(), 199, "the shift left an orphan");
    }
    assert!(s.doc().unwrap().is_dirty());
    let first = dir.join("first.xlsx");
    s.execute("file.save", json!({"path": first})).unwrap();
    assert!(!s.doc().unwrap().is_dirty());
    {
        let d = s.doc().unwrap();
        let sh = d.wb.active().unwrap();
        assert_eq!(sh.cells.len(), 199, "save reclaimed the orphan");
        assert_eq!(sh.cells.iter().count(), 199);
        assert_eq!(sh.cells.paged_band_count(), 4, "the sheet stays paged");
    }
    let bytes = std::fs::read(&first).unwrap();
    assert_eq!(bytes.len() as u64, std::fs::metadata(&first).unwrap().len());
    // Reopen the bytes just written and save again: compaction changed no cell, so the file is
    // byte-for-byte the same.
    s.execute("file.open", json!({"name": "first.xlsx", "base64": crate::io::base64_encode(&bytes)})).unwrap();
    assert!(!s.doc().unwrap().is_dirty());
    let second = dir.join("second.xlsx");
    s.execute("file.saveAs", json!({"path": second})).unwrap();
    assert!(!s.doc().unwrap().is_dirty());
    assert_eq!(std::fs::read(&second).unwrap(), bytes, "reopening and saving again writes the same bytes");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A compaction appends the page it rewrote; the command folds the file back to its live pages
/// once the history is at least half of it, and the cells read the same before and after.
#[test]
fn document_compact_rewrites_the_page_file_when_most_of_it_is_history() {
    let mut s = s();
    let values: Vec<Vec<i32>> = (0..200).map(|i| vec![i]).collect();
    s.execute("range.setValues", json!({"range": "A1", "values": values})).unwrap();
    {
        let d = s.doc_mut().unwrap();
        let wb = std::sync::Arc::make_mut(&mut d.wb);
        let sh = std::sync::Arc::make_mut(&mut wb.sheets[0]);
        // Page the sheet and delete the three bands' rows below the first, leaving their cells
        // without an inverse: only compaction can reclaim them, and the file keeps their bytes.
        assert!(sh.cells.enable_paging());
        sh.cells.shift_rows(200, -136);
    }
    let before = s.doc().unwrap().wb.active().unwrap().cells.page_file_bytes();
    let out = s.execute("document.compact", json!({})).unwrap();
    let reclaimed = out["pageBytes"].as_u64().unwrap();
    assert!(reclaimed > 0, "the rewritten page is history now: {out}");
    let after = s.doc().unwrap().wb.active().unwrap().cells.page_file_bytes();
    assert_eq!(after + reclaimed, before, "the file kept the live pages and gave the copy back");
    let cells = s.doc().unwrap().wb.active().unwrap().cells.clone();
    assert_eq!(cells.page_waste(), 0);
    assert_eq!(cells.len(), 64, "the orphans are gone and every survivor is still there");
    assert_eq!(v(&s, "A1"), Value::Number(0.0));
    assert_eq!(v(&s, "A64"), Value::Number(63.0));
}
/// Compaction runs outside `commit`, so a protected sheet (whose locked cells `commit` would
/// refuse to change) does not refuse it.
#[test]
fn document_compact_does_not_orphan_on_a_protected_sheet() {
    let mut s = protected(json!({}));
    {
        let d = s.doc_mut().unwrap();
        let wb = std::sync::Arc::make_mut(&mut d.wb);
        std::sync::Arc::make_mut(&mut wb.sheets[0]).cells.shift_rows(1, -1);
    }
    let before = s.doc().unwrap().wb.active().unwrap().cells.len();
    assert_eq!(before, 7);
    let out = s.execute("document.compact", json!({})).unwrap();
    assert_eq!(out, json!({"cells": 3, "bands": 0, "pages": 0, "pageBytes": 0, "changed": true}), "the locked orphans were reclaimed");
    let cells = s.doc().unwrap().wb.active().unwrap().cells.clone();
    assert_eq!(cells.len(), before - 3);
    assert_eq!(cells.iter().count(), cells.len());
    // The unlocked cells the user may edit are still readable; compaction refused nothing.
    assert_eq!(v(&s, "D1"), Value::Number(20.0));
    assert_eq!(v(&s, "D2"), Value::Number(30.0));
}

#[test]
fn chart_formatting_commands_set_every_modelled_option() {
    use cella_model::{AxisCrossing, DisplayUnits, ErrorBarDirection, ErrorBarKind, LabelPosition};
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    s.execute(
        "chart.setAxis",
        json!({"axis": "y", "min": 10, "max": 90, "majorUnit": 20, "logBase": 10, "reversed": true, "crosses": 30, "displayUnits": "thousands", "numberFormat": "0.0"}),
    )
    .unwrap();
    let y = chart(&s).y_axis;
    assert_eq!((y.min, y.max, y.major_unit, y.log_base), (Some(10.0), Some(90.0), Some(20.0), Some(10.0)));
    assert!(y.reversed);
    assert_eq!(y.crosses, AxisCrossing::At(30.0));
    assert_eq!(y.display_units, Some(DisplayUnits::Thousands));
    assert_eq!(y.number_format.as_deref(), Some("0.0"));

    s.execute("chart.setAxis", json!({"axis": "x", "reversed": true, "majorUnit": 2, "numberFormat": ""})).unwrap();
    let x = chart(&s).x_axis;
    assert!(x.reversed);
    assert_eq!(x.major_unit, Some(2.0));
    assert_eq!(x.number_format, None);

    // Options are validated before the edit lands.
    let before = chart(&s).y_axis;
    assert!(s.execute("chart.setAxis", json!({})).is_err(), "nothing to change");
    assert!(s.execute("chart.setAxis", json!({"logBase": 1})).is_err());
    assert!(s.execute("chart.setAxis", json!({"min": 5, "max": 5})).is_err());
    assert!(s.execute("chart.setAxis", json!({"axis": "z", "min": 1})).is_err());
    assert_eq!(chart(&s).y_axis, before, "a refused axis change leaves the chart as it was");
    s.execute("chart.setAxis", json!({"axis": "y", "reset": true})).unwrap();
    assert_eq!(chart(&s).y_axis, cella_model::AxisOptions::default());

    s.execute("chart.setDataLabels", json!({"value": true, "categoryName": true, "separator": " / ", "position": "outsideEnd"})).unwrap();
    let c = chart(&s);
    assert!(c.data_labels);
    assert!(c.labels.show_value && c.labels.show_category && !c.labels.show_percentage);
    assert_eq!(c.labels.position, LabelPosition::OutsideEnd);
    assert_eq!(c.labels.separator.as_deref(), Some(" / "));
    s.execute("chart.setDataLabels", json!({"series": 1, "percentage": true})).unwrap();
    let se = chart(&s).series[1].labels.clone().unwrap();
    assert!(se.show_percentage && !se.show_value);
    // One series hides its labels while the chart keeps them.
    s.execute("chart.setDataLabels", json!({"series": 2, "on": false})).unwrap();
    assert!(chart(&s).series[2].labels.as_ref().is_some_and(|l| l.hidden));
    s.execute("chart.setDataLabels", json!({"series": 2, "on": true, "value": true})).unwrap();
    assert!(chart(&s).series[2].labels.as_ref().is_some_and(|l| !l.hidden && l.show_value));
    s.execute("chart.setDataLabels", json!({"deletePoint": 0})).unwrap();
    assert!(chart(&s).series.iter().all(|se| se.point(0).is_some_and(|p| p.no_label)));
    s.execute("chart.setDataLabels", json!({"showPoint": 0})).unwrap();
    assert!(chart(&s).series.iter().all(|se| se.point(0).is_some_and(|p| !p.no_label)));
    s.execute("chart.setDataLabels", json!({"on": false})).unwrap();
    assert!(!chart(&s).data_labels);
    assert!(chart(&s).labels.show_value, "turning labels off keeps their options");
    assert!(s.execute("chart.setDataLabels", json!({"series": 99, "value": true})).is_err());

    s.execute("chart.setErrorBars", json!({"type": "fixed", "value": 2.5, "direction": "plus", "noEndCap": true})).unwrap();
    for se in &chart(&s).series {
        let e = se.error_bars.clone().unwrap();
        assert_eq!((e.direction, e.kind, e.no_end_cap), (ErrorBarDirection::Plus, ErrorBarKind::Fixed(2.5), true));
    }
    s.execute("chart.setErrorBars", json!({"series": 0, "type": "percentage", "value": 15})).unwrap();
    assert_eq!(chart(&s).series[0].error_bars.as_ref().unwrap().kind, ErrorBarKind::Percentage(15.0));
    assert_eq!(chart(&s).series[1].error_bars.as_ref().unwrap().kind, ErrorBarKind::Fixed(2.5));
    s.execute("chart.setErrorBars", json!({"series": 0, "type": "stdDev", "value": 2})).unwrap();
    assert_eq!(chart(&s).series[0].error_bars.as_ref().unwrap().kind, ErrorBarKind::StdDev(2.0));
    s.execute("chart.setErrorBars", json!({"series": 0, "type": "custom", "plus": "{1,2,3,4,5,6}", "minus": "{6,5,4,3,2,1}"})).unwrap();
    assert!(matches!(chart(&s).series[0].error_bars.as_ref().unwrap().kind, ErrorBarKind::Custom { .. }));
    s.execute("chart.setErrorBars", json!({"series": 0, "type": "none"})).unwrap();
    assert!(chart(&s).series[0].error_bars.is_none());
    assert!(chart(&s).series[1].error_bars.is_some());
    assert!(s.execute("chart.setErrorBars", json!({})).is_err(), "a type is required");
    assert!(s.execute("chart.setErrorBars", json!({"type": "wat"})).is_err());
    assert!(s.execute("chart.setErrorBars", json!({"type": "custom"})).is_err(), "custom needs a reference");

    s.execute("chart.formatPoint", json!({"series": 0, "point": 2, "fill": "C00000", "line": "00B050", "deleteLabel": true})).unwrap();
    let p = chart(&s).series[0].point(2).copied().unwrap();
    assert_eq!((p.index, p.fill, p.line), (2, Some(cella_model::Color::Rgb(0xC00000)), Some(cella_model::Color::Rgb(0x00B050))));
    assert!(p.no_label);
    assert!(s.execute("chart.formatPoint", json!({"series": 0, "point": 2, "marker": "0070C0"})).is_err(), "a bar point has no marker");
    s.execute("chart.formatPoint", json!({"series": 0, "point": 2, "clear": true})).unwrap();
    assert!(chart(&s).series[0].point(2).is_none());
    assert!(s.execute("chart.formatPoint", json!({"series": 0})).is_err(), "a point is required");
    assert!(s.execute("chart.formatPoint", json!({"series": 99, "point": 0, "fill": "FF0000"})).is_err());
    assert!(s.execute("chart.formatPoint", json!({"series": 0, "point": 0, "fill": "not a colour"})).is_err());
    assert!(s.execute("chart.formatPoint", json!({"series": 0, "point": 0})).is_err(), "nothing to change");

    // A line point does have a marker: the colour and its own size are stored with it.
    s.execute("insert.chart", json!({"type": "line", "range": "A1:E7"})).unwrap();
    s.execute("chart.formatPoint", json!({"series": 0, "point": 1, "marker": "0070C0", "markerSize": 9})).unwrap();
    let line = s.doc().unwrap().wb.active().unwrap().charts[1].series[0].point(1).copied().unwrap();
    assert_eq!(line.marker, Some(cella_model::Color::Rgb(0x0070C0)));
    assert_eq!(line.marker_size, Some(9));
    assert!(s.execute("chart.formatPoint", json!({"series": 0, "point": 1, "markerSize": 1})).is_err(), "too small");
    assert!(s.execute("chart.formatPoint", json!({"series": 0, "point": 1, "markerSize": 73})).is_err(), "too large");

    // Everything above survives a save and reopen.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "chart.xlsx", "base64": b64})).unwrap();
    let c = chart(&s);
    assert!(c.x_axis.reversed);
    assert_eq!(c.y_axis, cella_model::AxisOptions::default(), "reset before saving");
    // Labels were switched off before the save, so no label XML is written: the options (an
    // Excel "Data Labels: None" behaviour) go with them.
    assert!(!c.data_labels);
    assert_eq!(c.labels.position, LabelPosition::Auto);
    assert_eq!(c.series[1].labels, None);
    assert_eq!(c.series[1].error_bars.as_ref().unwrap().kind, ErrorBarKind::Fixed(2.5));
    assert!(c.series[0].error_bars.is_none());
    // The line chart's point kept its own marker size through the save.
    let line = s.doc().unwrap().wb.active().unwrap().charts[1].series[0].point(1).copied().unwrap();
    assert_eq!(line.marker, Some(cella_model::Color::Rgb(0x0070C0)));
    assert_eq!(line.marker_size, Some(9));
}

#[test]
fn gridlines_and_legend_commands_set_every_modelled_option() {
    use cella_model::{Gridlines, LegendPos};
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    // Every command names its chart: the last one on the sheet is not the one under test once the
    // other charts are inserted.
    let column = s.doc().unwrap().wb.active().unwrap().charts[0].id;
    let col = |p: serde_json::Value| {
        let mut p = p;
        if let Some(o) = p.as_object_mut() {
            o.insert("chart".into(), json!(column));
        }
        p
    };
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    // As inserted: the value axis's major gridlines only, the legend in its own band.
    assert!(chart(&s).gridlines);
    assert_eq!(chart(&s).y_gridlines(), Gridlines::MAJOR);
    assert_eq!(chart(&s).x_gridlines, Gridlines::default());
    assert!(!chart(&s).legend_overlay);

    // One set at a time, per axis.
    s.execute("chart.setGridlines", col(json!({"axis": "y", "minor": true}))).unwrap();
    assert_eq!(chart(&s).y_gridlines(), Gridlines { major: true, minor: true });
    s.execute("chart.setGridlines", col(json!({"axis": "x", "major": true}))).unwrap();
    assert_eq!(chart(&s).x_gridlines, Gridlines { major: true, minor: false });
    // Both at once, as the ribbon's one switch does it.
    s.execute("chart.setGridlines", col(json!({"on": true}))).unwrap();
    assert_eq!(chart(&s).y_gridlines(), Gridlines { major: true, minor: true });
    s.execute("chart.setGridlines", col(json!({"axis": "x", "on": false}))).unwrap();
    assert_eq!(chart(&s).x_gridlines, Gridlines::default());
    // The chart-level flag chart.set has always written is the value axis's major set.
    s.execute("chart.set", col(json!({"gridlines": false}))).unwrap();
    assert_eq!(chart(&s).y_gridlines(), Gridlines { major: false, minor: true });
    s.execute("chart.setGridlines", col(json!({"major": true}))).unwrap();
    assert!(chart(&s).gridlines);

    // Refusals: nothing to change, the secondary axis, a name that is not an axis.
    assert!(s.execute("chart.setGridlines", col(json!({}))).is_err(), "a set is required");
    assert!(s.execute("chart.setGridlines", col(json!({"axis": "y2", "major": true}))).is_err());
    assert!(s.execute("chart.setGridlines", col(json!({"axis": "z", "major": true}))).is_err());
    // A chart with no axis frame, and a radar's ring of spokes, have none to draw.
    s.execute("insert.chart", json!({"type": "pie", "range": "A1:E7"})).unwrap();
    let pie = s.doc().unwrap().wb.active().unwrap().charts[1].id;
    assert!(s.execute("chart.setGridlines", json!({"chart": pie, "major": true})).is_err(), "a pie has no axes");
    s.execute("insert.chart", json!({"type": "radar", "range": "A1:E7"})).unwrap();
    let radar = s.doc().unwrap().wb.active().unwrap().charts[2].id;
    assert!(!s.execute("chart.setGridlines", json!({"chart": radar, "axis": "x", "major": true})).is_ok(), "a radar has no category axis");
    s.execute("chart.setGridlines", json!({"chart": radar, "minor": true})).unwrap();
    assert!(s.doc().unwrap().wb.active().unwrap().charts[2].gridlines_minor, "the radar's minor rings");

    // The legend: position, overlay and one entry deleted by series index.
    s.execute("chart.setLegend", col(json!({"position": "right", "overlay": true}))).unwrap();
    assert_eq!(chart(&s).legend, LegendPos::Right);
    assert!(chart(&s).legend_overlay);
    s.execute("chart.setLegend", col(json!({"deleteEntry": 1}))).unwrap();
    assert!(chart(&s).series[1].legend_deleted);
    assert!(!chart(&s).series[0].legend_deleted);
    s.execute("chart.setLegend", col(json!({"showEntry": 1}))).unwrap();
    assert!(!chart(&s).series[1].legend_deleted);
    s.execute("chart.setLegend", col(json!({"deleteEntry": 3}))).unwrap();
    s.execute("chart.setLegend", col(json!({"deleteEntry": 0}))).unwrap();
    assert_eq!(chart(&s).series.iter().map(|se| se.legend_deleted).collect::<Vec<_>>(), vec![true, false, false, true]);
    assert!(s.execute("chart.setLegend", col(json!({}))).is_err(), "an option is required");
    assert!(s.execute("chart.setLegend", col(json!({"deleteEntry": 9}))).is_err(), "no such series");
    assert!(s.execute("chart.setLegend", col(json!({"deleteEntry": 0, "showEntry": 0}))).is_err());
    assert!(s.execute("chart.setLegend", col(json!({"position": "middle"}))).is_err());
    assert!(s.execute("chart.setLegend", json!({"chart": pie, "deleteEntry": 0})).is_err(), "a pie's entries are its points");
    // A chartex legend keeps its entries in a part with no entry elements at all, but its overlay is
    // an attribute the part does have.
    s.execute("insert.chart", json!({"type": "treemap", "range": "A1:E7"})).unwrap();
    let treemap = s.doc().unwrap().wb.active().unwrap().charts[3].id;
    assert!(s.execute("chart.setLegend", json!({"chart": treemap, "deleteEntry": 0})).is_err());
    s.execute("chart.setLegend", json!({"chart": treemap, "overlay": true})).unwrap();
    // A chartex gridline is the value axis's major set and nothing else; a treemap has no axis at all.
    assert!(s.execute("chart.setGridlines", json!({"chart": treemap, "major": true})).is_err(), "a treemap has no axis");
    s.execute("insert.chart", json!({"type": "histogram", "range": "A1:E7"})).unwrap();
    let histogram = s.doc().unwrap().wb.active().unwrap().charts[4].id;
    s.execute("chart.setGridlines", json!({"chart": histogram, "major": true})).unwrap();
    assert!(s.doc().unwrap().wb.active().unwrap().charts[4].gridlines);
    assert!(s.execute("chart.setGridlines", json!({"chart": histogram, "minor": true})).is_err(), "chartex has no minor set");
    assert!(s.execute("chart.setGridlines", json!({"chart": histogram, "axis": "x", "major": true})).is_err());

    // Everything above survives a save and reopen.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "gridlines.xlsx", "base64": b64})).unwrap();
    let charts = s.doc().unwrap().wb.active().unwrap().charts.clone();
    let c = &charts[0];
    assert_eq!(c.y_gridlines(), Gridlines { major: true, minor: true });
    assert_eq!(c.x_gridlines, Gridlines::default());
    assert_eq!(c.legend, LegendPos::Right);
    assert!(c.legend_overlay);
    assert_eq!(c.series.iter().map(|se| se.legend_deleted).collect::<Vec<_>>(), vec![true, false, false, true]);
    assert!(charts[2].gridlines_minor, "the radar's minor rings");
    assert!(charts[3].legend_overlay, "a chartex legend keeps its overlay flag");
}

#[test]
fn a_label_font_is_set_at_each_level_and_survives_a_save() {
    use cella_model::{Color, LabelFont};
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();

    // The chart's labels: typeface, size, weight, italic and colour together.
    s.execute("chart.setDataLabels", json!({"value": true, "fontSize": 11, "bold": true, "italic": true, "fontName": "Arial", "color": "C00000"}))
        .unwrap();
    assert_eq!(
        chart(&s).labels.font,
        Some(LabelFont { size: Some(11.0), bold: Some(true), italic: Some(true), typeface: Some("Arial".into()), color: Some(Color::Rgb(0xC00000)) }),
        "the chart's label font"
    );
    // A theme-reference-looking or oversized name is refused, not stored.
    assert!(s.execute("chart.setDataLabels", json!({"fontName": "+mn-lt"})).is_err());
    assert!(s.execute("chart.setDataLabels", json!({"fontName": "x".repeat(65)})).is_err());
    // One series' labels take only the size; the rest stays at the chart's (absent) values.
    s.execute("chart.setDataLabels", json!({"series": 0, "fontSize": 8.5})).unwrap();
    assert_eq!(chart(&s).series[0].labels.as_ref().unwrap().font, Some(LabelFont { size: Some(8.5), ..LabelFont::default() }));
    assert_eq!(chart(&s).series[1].labels, None, "another series is untouched");
    // One point's label: weight, colour and italic, no size and no typeface of its own.
    s.execute("chart.setDataLabels", json!({"series": 0, "point": 1, "bold": false, "italic": true, "color": "0070C0"})).unwrap();
    let label = chart(&s).series[0].point_label(1).cloned().unwrap();
    assert_eq!(label.font, Some(LabelFont { size: None, bold: Some(false), italic: Some(true), typeface: None, color: Some(Color::Rgb(0x0070C0)) }));

    // A size outside the range the file holds is refused, not clamped.
    assert!(s.execute("chart.setDataLabels", json!({"fontSize": 0})).is_err());
    assert!(s.execute("chart.setDataLabels", json!({"fontSize": 401})).is_err());
    assert!(s.execute("chart.setDataLabels", json!({"color": "not a colour"})).is_err());

    // A chartex chart keeps its label font in its series' own `cx:dataLabels`, so it takes one too.
    s.execute("insert.chart", json!({"type": "treemap", "range": "A1:E7"})).unwrap();
    let treemap = s.doc().unwrap().wb.active().unwrap().charts[1].id;
    s.execute("chart.setDataLabels", json!({"chart": treemap, "fontSize": 10})).unwrap();
    // The treemap is the second chart on the sheet; `chart()` above is the column one.
    let treemap_labels = s.doc().unwrap().wb.active().unwrap().charts[1].series[0].labels.as_ref().and_then(|l| l.font.clone());
    assert_eq!(treemap_labels, Some(LabelFont { size: Some(10.0), ..LabelFont::default() }), "a chartex label font lives on the series");

    // Every level survives a save and reopen.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "label-font.xlsx", "base64": b64})).unwrap();
    let c = chart(&s);
    assert_eq!(
        c.labels.font,
        Some(LabelFont { size: Some(11.0), bold: Some(true), italic: Some(true), typeface: Some("Arial".into()), color: Some(Color::Rgb(0xC00000)) })
    );
    assert_eq!(c.series[0].labels.as_ref().unwrap().font, Some(LabelFont { size: Some(8.5), ..LabelFont::default() }));
    assert_eq!(
        c.series[0].point_label(1).and_then(|l| l.font.clone()),
        Some(LabelFont { size: None, bold: Some(false), italic: Some(true), typeface: None, color: Some(Color::Rgb(0x0070C0)) })
    );
}

/// A data label's own **box**: its fill (`c:dLbls/c:spPr`, `c:dLbl/c:spPr`) set at each level, merged the
/// same way the font is, drawn as a rectangle behind the text, and kept through a save.
#[test]
fn a_label_box_is_set_at_each_level_and_survives_a_save() {
    use cella_model::{CalloutShape, Color};
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();

    // The chart's labels get a box; `"none"` takes one away.
    s.execute("chart.setDataLabels", json!({"value": true, "fill": "F2F2F2"})).unwrap();
    assert_eq!(chart(&s).labels.fill, Some(Color::Rgb(0xF2F2F2)), "the chart's label box");
    // One series: its own colour, and the chart's stays where it is.
    s.execute("chart.setDataLabels", json!({"series": 0, "fill": "DDEBF7"})).unwrap();
    assert_eq!(chart(&s).series[0].labels.as_ref().unwrap().fill, Some(Color::Rgb(0xDDEBF7)));
    assert_eq!(chart(&s).labels.fill, Some(Color::Rgb(0xF2F2F2)), "the chart level is untouched");
    assert_eq!(chart(&s).series[1].labels, None, "another series has no box");
    // The box's shape is a level of its own: the chart's rounded, the series' square.
    s.execute("chart.setDataLabels", json!({"callout": "roundRect"})).unwrap();
    assert_eq!(chart(&s).labels.callout, Some(CalloutShape::RoundRect), "the chart's rounded box");
    s.execute("chart.setDataLabels", json!({"series": 0, "callout": "rect"})).unwrap();
    assert_eq!(chart(&s).series[0].labels.as_ref().unwrap().callout, Some(CalloutShape::Rect));
    assert!(s.execute("chart.setDataLabels", json!({"callout": "not a shape!"})).is_err());

    // One point: its own box, and only its own.
    s.execute("chart.setDataLabels", json!({"series": 0, "point": 1, "fill": "FFF2CC"})).unwrap();
    assert_eq!(chart(&s).series[0].point_label(1).and_then(|l| l.fill), Some(Color::Rgb(0xFFF2CC)));
    assert_eq!(chart(&s).series[0].point_label(0), None, "the other point has none");
    assert!(s.execute("chart.setDataLabels", json!({"fill": "not a colour"})).is_err());

    // Every level survives a save and reopen.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "label-box.xlsx", "base64": b64})).unwrap();
    let c = chart(&s);
    assert_eq!(c.labels.fill, Some(Color::Rgb(0xF2F2F2)), "the chart's box, read back");
    assert_eq!(c.series[0].labels.as_ref().unwrap().fill, Some(Color::Rgb(0xDDEBF7)), "the series' box");
    assert_eq!(c.series[0].point_label(1).and_then(|l| l.fill), Some(Color::Rgb(0xFFF2CC)), "the point's box");
    assert_eq!(c.labels.callout, Some(CalloutShape::RoundRect), "the chart's rounded box, read back");
    assert_eq!(c.series[0].labels.as_ref().unwrap().callout, Some(CalloutShape::Rect), "the series' square box");

    // `"none"` takes a box away at the level asked.
    s.execute("chart.setDataLabels", json!({"fill": "none"})).unwrap();
    assert_eq!(chart(&s).labels.fill, None);
    assert_eq!(chart(&s).series[0].labels.as_ref().unwrap().fill, Some(Color::Rgb(0xDDEBF7)), "a series keeps its own");
}

/// A point's label text may be a cell reference ("value from cells"): the file stores it as
/// `c:tx/c:strRef`, the model keeps the reference, and the save writes the reference back.
#[test]
fn a_label_text_from_a_cell_is_a_reference_not_a_literal() {
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    // A cell to take the text from, then a point label naming it.
    s.execute("cell.set", json!({"cell": "G1", "input": "March"})).unwrap();
    s.execute("chart.setDataLabels", json!({"series": 0, "point": 1, "text": "=G1"})).unwrap();
    let label = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].series[0].point_label(1).cloned();
    assert_eq!(label(&s).and_then(|l| l.text), Some("G1".into()), "the reference is stored as the file spells it");
    // It survives a save and reopen as a reference, not as the literal "=G1".
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "label-cell.xlsx", "base64": b64})).unwrap();
    assert_eq!(label(&s).and_then(|l| l.text), Some("G1".into()), "read back as the reference");
}
#[test]
fn a_combo_charts_secondary_axis_and_category_bounds_are_commands() {
    use cella_model::{AxisCrossing, ChartKind};
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    // A secondary axis only exists when a series is plotted against one.
    assert!(s.execute("chart.setAxis", json!({"axis": "y2", "min": 1})).is_err(), "no secondary axis yet");
    // The command moves one series onto it, changing its kind to a line (Change Chart Type).
    let r = s.execute("chart.setSeriesAxis", json!({"series": 1, "type": "line", "subtype": "markers"})).unwrap();
    assert_eq!(r["series"], json!(1));
    assert_eq!(r["secondary"], json!(true));
    {
        let c = &s.doc().unwrap().wb.active().unwrap().charts[0];
        assert!(c.series[1].secondary);
        assert_eq!(c.series[1].kind, Some(ChartKind::LineMarkers));
        assert!(!c.series[0].secondary, "the other series stays on the primary axis");
        assert_eq!(c.kind, ChartKind::Combo, "a per-series kind makes it a combo chart");
    }
    assert!(s.execute("chart.setSeriesAxis", json!({"series": 9})).is_err(), "no such series");
    assert!(s.execute("chart.setSeriesAxis", json!({"series": 1, "secondary": "yes"})).is_err());
    assert!(s.execute("chart.setSeriesAxis", json!({"series": 1, "type": "stock"})).is_err(), "a stock chart cannot be one series of a combo");
    s.execute("chart.setAxis", json!({"axis": "y2", "min": 0, "max": 50, "majorUnit": 10, "displayUnits": "thousands", "numberFormat": "0.0"}))
        .unwrap();
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    let y2 = c.y2_axis;
    assert_eq!((y2.min, y2.max, y2.major_unit), (Some(0.0), Some(50.0), Some(10.0)));
    assert_eq!(y2.number_format.as_deref(), Some("0.0"));
    assert_eq!(y2.display_units, Some(cella_model::DisplayUnits::Thousands));
    // It is a separate axis: the primary one is untouched.
    assert_eq!(c.y_axis, cella_model::AxisOptions::default());
    s.execute("chart.setAxis", json!({"axis": "secondary", "reversed": true})).unwrap();
    assert!(s.doc().unwrap().wb.active().unwrap().charts[0].y2_axis.reversed);
    s.execute("chart.setAxis", json!({"axis": "y2", "reset": true})).unwrap();
    assert_eq!(s.doc().unwrap().wb.active().unwrap().charts[0].y2_axis, cella_model::AxisOptions::default());

    // A label category axis takes bounds (they crop the categories) and a crossing (it puts the
    // value axis at a category); both are drawn.
    s.execute("chart.setAxis", json!({"axis": "x", "min": 2, "max": 5, "majorUnit": 2, "crosses": 3})).unwrap();
    let x = s.doc().unwrap().wb.active().unwrap().charts[0].x_axis.clone();
    assert_eq!((x.min, x.max, x.major_unit), (Some(2.0), Some(5.0), Some(2.0)));
    assert_eq!(x.crosses, AxisCrossing::At(3.0));
    assert!(s.execute("chart.setAxis", json!({"axis": "x", "min": 5, "max": 2})).is_err(), "min must be less than max");
    assert!(s.execute("chart.setAxis", json!({"axis": "x", "logBase": 10})).is_err(), "a label axis has no log scale");
    assert!(s.execute("chart.setAxis", json!({"axis": "x", "displayUnits": "millions"})).is_err());

    // Both survive a save and reopen, and moving the series back to the primary axis writes a
    // single-axis chart again.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "axes.xlsx", "base64": b64})).unwrap();
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    assert!(c.series[1].secondary, "the series is still on the secondary axis");
    assert_eq!(c.series[1].kind, Some(ChartKind::LineMarkers));
    assert_eq!((c.x_axis.min, c.x_axis.max, c.x_axis.major_unit), (Some(2.0), Some(5.0), Some(2.0)));
    assert_eq!(c.x_axis.crosses, AxisCrossing::At(3.0));
    // Reset before the save: what comes back is Excel's own automatic crossing for a secondary
    // value axis (it keeps the hidden secondary category axis on the right).
    assert_eq!(c.y2_axis, cella_model::AxisOptions { crosses: AxisCrossing::Max, ..cella_model::AxisOptions::default() });
    s.execute("chart.setSeriesAxis", json!({"series": 1, "secondary": false, "type": "column"})).unwrap();
    let c = &s.doc().unwrap().wb.active().unwrap().charts[0];
    assert!(!c.series[1].secondary);
    assert_eq!(c.series[1].kind, Some(ChartKind::ColumnClustered));
    assert!(s.execute("chart.setAxis", json!({"axis": "y2", "min": 1})).is_err(), "no series is on the secondary axis any more");
}

#[test]
fn a_plot_area_fill_is_set_cleared_and_saved() {
    use cella_model::Color;
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    s.execute("chart.set", json!({"plotFill": "#E6F0FA"})).unwrap();
    let want = Some(Color::from_hex("#E6F0FA").unwrap_or_default());
    assert_eq!(chart(&s).plot_fill, want);
    assert_eq!(chart(&s).area_fill, None, "the chart area is untouched");
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "plotfill.xlsx", "base64": b64})).unwrap();
    assert_eq!(chart(&s).plot_fill, want, "the plot fill survives the file");
    s.execute("chart.set", json!({"plotFill": "none"})).unwrap();
    assert!(chart(&s).plot_fill.is_none());
}

#[test]
fn a_chart_area_fill_is_set_cleared_and_saved() {
    use cella_model::Color;
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    s.execute("chart.set", json!({"areaFill": "#EEEEEE"})).unwrap();
    let want = Some(Color::from_hex("#EEEEEE").unwrap_or_default());
    assert_eq!(chart(&s).area_fill, want);
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "fill.xlsx", "base64": b64})).unwrap();
    assert_eq!(chart(&s).area_fill, want, "the fill survives the file");
    s.execute("chart.set", json!({"areaFill": "none"})).unwrap();
    assert!(chart(&s).area_fill.is_none(), "none clears it");
    assert!(s.execute("chart.set", json!({"areaFill": "not a colour"})).is_err());
}

#[test]
fn the_template_commands_ask_for_a_file_when_given_none() {
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    s.ui_requests.clear();
    s.execute("chart.saveTemplate", json!({})).unwrap();
    assert!(
        s.ui_requests.iter().any(|r| matches!(r, crate::UiRequest::Dialog(n, _) if n == "saveChartTemplate")),
        "a menu click asks for where to put the template"
    );
    s.ui_requests.clear();
    s.execute("chart.applyTemplate", json!({})).unwrap();
    assert!(s.ui_requests.iter().any(|r| matches!(r, crate::UiRequest::Dialog(n, _) if n == "openChartTemplate")), "and for which template to apply");
}

#[test]
fn a_point_label_carries_its_own_number_format() {
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    s.execute("chart.setDataLabels", json!({"on": true, "value": true})).unwrap();
    s.execute("chart.setDataLabels", json!({"series": 0, "point": 1, "numberFormat": "0.0%"})).unwrap();
    let label = chart(&s).series[0].point_label(1).cloned().expect("the point's label");
    assert_eq!(label.number_format.as_deref(), Some("0.0%"));
    // It survives a save and reopen, and the series' options are untouched.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "plabel.xlsx", "base64": b64})).unwrap();
    let c = chart(&s);
    assert_eq!(c.series[0].point_label(1).and_then(|l| l.number_format.clone()).as_deref(), Some("0.0%"));
    assert_eq!(c.series[0].labels.as_ref().and_then(|l| l.number_format.clone()), None);
}

#[test]
fn gridlines_carry_their_own_line() {
    use cella_model::{Color, LineDash};
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    s.execute("chart.formatGridlines", json!({"axis": "y", "color": "#FF0000", "width": 2, "dash": "dash"})).unwrap();
    let line = chart(&s).y_major_line.expect("the major set's line");
    assert_eq!(line.color, Some(Color::from_hex("#FF0000").unwrap_or_default()));
    assert_eq!(line.width, Some(2.0));
    assert_eq!(line.dash, Some(LineDash::Dash));
    assert!(chart(&s).y_minor_line.is_none(), "the minor set is untouched");
    // The minor set, and a clear that leaves the rest of the set alone.
    s.execute("chart.formatGridlines", json!({"axis": "y", "minor": true, "color": "#00FF00"})).unwrap();
    assert_eq!(chart(&s).y_minor_line.and_then(|l| l.color), Some(Color::from_hex("#00FF00").unwrap_or_default()));
    // It survives a save and reopen.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "grid.xlsx", "base64": b64})).unwrap();
    let line = chart(&s).y_major_line.expect("still there");
    assert_eq!((line.width, line.dash), (Some(2.0), Some(LineDash::Dash)));
    // A present-and-null key clears that field; clearing them all drops the style.
    s.execute("chart.formatGridlines", json!({"axis": "y", "color": null})).unwrap();
    let line = chart(&s).y_major_line.expect("the width and dash stay");
    assert_eq!(line.color, None);
    s.execute("chart.formatGridlines", json!({"axis": "y", "width": null, "dash": null})).unwrap();
    assert!(chart(&s).y_major_line.is_none());
    assert!(s.execute("chart.formatGridlines", json!({"axis": "y"})).is_err(), "something to change");
    assert!(s.execute("chart.formatGridlines", json!({"axis": "y2", "color": "#000000"})).is_err());
}

#[test]
fn a_minor_unit_is_set_on_a_value_axis_and_on_a_date_axis() {
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    s.execute("chart.setAxis", json!({"axis": "y", "majorUnit": 10, "minorUnit": 2.5})).unwrap();
    assert_eq!(chart(&s).y_axis.minor_unit, Some(2.5));
    assert!(s.execute("chart.setAxis", json!({"axis": "y", "minorUnit": 0})).is_err(), "a minor unit is positive");
    assert!(s.execute("chart.setAxis", json!({"axis": "x", "minorUnit": 1})).is_err(), "a label category axis has no minor unit");
    // A date axis does, in the axis's own unit.
    s.execute("chart.setAxis", json!({"axis": "x", "dateAxis": true})).unwrap();
    s.execute("chart.setAxis", json!({"axis": "x", "majorUnit": 3, "majorTimeUnit": "months", "minorUnit": 1})).unwrap();
    assert_eq!(chart(&s).x_axis.minor_unit, Some(1.0));
    // Both survive a save and reopen.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "minor.xlsx", "base64": b64})).unwrap();
    let c = chart(&s);
    assert_eq!(c.y_axis.minor_unit, Some(2.5), "the value axis");
    assert_eq!(c.x_axis.minor_unit, Some(1.0), "the date axis");
}

#[test]
fn axis_tick_labels_carry_their_own_font() {
    use cella_model::Color;
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    s.execute("chart.setAxis", json!({"axis": "y", "labelFontSize": 12, "labelBold": true, "labelColor": "#780000"})).unwrap();
    s.execute("chart.setAxis", json!({"axis": "x", "labelFontSize": 10})).unwrap();
    let c = chart(&s);
    let yf = c.y_axis.label_font.clone().expect("the value axis' labels have a font");
    assert_eq!((yf.size, yf.bold), (Some(12.0), Some(true)));
    assert_eq!(yf.color, Some(Color::from_hex("#780000").unwrap_or_default()));
    assert_eq!(c.x_axis.label_font.and_then(|f| f.size), Some(10.0));
    // Both survive a save and reopen, and the axis options carry them back through a reset.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "labels.xlsx", "base64": b64})).unwrap();
    let c = chart(&s);
    assert_eq!(c.y_axis.label_font.and_then(|f| f.size), Some(12.0));
    assert_eq!(c.x_axis.label_font.and_then(|f| f.bold), None);
    // Clearing every field drops the font.
    s.execute(
        "chart.setAxis",
        json!({"axis": "x", "labelFontSize": null, "labelBold": null, "labelItalic": null, "labelTypeface": null, "labelColor": null}),
    )
    .unwrap();
    assert!(chart(&s).x_axis.label_font.is_none());
    assert!(chart(&s).y_axis.label_font.is_some(), "the other axis keeps its font");
}

#[test]
fn axis_titles_carry_their_own_fonts() {
    use cella_model::Color;
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    s.execute("chart.set", json!({"xTitle": "Quarter", "xTitleFontSize": 16, "xTitleBold": true, "yTitle": "Revenue", "yTitleColor": "#0000B4"}))
        .unwrap();
    let c = chart(&s);
    let xf = c.x_title_font.clone().expect("the horizontal title has a font");
    assert_eq!((xf.size, xf.bold), (Some(16.0), Some(true)));
    let yf = c.y_title_font.clone().expect("the vertical title has a font");
    assert_eq!(yf.color, Some(Color::from_hex("#0000B4").unwrap_or_default()));
    assert_eq!(c.title_font, None, "the chart title is untouched");
    // Both survive a save and reopen.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "axes.xlsx", "base64": b64})).unwrap();
    let c = chart(&s);
    assert_eq!(c.x_title_font.and_then(|f| f.size), Some(16.0));
    assert_eq!(c.y_title_font.and_then(|f| f.color), Some(Color::from_hex("#0000B4").unwrap_or_default()));
    // A null key clears one field; clearing them all drops the font.
    s.execute("chart.set", json!({"xTitleBold": null})).unwrap();
    assert_eq!(chart(&s).x_title_font.and_then(|f| f.bold), None);
    s.execute("chart.set", json!({"xTitleFontSize": null, "xTitleItalic": null, "xTitleTypeface": null, "xTitleColor": null})).unwrap();
    assert!(chart(&s).x_title_font.is_none());
}

#[test]
fn a_chart_title_carries_its_own_font() {
    use cella_model::Color;
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    s.execute("chart.set", json!({"title": "Revenue", "titleFontSize": 18, "titleBold": true, "titleTypeface": "Georgia", "titleColor": "#C00000"}))
        .unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    let f = chart(&s).title_font.clone().expect("the title has a font");
    assert_eq!(f.size, Some(18.0));
    assert_eq!(f.bold, Some(true));
    assert_eq!(f.typeface.as_deref(), Some("Georgia"));
    assert_eq!(f.color, Some(Color::from_hex("#C00000").unwrap_or_default()));
    // It survives a save and reopen (written into the title's rich paragraph).
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "title.xlsx", "base64": b64})).unwrap();
    let f = chart(&s).title_font.clone().expect("the font is still there");
    assert_eq!((f.size, f.bold), (Some(18.0), Some(true)));
    assert_eq!(f.typeface.as_deref(), Some("Georgia"));
    // A present-but-null key clears that field only; clearing them all drops the font.
    s.execute("chart.set", json!({"titleBold": null})).unwrap();
    let f = chart(&s).title_font.clone().expect("still a font");
    assert_eq!(f.bold, None);
    assert_eq!(f.size, Some(18.0));
    s.execute("chart.set", json!({"titleFontSize": null, "titleItalic": null, "titleTypeface": null, "titleColor": null})).unwrap();
    assert!(chart(&s).title_font.is_none(), "an empty font is no font");
}

#[test]
fn a_chart_template_applies_its_type_and_formatting_not_its_data() {
    use cella_model::{ChartKind, LegendPos};
    // A template: a line chart with no legend, no labels and a fixed value axis.
    let mut src = s();
    chart_data(&mut src);
    src.execute("insert.chart", json!({"type": "line", "range": "A1:E7"})).unwrap();
    src.execute("chart.set", json!({"legend": "none", "dataLabels": false})).unwrap();
    src.execute("chart.setAxis", json!({"axis": "y", "min": 0, "max": 100})).unwrap();
    let saved = src.execute("chart.saveTemplate", json!({"base64": true})).unwrap();
    let b64 = saved["base64"].as_str().unwrap_or_default().to_string();
    assert!(saved["bytes"].as_u64().unwrap_or(0) > 0, "the package has bytes");

    // The target: a column chart with its own title and its own data.
    let mut dst = s();
    chart_data(&mut dst);
    dst.execute("insert.chart", json!({"type": "column", "range": "A1:C7"})).unwrap();
    dst.execute("chart.set", json!({"title": "Mine"})).unwrap();
    let before = dst.doc().unwrap().wb.active().unwrap().charts[0].clone();
    assert_eq!(before.kind, ChartKind::ColumnClustered);
    assert_eq!(before.legend, LegendPos::Bottom);
    assert_eq!(before.series.len(), 2);
    let applied = dst.execute("chart.applyTemplate", json!({"base64": b64})).unwrap();
    assert_eq!(applied["kind"], json!("Line"), "the command says what it applied");
    let after = dst.doc().unwrap().wb.active().unwrap().charts[0].clone();
    // Excel's behaviour, measured: the template's type and formatting apply, the data stays.
    assert_eq!(after.kind, ChartKind::Line, "the template's type applies");
    assert_eq!(after.legend, LegendPos::None, "and its legend setting");
    assert_eq!((after.y_axis.min, after.y_axis.max), (Some(0.0), Some(100.0)), "and its axis options");
    assert!(!after.data_labels, "and its label setting");
    assert_eq!(after.title.as_deref(), Some("Mine"), "the user's title stays");
    assert_eq!(after.series.len(), before.series.len(), "the series stay");
    assert_eq!(after.series[0].values, before.series[0].values, "and their data");
    assert_eq!(after.series[1].categories, before.series[1].categories);

    // Only a chart template applies; an ordinary workbook and an empty call are refused.
    let xlsx = dst.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let bytes = xlsx["base64"].as_str().unwrap_or_default().to_string();
    assert!(dst.execute("chart.applyTemplate", json!({"base64": bytes})).is_err(), "an xlsx is not a chart template");
    // A menu call with no file asks for one rather than failing.
    dst.ui_requests.clear();
    dst.execute("chart.applyTemplate", json!({})).unwrap();
    assert!(dst.ui_requests.iter().any(|r| matches!(r, crate::UiRequest::Dialog(n, _) if n == "openChartTemplate")));
    dst.ui_requests.clear();
    dst.execute("chart.saveTemplate", json!({})).unwrap();
    assert!(dst.ui_requests.iter().any(|r| matches!(r, crate::UiRequest::Dialog(n, _) if n == "saveChartTemplate")));
}

#[test]
fn a_date_axis_is_a_category_axis_and_carries_its_time_units() {
    use cella_model::AxisTimeUnit;
    let mut sess = s();
    chart_data(&mut sess);
    sess.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    let chart = |s: &Session| s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    sess.execute("chart.setAxis", json!({"axis": "x", "dateAxis": true})).unwrap();
    assert!(chart(&sess).x_axis.date, "the category axis counts time now");
    sess.execute("chart.setAxis", json!({"axis": "x", "majorUnit": 2, "majorTimeUnit": "months"})).unwrap();
    let x = chart(&sess).x_axis;
    assert_eq!((x.major_unit, x.major_time_unit), (Some(2.0), AxisTimeUnit::Months));
    // A date axis counts whole days, months or years ...
    assert!(sess.execute("chart.setAxis", json!({"axis": "x", "majorUnit": 0.5})).is_err(), "a date axis counts whole units");
    // ... and belongs to the horizontal axis of a chart whose categories are labels.
    assert!(sess.execute("chart.setAxis", json!({"axis": "y", "dateAxis": true})).is_err(), "a value axis cannot be a date axis");
    assert!(sess.execute("chart.setAxis", json!({"axis": "x", "dateAxis": false, "majorTimeUnit": "years"})).is_err(), "a unit needs a date axis");
    sess.execute("chart.setAxis", json!({"axis": "x", "dateAxis": false})).unwrap();
    let x = chart(&sess).x_axis;
    assert!(!x.date);
    assert_eq!(x.major_time_unit, AxisTimeUnit::Days, "the time units go with the date axis");
    // The axis is written as a date axis and comes back as one through a save.
    sess.execute("chart.setAxis", json!({"axis": "x", "dateAxis": true, "majorUnit": 1, "majorTimeUnit": "months"})).unwrap();
    let r = sess.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    sess.execute("file.open", json!({"name": "dates.xlsx", "base64": b64})).unwrap();
    let x = chart(&sess).x_axis;
    assert!(x.date, "the file says dateAx");
    assert_eq!((x.major_unit, x.major_time_unit), (Some(1.0), AxisTimeUnit::Months));

    // A scatter's X axis plots numbers and a radar's category axis is its spokes: neither is a date axis.
    let mut sc = s();
    chart_data(&mut sc);
    sc.execute("insert.chart", json!({"type": "scatter", "range": "A1:B7"})).unwrap();
    assert!(sc.execute("chart.setAxis", json!({"axis": "x", "dateAxis": true})).is_err(), "a numeric X axis has no dates");
    let mut ra = s();
    chart_data(&mut ra);
    ra.execute("insert.chart", json!({"type": "radar", "range": "A1:B7"})).unwrap();
    assert!(ra.execute("chart.setAxis", json!({"axis": "x", "dateAxis": true})).is_err(), "a radar has no date axis");
}

#[test]
fn chart_options_are_refused_where_they_cannot_be_saved() {
    let mut pie = s();
    chart_data(&mut pie);
    pie.execute("insert.chart", json!({"type": "pie", "range": "A1:B7"})).unwrap();
    assert!(pie.execute("chart.setAxis", json!({"min": 1})).is_err(), "a pie has no axes");
    assert!(pie.execute("chart.setErrorBars", json!({"type": "fixed", "value": 1})).is_err(), "no error bars on a pie");

    // A histogram keeps its options in a chartex part. The options the part has an element for are
    // stored (and patched into the part); the rest are refused with a reason.
    let mut h = s();
    chart_data(&mut h);
    h.execute("insert.chart", json!({"type": "histogram", "range": "A1:B7"})).unwrap();
    h.execute("chart.setAxis", json!({"min": 1, "max": 9, "majorUnit": 2, "reversed": true})).unwrap();
    let c = &h.doc().unwrap().wb.active().unwrap().charts[0];
    assert_eq!((c.y_axis.min, c.y_axis.max, c.y_axis.major_unit), (Some(1.0), Some(9.0), Some(2.0)));
    assert!(c.y_axis.reversed);
    assert!(h.execute("chart.setAxis", json!({"axis": "x", "min": 1})).is_err(), "a chartex category axis has no bounds");
    assert!(h.execute("chart.setAxis", json!({"crosses": "max"})).is_err(), "no crossing point in a chartex part");
    assert!(h.execute("chart.setAxis", json!({"displayUnits": "millions"})).is_err(), "no display units in a chartex part");
    assert!(h.execute("chart.setAxis", json!({"numberFormat": "0"})).is_err(), "no number format in a chartex part");
    h.execute("chart.setDataLabels", json!({"value": true, "categoryName": true, "position": "outsideEnd"})).unwrap();
    let l = h.doc().unwrap().wb.active().unwrap().charts[0].series[0].labels.clone().expect("series labels");
    assert!(l.show_value && l.show_category && !l.hidden);
    assert!(h.execute("chart.setDataLabels", json!({"percentage": true})).is_err(), "a chartex label has no percentage");
    assert!(h.execute("chart.setDataLabels", json!({"separator": " / "})).is_err(), "no separator in a chartex part");
    assert!(h.execute("chart.setDataLabels", json!({"series": 0, "point": 0, "text": "x"})).is_err(), "a chartex point label has no text");
    // A chartex point keeps its own fill and outline; only its markers have no element.
    h.execute("chart.formatPoint", json!({"series": 0, "point": 1, "fill": "FF0000", "line": "00B050"})).unwrap();
    let p = h.doc().unwrap().wb.active().unwrap().charts[0].series[0].point(1).copied().expect("point format");
    assert_eq!((p.fill, p.line), (Some(cella_model::Color::Rgb(0xFF0000)), Some(cella_model::Color::Rgb(0x00B050))));
    assert!(h.execute("chart.formatPoint", json!({"series": 0, "point": 1, "marker": "FF0000"})).is_err(), "no markers on chartex points");
    // A treemap has no value axis at all.
    let mut t = s();
    chart_data(&mut t);
    t.execute("insert.chart", json!({"type": "treemap", "range": "A1:B7"})).unwrap();
    assert!(t.execute("chart.setAxis", json!({"min": 1})).is_err(), "a treemap has no axes");
}

#[test]
fn a_chartex_axis_and_label_option_survive_a_save() {
    let mut h = s();
    chart_data(&mut h);
    h.execute("insert.chart", json!({"type": "histogram", "range": "A1:B7"})).unwrap();
    h.execute("chart.setAxis", json!({"axis": "y", "min": 2, "max": 18, "majorUnit": 4})).unwrap();
    h.execute("chart.setDataLabels", json!({"value": true, "categoryName": true, "position": "outsideEnd"})).unwrap();
    let r = h.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    h.execute("file.open", json!({"name": "histogram.xlsx", "base64": b64})).unwrap();
    let c = h.doc().unwrap().wb.active().unwrap().charts[0].clone();
    assert_eq!(c.kind, cella_model::ChartKind::Histogram);
    assert_eq!((c.y_axis.min, c.y_axis.max, c.y_axis.major_unit), (Some(2.0), Some(18.0), Some(4.0)));
    assert!(c.data_labels);
    let l = c.series[0].labels.as_ref().expect("the series labels came back");
    assert!(l.show_value && l.show_category && l.position == cella_model::LabelPosition::OutsideEnd);
}

#[test]
fn a_chartex_point_and_point_label_survive_a_save() {
    use cella_model::{Color, LabelFont};
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "waterfall", "range": "A1:B7"})).unwrap();
    // The series' labels take a size, one point its own fill and outline, another its own weight and
    // colour, and a third has its label switched off.
    s.execute("chart.setDataLabels", json!({"series": 0, "value": true, "fontSize": 9})).unwrap();
    s.execute("chart.formatPoint", json!({"series": 0, "point": 1, "fill": "FF0000", "line": "0070C0"})).unwrap();
    s.execute("chart.setDataLabels", json!({"series": 0, "point": 2, "bold": true, "color": "C00000"})).unwrap();
    s.execute("chart.setDataLabels", json!({"deletePoint": 3})).unwrap();
    // A chartex part keeps one position for the whole series, not one per point, and no chartex
    // kind draws markers.
    assert!(s.execute("chart.setDataLabels", json!({"series": 0, "point": 1, "position": "top"})).is_err());
    assert!(s.execute("chart.formatPoint", json!({"series": 0, "point": 1, "markerSize": 6})).is_err(), "no markers");
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    assert_eq!(c.series[0].labels.as_ref().and_then(|l| l.font.clone()), Some(LabelFont { size: Some(9.0), ..LabelFont::default() }));
    assert_eq!(c.series[0].point(1).map(|p| (p.fill, p.line)), Some((Some(Color::Rgb(0xFF0000)), Some(Color::Rgb(0x0070C0)))));
    assert_eq!(
        c.series[0].point_label(2).and_then(|l| l.font.clone()),
        Some(LabelFont { bold: Some(true), color: Some(Color::Rgb(0xC00000)), ..LabelFont::default() })
    );
    assert!(c.series[0].point(3).is_some_and(|p| p.no_label));
    // They are patched into the chartex part and read back.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "waterfall.xlsx", "base64": b64})).unwrap();
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    assert_eq!(c.kind, cella_model::ChartKind::Waterfall);
    assert_eq!(c.series[0].labels.as_ref().and_then(|l| l.font.clone()), Some(LabelFont { size: Some(9.0), ..LabelFont::default() }));
    assert!(c.series[0].labels.as_ref().is_some_and(|l| l.show_value));
    assert_eq!(c.series[0].point(1).map(|p| (p.fill, p.line)), Some((Some(Color::Rgb(0xFF0000)), Some(Color::Rgb(0x0070C0)))));
    assert_eq!(
        c.series[0].point_label(2).and_then(|l| l.font.clone()),
        Some(LabelFont { bold: Some(true), color: Some(Color::Rgb(0xC00000)), ..LabelFont::default() })
    );
    assert!(c.series[0].point(3).is_some_and(|p| p.no_label), "the point whose label is off stays off: {:?}", c.series[0].points);
    // A second save is stable: nothing drifts through the part.
    let again = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    assert_eq!(again["base64"], json!(b64));
}

#[test]
fn a_point_label_is_set_for_exactly_one_point() {
    use cella_model::{LabelPosition, PointLabel};
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "column", "range": "A1:E7"})).unwrap();
    // A text and a position for one point of one series.
    s.execute("chart.setDataLabels", json!({"series": 1, "point": 2, "text": "Data!$C$3", "position": "top"})).unwrap();
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    assert!(c.data_labels, "labelling a point turns labels on");
    assert_eq!(c.series[1].point_labels.len(), 1);
    assert_eq!(
        c.series[1].point_labels[0],
        PointLabel { index: 2, text: Some("Data!$C$3".into()), position: LabelPosition::Top, ..PointLabel::default() }
    );
    for (i, se) in c.series.iter().enumerate() {
        if i != 1 {
            assert!(se.point_labels.is_empty(), "series {i} got a point label");
        }
    }
    // Show flags are per point too, and the point's deletion is cleared.
    assert!(s.execute("chart.setDataLabels", json!({"series": 0, "point": 0, "deletePoint": 0})).is_err());
    s.execute("chart.setDataLabels", json!({"deletePoint": 0})).unwrap();
    s.execute("chart.setDataLabels", json!({"series": 0, "point": 0, "value": true})).unwrap();
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    let p = c.series[0].point(0).copied().expect("point format");
    assert!(!p.no_label, "labelling the point shows its label again");
    assert_eq!(c.series[0].point_label(0).and_then(|l| l.show_value), Some(true));
    // The label is stored in the file and read back with the same text and position.
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "pointlabels.xlsx", "base64": b64})).unwrap();
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    let l = c.series[1].point_labels[0].clone();
    assert_eq!((l.index, l.text.as_deref(), l.position), (2, Some("Data!$C$3"), LabelPosition::Top));
    // A point needs a series, and a point label has no legend key or separator — but it has a
    // number format of its own.
    assert!(s.execute("chart.setDataLabels", json!({"point": 0, "text": "x"})).is_err());
    assert!(s.execute("chart.setDataLabels", json!({"series": 0, "point": 0, "legendKey": true})).is_err());
    assert!(s.execute("chart.setDataLabels", json!({"series": 0, "point": 0, "separator": " / "})).is_err());
    s.execute("chart.setDataLabels", json!({"series": 0, "point": 0, "numberFormat": "0.0"})).unwrap();
    assert_eq!(
        s.doc().unwrap().wb.active().unwrap().charts[0].series[0].point_label(0).and_then(|l| l.number_format.clone()).as_deref(),
        Some("0.0")
    );
    assert!(s.execute("chart.setDataLabels", json!({"text": "x"})).is_err(), "`text` needs `point`");
    // `on: false` on a point hides just that label.
    s.execute("chart.setDataLabels", json!({"series": 1, "point": 1, "on": false})).unwrap();
    assert!(s.doc().unwrap().wb.active().unwrap().charts[0].series[1].point(1).is_some_and(|p| p.no_label));
    assert!(s.doc().unwrap().wb.active().unwrap().charts[0].series[1].point_labels.iter().all(|l| l.index != 1));
}

#[test]
fn labels_on_one_series_only_survive_a_save() {
    let mut s = s();
    chart_data(&mut s);
    s.execute("insert.chart", json!({"type": "line", "range": "A1:E7"})).unwrap();
    s.execute("chart.setDataLabels", json!({"on": false})).unwrap();
    s.execute("chart.setDataLabels", json!({"series": 1, "value": true})).unwrap();
    let r = s.execute("file.saveBytes", json!({"format": "xlsx"})).unwrap();
    let b64 = r["base64"].as_str().unwrap().to_string();
    s.execute("file.open", json!({"name": "labels.xlsx", "base64": b64})).unwrap();
    let c = s.doc().unwrap().wb.active().unwrap().charts[0].clone();
    assert!(c.data_labels);
    assert!(c.series[1].labels.as_ref().is_some_and(|l| l.show_value && !l.hidden));
    for (i, se) in c.series.iter().enumerate() {
        if i != 1 {
            assert!(se.labels.as_ref().is_some_and(|l| l.hidden), "series {i} should show no labels: {:?}", se.labels);
        }
    }
}

/// Every non-empty display text on a sheet's used range, for "what does the report show" checks.
fn sheet_texts(s: &Session, name: &str) -> Vec<String> {
    let d = s.doc().unwrap();
    let Some(si) = d.wb.sheet_index(name) else { return vec![] };
    let Some(sh) = d.wb.sheet(si) else { return vec![] };
    let Some(r) = sh.used_range() else { return vec![] };
    let mut out = vec![];
    for row in r.start.row..=r.end.row {
        for col in r.start.col..=r.end.col {
            let t = crate::display::cell_text(&d.wb, sh, CellRef::new(row, col));
            if !t.is_empty() {
                out.push(t);
            }
        }
    }
    out
}

/// Data on Sheet1, a PivotTable on a "Report" sheet (rows Region, values Amount) with the active
/// cell inside it, so Insert ▸ Slicer binds to the report.
fn pivot_session() -> Session {
    let mut s = s();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [
            ["Region", "Amount", "Date"],
            ["East", 10, 45658],
            ["West", 20, 45700],
            ["East", 30, 45750],
            ["North", 40, 45800],
        ]}),
    )
    .unwrap();
    // Date-format the timeline column so the source knows it holds dates, as a real sheet would.
    s.execute("home.numberFormat", json!({"range": "C2:C5", "format": "yyyy-mm-dd"})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Report"})).unwrap();
    s.execute(
        "insert.pivotTable",
        json!({"source": "Sheet1!A1:C5", "destination": "Report!A1", "name": "P1", "rows": ["Region"], "values": ["Amount"]}),
    )
    .unwrap();
    s
}

#[test]
fn pivot_slicer_selection_filters_the_report_and_survives_undo_save_and_reopen() {
    let mut s = pivot_session();
    // The active cell is in the report: Insert ▸ Slicer binds to it, with the report's first field.
    let r = s.execute("insert.slicer", json!({})).unwrap();
    let slicer = r["slicer"].as_u64().unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
        assert_eq!(sh.pivot_slicers.len(), 1);
        let sl = &sh.pivot_slicers[0];
        assert_eq!((sl.name.as_str(), sl.field.as_str(), sl.caption.as_str()), ("Region", "Region", "Region"));
        assert_eq!(sl.items.iter().map(|i| i.label()).collect::<Vec<_>>(), ["East", "West", "North"]);
        assert!(sl.all_selected());
    }
    // Selecting East filters the report: West and North are gone from its cells.
    let r = s.execute("slicer.setSelection", json!({"slicer": slicer, "selected": ["East"]})).unwrap();
    assert_eq!(r["pivots"], 1, "{r}");
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "East"), "{shown:?}");
    assert!(!shown.iter().any(|t| t == "West" || t == "North"), "{shown:?}");
    // One undo step brings the rows back with the tiles.
    s.execute("edit.undo", json!({})).unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "West") && shown.iter().any(|t| t == "North"), "{shown:?}");
    {
        let d = s.doc().unwrap();
        let sl = &d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap().pivot_slicers[0];
        assert!(sl.all_selected(), "undo restores the tile selection too");
    }
    // Applying it again and reopening the file keeps the tiles and the filter.
    s.execute("slicer.setSelection", json!({"slicer": "Region", "selected": ["East"]})).unwrap();
    reopen(&mut s);
    let shown = sheet_texts(&s, "Report");
    assert!(!shown.iter().any(|t| t == "West" || t == "North"), "the saved report is filtered: {shown:?}");
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
        let sl = &sh.pivot_slicers[0];
        assert_eq!(sl.selected_labels(), Some(vec!["East".into()]), "the tile selection is saved");
        assert_eq!(sl.items.iter().map(|i| i.label()).collect::<Vec<_>>(), ["East", "West", "North"]);
        assert!(sh.pivots[0].filters.iter().any(|f| f.source_col == "Region" && f.selected.as_deref() == Some(&["East".to_string()][..])));
    }
    // A refresh after reopening keeps the filter (it lives in the report, not only in its cells).
    s.execute("pivot.refresh", json!({"pivot": "P1"})).unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(!shown.iter().any(|t| t == "West" || t == "North"), "refresh keeps the slicer filter: {shown:?}");
    // All tiles back: the filter goes away.
    s.execute("slicer.setSelection", json!({"slicer": "Region", "selected": null})).unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "West") && shown.iter().any(|t| t == "North"), "{shown:?}");
    // A label that is not a tile is an error, not a silent empty selection.
    let e = s.execute("slicer.setSelection", json!({"slicer": "Region", "selected": ["Nowhere"]})).unwrap_err();
    assert!(e.to_string().contains("Nowhere"), "{e}");
}

/// Data on Sheet1; a PivotTable on "Report" at A3 with rows Region, columns Month, and both
/// measures in Values.
fn pivot_months_session() -> Session {
    let mut s = s();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [
            ["Region", "Month", "Sales", "Cost"],
            ["East", "Jan", 100.0, 40.0],
            ["East", "Feb", 150.0, 50.0],
            ["West", "Jan", 200.0, 70.0],
            ["West", "Feb", 250.0, 80.0],
        ]}),
    )
    .unwrap();
    s.execute("home.insertSheet", json!({"name": "Report"})).unwrap();
    s.execute(
        "insert.pivotTable",
        json!({"source": "Sheet1!A1:D5", "destination": "Report!A3", "name": "P1",
               "rows": ["Region"], "columns": ["Month"], "values": ["Sales", "Cost"]}),
    )
    .unwrap();
    s
}

/// Enters `formula` on Sheet1 and returns what it evaluated to.
fn gpd(s: &mut Session, formula: &str) -> Value {
    s.execute("cell.set", json!({"sheet": "Sheet1", "cell": "A20", "input": formula})).unwrap();
    let d = s.doc().unwrap();
    d.wb.sheet(d.wb.sheet_index("Sheet1").unwrap()).unwrap().value(CellRef::parse("A20").unwrap())
}

#[test]
fn getpivotdata_reads_the_cell_the_field_items_name() {
    let mut s = pivot_months_session();
    let ref_to = "Report!$A$3";
    // A pair per axis: the value caption, or the source column when only one field comes from it.
    assert_eq!(gpd(&mut s, &format!(r#"=GETPIVOTDATA("Sum of Sales", {ref_to}, "Region", "East", "Month", "Jan")"#)), Value::Number(100.0));
    assert_eq!(gpd(&mut s, &format!(r#"=GETPIVOTDATA("Sales", {ref_to}, "Region", "West", "Month", "Feb")"#)), Value::Number(250.0));
    assert_eq!(gpd(&mut s, &format!(r#"=GETPIVOTDATA("Sum of Cost", {ref_to}, "Region", "East", "Month", "Feb")"#)), Value::Number(50.0));
    // Item and field names are case-insensitive, as the report merges them.
    assert_eq!(gpd(&mut s, &format!(r#"=GETPIVOTDATA("sum of sales", {ref_to}, "region", "east", "month", "jan")"#)), Value::Number(100.0));
    // No pairs is the grand total; "Grand Total" names a total on either axis.
    assert_eq!(gpd(&mut s, &format!(r#"=GETPIVOTDATA("Sum of Sales", {ref_to})"#)), Value::Number(700.0));
    assert_eq!(gpd(&mut s, &format!(r#"=GETPIVOTDATA("Sum of Sales", {ref_to}, "Region", "East", "Month", "Grand Total")"#)), Value::Number(250.0));
    assert_eq!(gpd(&mut s, &format!(r#"=GETPIVOTDATA("Sum of Sales", {ref_to}, "Region", "Grand Total", "Month", "Jan")"#)), Value::Number(300.0));
    // Any cell of the report names it, not only its corner.
    let inside = gpd(&mut s, r#"=GETPIVOTDATA("Sum of Cost", Report!$D$6)"#);
    assert_eq!(inside, Value::Number(240.0), "the grand total of Cost");
}

#[test]
fn getpivotdata_refuses_a_lookup_that_names_no_single_cell() {
    use cella_core::CellError;
    let mut s = pivot_months_session();
    let r = "Report!$A$3";
    let err = |s: &mut Session, f: String| gpd(s, &f);
    // Unknown item, unknown field, unknown data field.
    assert_eq!(err(&mut s, format!(r#"=GETPIVOTDATA("Sum of Sales", {r}, "Region", "Nowhere", "Month", "Jan")"#)), Value::Error(CellError::Ref));
    assert_eq!(err(&mut s, format!(r#"=GETPIVOTDATA("Sum of Sales", {r}, "Nope", "East")"#)), Value::Error(CellError::Ref));
    assert_eq!(err(&mut s, format!(r#"=GETPIVOTDATA("Sum of Profit", {r}, "Region", "East")"#)), Value::Error(CellError::Ref));
    // Only one pair on a two-axis report leaves several cells.
    assert_eq!(err(&mut s, format!(r#"=GETPIVOTDATA("Sum of Sales", {r}, "Region", "East")"#)), Value::Error(CellError::Ref));
    // A reference outside every report, text where a reference is required, an odd pair.
    assert_eq!(err(&mut s, r#"=GETPIVOTDATA("Sum of Sales", Sheet1!$A$1)"#.into()), Value::Error(CellError::Ref));
    assert_eq!(err(&mut s, format!(r#"=GETPIVOTDATA("Sum of Sales", "{r}")"#)), Value::Error(CellError::Ref));
    assert_eq!(err(&mut s, format!(r#"=GETPIVOTDATA("Sum of Sales", {r}, "Region")"#)), Value::Error(CellError::Value));
}

#[test]
fn getpivotdata_follows_a_refresh_every_layout_and_a_reopen() {
    let mut s = pivot_months_session();
    let r = "Report!$A$3";
    let sales = |s: &mut Session| gpd(s, &format!(r#"=GETPIVOTDATA("Sum of Sales", {r}, "Region", "West", "Month", "Feb")"#));
    let cost = |s: &mut Session| gpd(s, &format!(r#"=GETPIVOTDATA("Sum of Cost", {r}, "Region", "West", "Month", "Feb")"#));
    assert_eq!(sales(&mut s), Value::Number(250.0));
    // Editing the source and refreshing recalculates the formula from the rewritten report.
    s.execute("cell.set", json!({"sheet": "Sheet1", "cell": "C5", "input": "500"})).unwrap();
    s.execute("pivot.refresh", json!({"pivot": "P1"})).unwrap();
    assert_eq!(sales(&mut s), Value::Number(500.0));
    // The lookup reads the labels, so a layout change does not move it.
    for layout in ["outline", "tabular", "compact"] {
        s.execute("pivot.layout", json!({"pivot": "P1", "layout": layout})).unwrap();
        assert_eq!(sales(&mut s), Value::Number(500.0), "{layout}");
    }
    // Σ Values in Rows shifts the row levels; the value field is named on the line.
    s.execute("pivot.moveField", json!({"pivot": "P1", "field": "Σ Values", "from": "columns", "to": "rows", "position": 0})).unwrap();
    assert_eq!(sales(&mut s), Value::Number(500.0), "values on rows");
    assert_eq!(cost(&mut s), Value::Number(80.0), "values on rows");
    s.execute("pivot.moveField", json!({"pivot": "P1", "field": "Σ Values", "from": "rows", "to": "columns"})).unwrap();
    assert_eq!(sales(&mut s), Value::Number(500.0));
    // A saved file keeps the report cells and the range that holds them.
    reopen(&mut s);
    assert_eq!(sales(&mut s), Value::Number(500.0), "after reopening");
}

#[test]
fn getpivotdata_matches_a_number_item_and_a_page_filter_by_what_the_report_shows() {
    use cella_core::CellError;
    let mut s = s();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [
            ["Year", "Region", "Sales"],
            [2024, "East", 10.0],
            [2025, "East", 20.0],
            [2024, "West", 30.0],
        ]}),
    )
    .unwrap();
    s.execute("home.insertSheet", json!({"name": "Report"})).unwrap();
    s.execute(
        "insert.pivotTable",
        json!({"source": "Sheet1!A1:C4", "destination": "Report!A3", "name": "P1",
               "rows": ["Year"], "filters": ["Region"], "values": ["Sales"]}),
    )
    .unwrap();
    let r = "Report!$A$3";
    // A numeric item matches by value (items are labels only when grouped).
    assert_eq!(gpd(&mut s, &format!(r#"=GETPIVOTDATA("Sum of Sales", {r}, "Year", "2024")"#)), Value::Number(40.0));
    // The page filter shows (All) until an item is chosen.
    assert_eq!(gpd(&mut s, &format!(r#"=GETPIVOTDATA("Sum of Sales", {r}, "Year", "2025", "Region", "(All)")"#)), Value::Number(20.0));
    assert_eq!(gpd(&mut s, &format!(r#"=GETPIVOTDATA("Sum of Sales", {r}, "Year", "2024", "Region", "East")"#)), Value::Error(CellError::Ref));
    // Selecting one item filters the body: that item names it, (All) no longer does.
    s.execute("pivot.filter", json!({"pivot": "P1", "field": "Region", "selected": ["East"]})).unwrap();
    assert_eq!(gpd(&mut s, &format!(r#"=GETPIVOTDATA("Sum of Sales", {r}, "Year", "2024", "Region", "East")"#)), Value::Number(10.0));
    assert_eq!(gpd(&mut s, &format!(r#"=GETPIVOTDATA("Sum of Sales", {r}, "Year", "2024", "Region", "(All)")"#)), Value::Error(CellError::Ref));
}

#[test]
fn getpivotdata_walks_nested_row_items_in_every_layout() {
    use cella_core::CellError;
    let mut s = s();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [
            ["Region", "Month", "Sales"],
            ["East", "Jan", 100.0],
            ["East", "Feb", 150.0],
            ["West", "Jan", 200.0],
            ["West", "Feb", 250.0],
        ]}),
    )
    .unwrap();
    s.execute("home.insertSheet", json!({"name": "Report"})).unwrap();
    s.execute(
        "insert.pivotTable",
        json!({"source": "Sheet1!A1:C5", "destination": "Report!A3", "name": "P1",
               "rows": ["Region", "Month"], "values": ["Sales"]}),
    )
    .unwrap();
    let r = "Report!$A$3";
    let leaf = |s: &mut Session, region: &str| gpd(s, &format!(r#"=GETPIVOTDATA("Sum of Sales", {r}, "Region", "{region}", "Month", "Jan")"#));
    let parent = |s: &mut Session| gpd(s, &format!(r#"=GETPIVOTDATA("Sum of Sales", {r}, "Region", "West")"#));
    // Compact writes one label column with the depth in the indent; outline and tabular give each
    // level its own column. The lookup has to read the same path either way.
    for layout in ["compact", "outline", "tabular"] {
        s.execute("pivot.layout", json!({"pivot": "P1", "layout": layout})).unwrap();
        assert_eq!(leaf(&mut s, "East"), Value::Number(100.0), "{layout}");
        assert_eq!(leaf(&mut s, "West"), Value::Number(200.0), "{layout}");
        // The parent's own row holds its subtotal (subtotals on top).
        assert_eq!(parent(&mut s), Value::Number(450.0), "{layout}");
        // Turned off, the parent row holds no figure and its items do not name one cell.
        s.execute("pivot.layout", json!({"pivot": "P1", "subtotals": "none"})).unwrap();
        assert_eq!(leaf(&mut s, "West"), Value::Number(200.0), "{layout}, no subtotals");
        assert_eq!(parent(&mut s), Value::Error(CellError::Ref), "{layout}, no subtotals");
        s.execute("pivot.layout", json!({"pivot": "P1", "subtotals": "top"})).unwrap();
    }
}

#[test]
fn pivot_number_grouping_buckets_values_and_round_trips() {
    let mut s = s();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [
            ["Item", "Amount"],
            ["a", 5.0],
            ["b", 15.0],
            ["c", 25.0],
            ["d", 99.0],
            ["e", 105.0],
            ["f", -3.0],
        ]}),
    )
    .unwrap();
    s.execute("home.insertSheet", json!({"name": "Report"})).unwrap();
    s.execute(
        "insert.pivotTable",
        json!({"source": "Sheet1!A1:B7", "destination": "Report!A3", "name": "P1",
               "rows": ["Amount"], "values": ["Amount"]}),
    )
    .unwrap();
    s.execute("pivot.group", json!({"pivot": "P1", "field": "Amount", "start": 0, "end": 100, "interval": 10})).unwrap();
    let check = |s: &Session| {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
        let at = |a: &str| sh.value(CellRef::parse(a).unwrap());
        // Items are sorted by their bucket, so `<0` comes first and `>100` before the total.
        assert_eq!(at("A4"), Value::text("<0"), "the item below the range");
        assert_eq!(at("B4"), Value::Number(-3.0));
        assert_eq!(at("A5"), Value::text("0-9"));
        assert_eq!(at("B5"), Value::Number(5.0));
        assert_eq!(at("A6"), Value::text("10-19"));
        assert_eq!(at("A8"), Value::text("90-99"));
        assert_eq!(at("B8"), Value::Number(99.0));
        assert_eq!(at("A9"), Value::text(">100"), "the item above the range");
        assert_eq!(at("B9"), Value::Number(105.0));
        assert_eq!(at("A10"), Value::text("Grand Total"));
        assert_eq!(at("B10"), Value::Number(246.0));
        let pt = &sh.pivots[0];
        assert_eq!(pt.rows[0].number_group, Some(cella_model::PivotNumberGroup { start: 0.0, end: 100.0, interval: 10.0 }));
        assert_eq!(pt.rows[0].date_group, cella_model::PivotDateGroup::None);
    };
    check(&s);
    // The grouping is a model property: it survives a save and a reopen, and a refresh rebuilt
    // from the reopened cache labels the buckets the same way.
    reopen(&mut s);
    check(&s);
    s.execute("pivot.refresh", json!({"pivot": "P1"})).unwrap();
    check(&s);
    // `pivot.fields` reports it, and a date grouping on the same field replaces it.
    let f = s.execute("pivot.fields", json!({"pivot": "P1"})).unwrap();
    assert_eq!(f["rows"][0]["numberGroup"]["interval"], json!(10.0), "{f}");
    s.execute("pivot.group", json!({"pivot": "P1", "field": "Amount", "by": "none"})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
        assert!(sh.pivots[0].rows[0].number_group.is_none());
    }
}

#[test]
fn pivot_number_grouping_clamps_to_the_data_extent_as_excel_does() {
    // Excel anchors a number group at the field's smallest value and re-anchors it there on a
    // refresh, so a wider range only creates groups Excel drops. `pivot.group` clamps and says so.
    let mut s = pivot_months_session();
    s.execute("pivot.addField", json!({"pivot": "P1", "field": "Sales", "area": "rows"})).unwrap();
    // Sales runs 100..250: asking for 0..1000 by 50 clamps to 100..250, buckets 100-149, 150-199,
    // 200-249 (250 is the next boundary), plus the tails.
    let r = s.execute("pivot.group", json!({"pivot": "P1", "field": "Sales", "start": 0, "end": 1000, "interval": 50})).unwrap();
    assert_eq!(r["clamped"], json!(true), "{r}");
    assert_eq!(r["numberGroup"], json!({"start": 100.0, "end": 250.0, "interval": 50.0}), "{r}");
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
        assert_eq!(
            sh.pivots[0].rows.iter().find(|f| f.source_col == "Sales").and_then(|f| f.number_group),
            Some(cella_model::PivotNumberGroup { start: 100.0, end: 250.0, interval: 50.0 })
        );
    }
    // Asking inside the extent is not clamped.
    let r = s.execute("pivot.group", json!({"pivot": "P1", "field": "Sales", "start": 120, "end": 240, "interval": 40})).unwrap();
    assert_eq!(r["clamped"], json!(false), "{r}");
    // A range that misses the data entirely is refused.
    let e = s.execute("pivot.group", json!({"pivot": "P1", "field": "Sales", "start": 1000, "end": 2000, "interval": 100})).unwrap_err().to_string();
    assert!(e.contains("does not include"), "{e}");
}

#[test]
fn pivot_number_grouping_refuses_bounds_it_cannot_lay_out() {
    let mut s = pivot_months_session();
    // A value field is not on an axis: move it to Rows so it can be grouped.
    s.execute("pivot.addField", json!({"pivot": "P1", "field": "Sales", "area": "rows"})).unwrap();
    let e = |s: &mut Session, p: serde_json::Value| s.execute("pivot.group", p).unwrap_err().to_string();
    assert!(e(&mut s, json!({"pivot": "P1", "field": "Sales", "start": 0, "end": 10, "interval": 0})).contains("interval"));
    assert!(e(&mut s, json!({"pivot": "P1", "field": "Sales", "start": 10, "end": 0, "interval": 1})).contains("range"));
    assert!(e(&mut s, json!({"pivot": "P1", "field": "Sales", "start": 100, "end": 250, "interval": 0.0001})).contains("range"));
    assert!(e(&mut s, json!({"pivot": "P1", "field": "Sales", "start": 120, "end": 240})).contains("interval"));
    // A date grouping and a numeric range are different requests.
    assert!(e(&mut s, json!({"pivot": "P1", "field": "Sales", "by": "months", "start": 0, "end": 10, "interval": 5})).contains("either"));
    // A text field cannot be grouped by number.
    assert!(e(&mut s, json!({"pivot": "P1", "field": "Region", "start": 0, "end": 10, "interval": 5})).contains("group"));
}

#[test]
fn pivot_label_filter_keeps_matching_items_and_clears() {
    let mut s = pivot_months_session();
    let r = s.execute("pivot.filterByLabel", json!({"pivot": "P1", "field": "Region", "op": "beginsWith", "value": "E"})).unwrap();
    assert_eq!(r["items"], 1, "{r}");
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "East"), "{shown:?}");
    assert!(!shown.iter().any(|t| t == "West"), "the filter hides West: {shown:?}");
    // The rule and the item set it produced are both reported.
    let f = s.execute("pivot.fields", json!({"pivot": "P1"})).unwrap();
    assert_eq!(f["labelFilters"][0]["field"], "Region");
    assert_eq!(f["labelFilters"][0]["op"], "beginsWith");
    // The file stores the hidden items, so a reopen shows the same report.
    reopen(&mut s);
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "East") && !shown.iter().any(|t| t == "West"), "{shown:?}");
    // An item selection replaces the rule on that field.
    s.execute("pivot.filter", json!({"pivot": "P1", "field": "Region", "selected": null})).unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "West"), "{shown:?}");
    let f = s.execute("pivot.fields", json!({"pivot": "P1"})).unwrap();
    assert_eq!(f["labelFilters"], json!([]), "the rule is gone with the selection");
    // `between` needs its second bound, and the field must be on an axis.
    assert!(s.execute("pivot.filterByLabel", json!({"pivot": "P1", "field": "Region", "op": "between", "value": "A"})).is_err());
    s.execute("pivot.addField", json!({"pivot": "P1", "field": "Region", "area": "filters"})).unwrap();
    let e = s.execute("pivot.filterByLabel", json!({"pivot": "P1", "field": "Region", "op": "equals", "value": "East"})).unwrap_err().to_string();
    assert!(e.contains("rows or columns"), "{e}");
}

#[test]
fn pivot_value_filter_keeps_items_by_their_aggregate() {
    let mut s = pivot_months_session();
    // East: 100 + 150 = 250, West: 200 + 250 = 450, across the month columns.
    let r =
        s.execute("pivot.filterByValue", json!({"pivot": "P1", "field": "Region", "measure": "Sales", "op": "greaterThan", "value": 300})).unwrap();
    assert_eq!(r["items"], 1, "{r}");
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "West") && !shown.iter().any(|t| t == "East"), "{shown:?}");
    let f = s.execute("pivot.fields", json!({"pivot": "P1"})).unwrap();
    assert_eq!(f["valueFilters"][0]["measure"], "Sales");
    assert_eq!(f["valueFilters"][0]["op"], "greaterThan");
    // The file records the items it kept (`item/@h`), so the report survives a reopen.
    reopen(&mut s);
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "West") && !shown.iter().any(|t| t == "East"), "{shown:?}");
    // A bounded range picks the other item; a caption names the measure too.
    s.execute(
        "pivot.filterByValue",
        json!({"pivot": "P1", "field": "Region", "measure": "Sum of Sales", "op": "between", "value": 200, "value2": 300}),
    )
    .unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "East") && !shown.iter().any(|t| t == "West"), "{shown:?}");
    // A calculated-field measure is refused by name; so is an unknown one.
    s.execute("pivot.calculatedField", json!({"pivot": "P1", "name": "Margin", "formula": "=Sales*0.1"})).unwrap();
    let e = s
        .execute("pivot.filterByValue", json!({"pivot": "P1", "field": "Region", "measure": "Margin", "op": "greaterThan", "value": 1}))
        .unwrap_err()
        .to_string();
    assert!(e.contains("calculated"), "{e}");
    let e = s
        .execute("pivot.filterByValue", json!({"pivot": "P1", "field": "Region", "measure": "Nope", "op": "greaterThan", "value": 1}))
        .unwrap_err()
        .to_string();
    assert!(e.contains("Nope"), "{e}");
    // Clearing restores every item.
    s.execute("pivot.filterByValue", json!({"pivot": "P1", "field": "Region", "clear": true})).unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "East") && shown.iter().any(|t| t == "West"), "{shown:?}");
}

#[test]
fn every_label_of_a_pivot_slicer_comes_from_the_selected_tiles() {
    // Nothing selected is a filter that hides every row (Excel's "clear all buttons"), not "no
    // filter". `slicer.clear` selects everything again.
    let mut s = pivot_session();
    s.execute("insert.slicer", json!({"field": "Region"})).unwrap();
    s.execute("slicer.setSelection", json!({"slicer": "Region", "selected": []})).unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(!shown.iter().any(|t| t == "East" || t == "West" || t == "North"), "{shown:?}");
    s.execute("slicer.clear", json!({"slicer": "Region"})).unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "East") && shown.iter().any(|t| t == "West"), "{shown:?}");
    // `slicer.toggle` drives the same filter: one tile on, then the only tile off clears it.
    s.execute("slicer.toggle", json!({"slicer": "Region", "value": "West"})).unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "West") && !shown.iter().any(|t| t == "East"), "{shown:?}");
    s.execute("slicer.toggle", json!({"slicer": "Region", "value": "West"})).unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "East") && shown.iter().any(|t| t == "North"), "{shown:?}");
}

#[test]
fn filtering_the_report_updates_its_slicer_tiles() {
    let mut s = pivot_session();
    s.execute("insert.slicer", json!({"field": "Region"})).unwrap();
    let tiles = |s: &Session| {
        let d = s.doc().unwrap();
        d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap().pivot_slicers[0].selected_labels()
    };

    // A filter set from the PivotTable itself is the field's item selection, so the tiles follow
    // it (the labels are compared as the report compares them, case-insensitively).
    s.execute("pivot.filter", json!({"pivot": "P1", "field": "Region", "selected": ["east"]})).unwrap();
    assert_eq!(tiles(&s), Some(vec!["East".to_string()]));
    // It is one undo step: the report's rows and the tiles come back together.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(tiles(&s), None);
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(tiles(&s), Some(vec!["East".to_string()]));
    // Clearing the report's filter selects every tile again.
    s.execute("pivot.filter", json!({"pivot": "P1", "field": "Region", "selected": null})).unwrap();
    assert_eq!(tiles(&s), None);
    // A label no tile can show (a grouped date, a number-format label) stays a report filter the
    // widget does not pretend to hold.
    s.execute("pivot.filter", json!({"pivot": "P1", "field": "Region", "selected": ["Nowhere"]})).unwrap();
    assert_eq!(tiles(&s), None);
}

#[test]
fn slicer_look_and_place_commands_stay_inside_the_workbook() {
    let mut s = pivot_session();
    s.execute("insert.slicer", json!({"field": "Region", "at": "D3", "width": 200})).unwrap();
    // A known style is accepted; an unknown one is refused rather than written into the file.
    s.execute("slicer.setStyle", json!({"slicer": "Region", "style": "SlicerStyleDark4"})).unwrap();
    let e = s.execute("slicer.setStyle", json!({"slicer": "Region", "style": "ExcelOwnStyle"})).unwrap_err();
    assert!(e.to_string().contains("unknown slicer style"), "{e}");
    // Moving and resizing, with hostile numbers clamped.
    let r = s.execute("slicer.move", json!({"slicer": "Region", "at": "F4", "width": 1.0, "height": -5.0})).unwrap();
    assert_eq!(r["at"], "F4", "{r}");
    {
        let d = s.doc().unwrap();
        let anchor = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap().pivot_slicers[0].anchor;
        assert_eq!(anchor.cell, CellRef::parse("F4").unwrap());
        assert_eq!(anchor.width, 60.0, "the width is clamped to the minimum");
        assert_eq!(anchor.height, 40.0, "the height is clamped to the minimum");
    }
    // Moving with nothing to change is an error, not a no-op command in the journal.
    assert!(s.execute("slicer.move", json!({"slicer": "Region"})).is_err());
    // Deleting the slicer removes it and its filter.
    s.execute("slicer.setSelection", json!({"slicer": "Region", "selected": ["East"]})).unwrap();
    s.execute("slicer.delete", json!({"slicer": "Region"})).unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
        assert!(sh.pivot_slicers.is_empty());
        assert!(!sh.pivots[0].filters.iter().any(|f| f.source_col == "Region"), "its filter goes with it");
    }
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "West"), "{shown:?}");
    // No slicer left: the selection command names the problem.
    let e = s.execute("slicer.setSelection", json!({"selected": ["East"]})).unwrap_err();
    assert!(e.to_string().contains("slicer"), "{e}");
}

#[test]
fn a_table_without_headers_is_refused_when_its_header_row_would_cut_a_merge() {
    // The header row is an Insert Cells > Shift down over the table's columns; a merge that
    // straddles those columns cannot move with it, so both halves would stay put and overlap.
    // Found by the command-sequence fuzzer (seed 79, `insert.table {header:false}`).
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [["a", "b", "c"], [1, 2, 3]]})).unwrap();
    // D:F straddles the table's E:G: part of the merge would move, part would not.
    s.execute("home.mergeCenter", json!({"range": "D19:F19"})).unwrap();
    let err = s.execute("insert.table", json!({"header": false, "range": "E8:G8"})).unwrap_err().to_string();
    assert!(err.contains("merged cell"), "{err}");
    // The sheet is untouched: no table, no second merge, the original merge intact.
    let sh = s.doc().unwrap().wb.active().unwrap().clone();
    assert!(sh.tables.is_empty());
    assert_eq!(sh.merges.len(), 1, "{:?}", sh.merges);
    // A merge clear of the table's columns does not block it.
    let mut second = crate::Session::new();
    second.new_workbook();
    second.execute("range.setValues", json!({"range": "A1", "values": [["a", "b", "c"], [1, 2, 3]]})).unwrap();
    second.execute("home.mergeCenter", json!({"range": "K19:M19"})).unwrap();
    second.execute("insert.table", json!({"header": false, "range": "E8:G8"})).unwrap();
    assert_eq!(second.doc().unwrap().wb.active().unwrap().tables.len(), 1);
}

#[test]
fn insert_timeline_lands_and_goes_with_its_report() {
    let mut s = pivot_session();
    // A field that holds no dates is refused: a timeline is a date axis.
    let e = s.execute("insert.timeline", json!({"field": "Region"})).unwrap_err();
    assert!(e.to_string().contains("dates"), "{e}");
    let r = s.execute("insert.timeline", json!({"field": "Date", "unit": "quarters", "name": "ByDate"})).unwrap();
    let id = r["timeline"].as_u64().unwrap();
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
        assert_eq!(sh.pivot_timelines.len(), 1);
        assert_eq!(sh.pivot_timelines[0].unit, cella_model::TimeUnit::Quarters);
        assert_eq!(sh.pivot_timelines[0].field, "Date");
    }
    // An unknown unit is refused.
    assert!(s.execute("insert.timeline", json!({"unit": "fortnights"})).is_err());
    // The timeline is saved with the report and comes back with its unit.
    reopen(&mut s);
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
        assert_eq!(sh.pivot_timelines.len(), 1);
        let tl = &sh.pivot_timelines[0];
        assert_eq!((tl.name.as_str(), tl.unit), ("ByDate", cella_model::TimeUnit::Quarters));
    }
    // A timeline moves and takes a style like a slicer does, and `dx`/`dy` give a sub-cell nudge
    // (the UI drags in points, not cells).
    let r = s.execute("slicer.move", json!({"slicer": id, "at": "J4", "dx": 6.0, "dy": 3.0, "width": 300.0})).unwrap();
    assert_eq!((r["at"].as_str(), r["dx"].as_f64(), r["dy"].as_f64()), (Some("J4"), Some(6.0), Some(3.0)), "{r}");
    {
        let d = s.doc().unwrap();
        let tl = &d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap().pivot_timelines[0];
        assert_eq!((tl.anchor.cell, tl.anchor.dx, tl.anchor.dy, tl.anchor.width), (CellRef::parse("J4").unwrap(), 6.0, 3.0, 300.0));
    }
    // Hostile offsets are clamped, not trusted.
    let r = s.execute("slicer.move", json!({"slicer": id, "dx": -50.0, "dy": 1e12})).unwrap();
    assert_eq!((r["dx"].as_f64(), r["dy"].as_f64()), (Some(0.0), Some(10000.0)), "{r}");
    // A timeline style is stored on the model; an unknown one is refused by name.
    s.execute("slicer.setStyle", json!({"slicer": id, "style": "SlicerStyleLight3"})).unwrap();
    assert_eq!(s.doc().unwrap().wb.sheet(s.doc().unwrap().wb.sheet_index("Report").unwrap()).unwrap().pivot_timelines[0].style, "SlicerStyleLight3");
    assert!(s.execute("slicer.setStyle", json!({"slicer": id, "style": "NoSuchStyle"})).is_err());
    // A move with no target parameter is an error, not an empty undo entry.
    assert!(s.execute("slicer.move", json!({"slicer": id})).is_err());
    // Deleting it by id leaves the report alone.
    s.execute("slicer.delete", json!({"slicer": id})).unwrap();
    let d = s.doc().unwrap();
    assert!(d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap().pivot_timelines.is_empty());
}

/// Data on Sheet1 with a date column, and a report on "Report" whose dates are in Rows grouped by
/// month, so a timeline's range shows as a set of month items: Jan 10, Feb 20, Apr 30, May 40.
fn timeline_session() -> Session {
    let mut s = self::s();
    s.execute(
        "range.setValues",
        json!({"range": "A1", "values": [
            ["Region", "Amount", "Date"],
            ["East", 10, 45658],   // 2025-01-01
            ["West", 20, 45700],   // 2025-02-12
            ["East", 30, 45750],   // 2025-04-03
            ["North", 40, 45800],  // 2025-05-23
        ]}),
    )
    .unwrap();
    s.execute("home.numberFormat", json!({"range": "C2:C5", "format": "yyyy-mm-dd"})).unwrap();
    s.execute("home.insertSheet", json!({"name": "Report"})).unwrap();
    s.execute(
        "insert.pivotTable",
        json!({"source": "Sheet1!A1:C5", "destination": "Report!A1", "name": "P1",
               "rows": [{"field": "Date", "group": "months"}], "values": ["Amount"]}),
    )
    .unwrap();
    s
}

#[test]
fn a_timeline_range_filters_the_report_and_survives_undo_save_and_reopen() {
    let mut s = timeline_session();
    s.execute("insert.timeline", json!({"field": "Date", "name": "ByDate"})).unwrap();
    let before = sheet_texts(&s, "Report");
    for month in ["Jan", "Feb", "Apr", "May"] {
        assert!(before.iter().any(|t| t == month), "{month} missing before filtering: {before:?}");
    }
    // A range of whole months keeps those months and hides the others.
    let r = s.execute("slicer.setRange", json!({"slicer": "ByDate", "start": "2025-01-01", "end": "2025-02-28"})).unwrap();
    assert_eq!(r["pivots"], 1, "{r}");
    assert_eq!((r["start"].as_str(), r["end"].as_str()), (Some("2025-01-01"), Some("2025-02-28")), "{r}");
    assert_eq!(r["clamped"], json!(false), "{r}");
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "Jan") && shown.iter().any(|t| t == "Feb"), "{shown:?}");
    assert!(!shown.iter().any(|t| t == "Apr" || t == "May"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "30"), "the totals are the visible months': {shown:?}");
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
        assert_eq!(sh.pivot_timelines[0].range, Some(cella_model::TimelineRange::new(45_658.0, 45_716.0)));
        // The report's own filter is the two months, through the path a slicer's selection uses.
        let date_filter = sh.pivots[0].filters.iter().find(|f| f.source_col == "Date");
        assert_eq!(date_filter.and_then(|f| f.selected.clone()), Some(vec!["Jan".to_string(), "Feb".to_string()]));
    }
    // One undo step restores the rows and the timeline's state.
    s.execute("edit.undo", json!({})).unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "Apr") && shown.iter().any(|t| t == "May"), "{shown:?}");
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
        assert_eq!(sh.pivot_timelines[0].range, None, "undo restores the range too");
        assert!(!sh.pivots[0].filters.iter().any(|f| f.source_col == "Date"), "and removes the filter");
    }
    // Applying it again and reopening keeps the range, the filter and the cells.
    s.execute("slicer.setRange", json!({"slicer": "ByDate", "start": "2025-01-01", "end": "2025-02-28"})).unwrap();
    reopen(&mut s);
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
        assert_eq!(sh.pivot_timelines[0].range, Some(cella_model::TimelineRange::new(45_658.0, 45_716.0)), "the saved range is read back");
        assert_eq!(sh.pivot_timelines[0].field, "Date");
    }
    let shown = sheet_texts(&s, "Report");
    assert!(!shown.iter().any(|t| t == "Apr" || t == "May"), "the saved report is filtered: {shown:?}");
    // A refresh uses the report's own filter, not just the saved cells.
    s.execute("pivot.refresh", json!({"pivot": "P1"})).unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "Jan") && !shown.iter().any(|t| t == "May"), "refresh keeps the range: {shown:?}");
    // Clearing shows every date again and removes the report's filter.
    let r = s.execute("slicer.setRange", json!({"slicer": "ByDate", "start": null, "end": null})).unwrap();
    assert_eq!((r["start"].clone(), r["end"].clone()), (json!(null), json!(null)), "{r}");
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "Apr") && shown.iter().any(|t| t == "May"), "{shown:?}");
    let d = s.doc().unwrap();
    let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
    assert_eq!(sh.pivot_timelines[0].range, None);
    assert!(!sh.pivots[0].filters.iter().any(|f| f.source_col == "Date"), "clearing removes the filter");
}

#[test]
fn a_timeline_range_refuses_what_it_cannot_show_and_clamps_what_it_can() {
    let mut s = timeline_session();
    s.execute("insert.timeline", json!({"field": "Date", "name": "ByDate"})).unwrap();
    // An inverted range is named, not silently swapped.
    let e = s.execute("slicer.setRange", json!({"slicer": "ByDate", "start": "2025-05-01", "end": "2025-01-01"})).unwrap_err();
    assert!(e.to_string().contains("after"), "{e}");
    // Both ends, or neither: one end alone is not a range.
    let e = s.execute("slicer.setRange", json!({"slicer": "ByDate", "start": "2025-01-01"})).unwrap_err();
    assert!(e.to_string().contains("both"), "{e}");
    let e = s.execute("slicer.setRange", json!({"slicer": "ByDate", "end": "2025-01-01"})).unwrap_err();
    assert!(e.to_string().contains("both"), "{e}");
    // Dates must name a calendar: text that is not a date, a number, and a date without a year.
    for p in [
        json!({"slicer": "ByDate", "start": "soon", "end": "2025-02-01"}),
        json!({"slicer": "ByDate", "start": 45658, "end": "2025-02-01"}),
        json!({"slicer": "ByDate", "start": "1/15", "end": "2025-02-01"}),
    ] {
        let e = s.execute("slicer.setRange", p.clone()).unwrap_err();
        assert!(e.to_string().contains("date") || e.to_string().contains("year"), "{p}: {e}");
    }
    // A slicer is not a timeline, and a sheet without one says so.
    s.execute("insert.slicer", json!({"field": "Region", "name": "Regions"})).unwrap();
    let e = s.execute("slicer.setRange", json!({"slicer": "Regions", "start": "2025-01-01", "end": "2025-02-01"})).unwrap_err();
    assert!(e.to_string().contains("timeline"), "{e}");
    // A range past the field's own dates is clamped to them, and the report says so.
    let r = s.execute("slicer.setRange", json!({"slicer": "ByDate", "start": "2024-06-01", "end": "2026-01-01"})).unwrap();
    assert_eq!(r["clamped"], json!(true), "{r}");
    assert_eq!((r["start"].as_str(), r["end"].as_str()), (Some("2025-01-01"), Some("2025-05-23")), "{r}");
    {
        let d = s.doc().unwrap();
        let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
        assert_eq!(sh.pivot_timelines[0].range, Some(cella_model::TimelineRange::new(45_658.0, 45_800.0)));
    }
    let shown = sheet_texts(&s, "Report");
    assert!(shown.iter().any(|t| t == "Jan") && shown.iter().any(|t| t == "May"), "{shown:?}");
    // A range inside a gap between source dates is still a range: the report shows nothing.
    s.execute("slicer.setRange", json!({"slicer": "ByDate", "start": "2025-03-01", "end": "2025-03-31"})).unwrap();
    let shown = sheet_texts(&s, "Report");
    assert!(!shown.iter().any(|t| t == "Jan" || t == "Feb" || t == "Apr" || t == "May"), "{shown:?}");
    // A field that holds no dates (a file can bring such a timeline) is refused by name.
    {
        let si = s.doc().unwrap().wb.sheet_index("Report").unwrap();
        let sh = std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb).sheet_mut(si).unwrap();
        sh.pivot_timelines[0].field = "Region".into();
    }
    let e = s.execute("slicer.setRange", json!({"slicer": "ByDate", "start": "2025-01-01", "end": "2025-02-01"})).unwrap_err();
    assert!(e.to_string().contains("dates"), "{e}");
}

#[test]
fn a_timeline_axis_is_its_reports_own_date_bounds() {
    let mut s = timeline_session();
    s.execute("insert.timeline", json!({"field": "Date", "name": "ByDate"})).unwrap();
    let d = s.doc().unwrap();
    let sh = d.wb.sheet(d.wb.sheet_index("Report").unwrap()).unwrap();
    // The source's first and last date become the axis the grid maps a drag onto.
    assert_eq!(crate::cmd::slicer::timeline_axis(&d.wb, &sh.pivot_timelines[0]), Some((45_658.0, 45_800.0)));
    // No report left, or a field that is not a date column: no axis, so no drag.
    let mut wb = (*d.wb).clone();
    let si = wb.sheet_index("Report").unwrap();
    let mut orphan = sh.pivot_timelines[0].clone();
    orphan.pivot_tables.clear();
    assert_eq!(crate::cmd::slicer::timeline_axis(&wb, &orphan), None);
    wb.sheet_mut(si).unwrap().pivot_timelines[0].field = "Region".into();
    assert_eq!(crate::cmd::slicer::timeline_axis(&wb, &wb.sheet(si).unwrap().pivot_timelines[0]), None);
}

/// View ▸ New Window is a second *window* on one workbook, never a copy of it: both windows share
/// the workbook, its undo history and its save, and closing one leaves the document open.
#[test]
fn a_new_window_shows_the_same_document_and_closing_it_leaves_the_document_open() {
    let mut s = s();
    let uid = s.doc().unwrap().uid;
    assert_eq!((s.documents().len(), s.window_count()), (1, 1), "a document opens with one window");
    let first = s.active_window().expect("the document has a window");

    let r = s.execute("view.newWindow", json!({})).unwrap();
    let second = crate::WindowId(r["window"].as_u64().expect("the new window's id"));
    assert_ne!(first, second);
    assert_eq!(r["index"].as_u64(), Some(1), "it lands after the window it was opened from: {r}");
    assert_eq!(s.documents().len(), 1, "no document was copied");
    assert_eq!(s.window_count(), 2, "two windows on it");
    assert_eq!(s.active_window(), Some(second), "the new window has the focus");
    assert_eq!(s.doc().unwrap().uid, uid, "still the same document");
    assert!(s.doc().unwrap().path.is_none(), "and not a copy of it titled Book1:2");
    assert_eq!(s.doc().unwrap().display_title(), "Book1");

    // An edit in one window is the same edit in the other, undo included: the first window shows
    // what the second one typed.
    s.execute("cell.set", json!({"cell": "B2", "input": "42"})).unwrap();
    s.execute("window.activate", json!({"index": 0})).unwrap();
    assert_eq!(s.active_window(), Some(first));
    assert_eq!(v(&s, "B2"), Value::from(42.0), "the value written in the second window");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(v(&s, "B2"), Value::Empty, "one undo history, shared by both windows");

    // View ▸ Switch Windows lists both, in window-list order, with the active one marked.
    let list = s.execute("view.switchWindows", json!({})).unwrap();
    assert_eq!(list.as_array().map(Vec::len), Some(2), "{list}");
    assert_eq!((list[0]["window"].as_u64(), list[0]["active"].as_bool(), list[0]["index"].as_u64()), (Some(first.0), Some(true), Some(0)));
    assert_eq!((list[1]["window"].as_u64(), list[1]["active"].as_bool(), list[1]["hidden"].as_bool()), (Some(second.0), Some(false), Some(false)));
    assert_eq!(list[1]["title"], json!("Book1"), "the second window carries the document's title");

    // View ▸ Hide takes a window away without closing the document; Unhide brings it back.
    assert!(s.execute("view.hideWindow", json!({"window": second.0})).is_ok());
    assert_eq!(s.window_count(), 2, "a hidden window stays open");
    assert_eq!(s.active_window(), Some(first), "the next visible window takes the focus");
    assert_eq!(s.execute("view.switchWindows", json!({})).unwrap()[1]["hidden"], json!(true));
    assert!(s.execute("view.unhideWindow", json!({"window": second.0})).is_ok());
    assert_eq!(s.active_window(), Some(second));
    assert_eq!(s.execute("view.switchWindows", json!({})).unwrap()[1]["hidden"], json!(false));
    // The last visible window is never hidden — the app always shows something — and the command
    // says so in its answer instead of failing.
    assert_eq!(s.execute("view.hideWindow", json!({"index": 0})).unwrap()["hidden"], json!(true), "one of two may be hidden");
    assert_eq!(s.execute("view.hideWindow", json!({})).unwrap()["hidden"], json!(false), "the last visible one stays");
    assert_eq!(s.windows().iter().filter(|(_, w)| !w.hidden).count(), 1);
    s.execute("view.unhideWindow", json!({"index": 0})).unwrap();

    // Closing a window is not closing the document.
    let r = s.execute("view.closeWindow", json!({"window": second.0, "force": true})).unwrap();
    assert_eq!((r["closed"].as_bool(), r["document"].as_bool()), (Some(true), Some(false)), "{r}");
    assert_eq!(s.documents().len(), 1, "the document is still open");
    assert_eq!(s.window_count(), 1);
    // ...until its last window goes, which closes it.
    let r = s.execute("view.closeWindow", json!({})).unwrap();
    assert_eq!(r["document"], json!(true), "{r}");
    assert!(s.documents().is_empty(), "the last window closed the document");
}

/// A window with unsaved work is not closed out from under the user: closing the last window of a
/// dirty document asks about saving first, as File ▸ Close and the window's close button do.
#[test]
fn closing_the_last_window_of_a_dirty_document_asks_about_saving_first() {
    let mut s = s();
    s.ui_requests.clear();
    s.execute("cell.set", json!({"cell": "A1", "input": "unsaved"})).unwrap();
    let r = s.execute("view.closeWindow", json!({})).unwrap();
    assert_eq!((r["closed"].as_bool(), r["dirty"].as_bool()), (Some(false), Some(true)), "{r}");
    assert_eq!(s.documents().len(), 1, "nothing closed before the question is answered");
    assert!(matches!(s.ui_requests.first(), Some(crate::UiRequest::Dialog(name, _)) if name == "saveChanges"), "{:?}", s.ui_requests);
    s.ui_requests.clear();
    // An extra window goes without a question: nothing is lost while another window shows it.
    s.execute("view.newWindow", json!({})).unwrap();
    assert_eq!(s.execute("view.closeWindow", json!({})).unwrap()["closed"], json!(true));
    assert!(s.ui_requests.is_empty(), "{:?}", s.ui_requests);
    assert_eq!(s.documents().len(), 1);
}

/// History compression: a step the byte budget is about to drop is kept as compressed pages, and
/// an undo decodes it back into the workbook the edit replaced — cell for cell, style for style,
/// formula for formula, and with nothing recalculated. The newest step is never compressed: it is
/// the one the next Ctrl+Z restores.
mod compressed_history {
    use serde_json::json;
    use sha2::Digest;

    use cella_core::{CellRef, Value};

    use crate::Session;

    /// A new workbook, as the tests above build one.
    fn fresh() -> Session {
        super::s()
    }

    fn v(s: &Session, a: &str) -> Value {
        s.doc().expect("a document").wb.active().expect("a sheet").value(CellRef::parse(a).expect("a cell"))
    }

    fn style(s: &Session, a: &str) -> cella_model::StyleId {
        s.doc().expect("a document").wb.active().expect("a sheet").style_id(CellRef::parse(a).expect("a cell"))
    }

    /// `rows` rows from `from`, four columns: text, a counter and two numbers.
    fn fill(s: &mut Session, from: u32, rows: u32) {
        let values: Vec<serde_json::Value> = (0..rows)
            .map(|i| {
                let n = from + i;
                json!([format!("Item {n}"), n, n % 97, f64::from(n % 13) * 1.5])
            })
            .collect();
        s.execute("range.setValues", json!({"range": format!("A{from}"), "values": values})).expect("setValues");
    }

    /// `=B*C+D` down `F`: one auto-fill step of its own.
    fn formulas(s: &mut Session, from: u32, rows: u32) {
        s.execute("cell.set", json!({"cell": format!("F{from}"), "input": format!("=B{from}*C{from}+D{from}")})).expect("a formula");
        s.execute("edit.autoFill", json!({"source": format!("F{from}"), "target": format!("F{from}:F{}", from + rows - 1)})).expect("an auto fill");
    }

    /// Compresses the newest history step, as the byte budget does with the oldest one when the
    /// stack no longer fits: only the bands that step does not share with the workbook are spilled.
    fn compress_latest(s: &mut Session) -> bool {
        let live = s.doc().expect("a document").wb.clone();
        let d = s.doc_mut().expect("a document");
        let Some(entry) = d.undo.last_mut() else { return false };
        crate::compress_history_entry(entry, &live, None)
    }

    /// Bands step `index` of the undo stack keeps as pages.
    fn paged_bands(s: &Session, index: usize) -> usize {
        let doc = s.doc().expect("a document");
        match doc.undo.get(index) {
            Some(entry) => entry.wb.sheets.iter().map(|sheet| sheet.cells.paged_band_count()).sum(),
            None => 0,
        }
    }

    fn latest_retained(s: &Session) -> usize {
        s.doc().expect("a document").undo.last().expect("a step").retained_bytes
    }

    /// The sha256 of the workbook saved as xlsx, for comparing a save taken before an edit with a
    /// save taken after the undo that takes the edit back.
    fn saved_sha(s: &mut Session) -> String {
        let out = s.execute("file.saveBytes", json!({"format": "xlsx"})).expect("a save");
        let text = out.get("base64").and_then(serde_json::Value::as_str).expect("the bytes");
        let bytes = crate::io::base64_decode(text).expect("base64");
        sha2::Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Every step a command pushes is charged exactly what the uncached per-row walk charges.
    /// The model's own equivalence test covers arbitrary store pairs; this holds the engine's use
    /// of the tagged walk to a real sequence — value edits (the recalculation path, which copies
    /// every band for its values alone), a range write, a formula rewrite, undo and redo.
    #[test]
    fn a_pushed_step_is_charged_what_the_uncached_walk_charges() {
        fn check(s: &Session, after: &str) {
            let d = s.doc().expect("a document");
            let Some(entry) = d.undo.last() else { return };
            if entry.compressed {
                return;
            }
            let full = crate::history_retained_bytes_full(&entry.wb, &d.wb).saturating_add(crate::delta_bytes(entry.formula_delta.as_ref()));
            assert_eq!(entry.retained_bytes, full, "after {after}: step `{}` is priced the cached way", entry.label);
        }

        let mut s = fresh();
        fill(&mut s, 1, 400);
        check(&s, "the fill");
        formulas(&mut s, 1, 400);
        check(&s, "the formula fill");
        // A value edit: the recalculation rewrites values in every band and no row's side table.
        s.execute("cell.set", json!({"cell": "B1", "input": "5"})).expect("a value edit");
        check(&s, "a value edit");
        s.execute("range.setValues", json!({"range": "A1:A8", "values": [["x"], ["y"], [1], [2], [3], [4], [5], [6]]})).expect("a range write");
        check(&s, "a range write");
        s.execute("cell.set", json!({"cell": "F3", "input": "=B3*100"})).expect("a formula rewrite");
        check(&s, "a formula rewrite");
        s.execute("edit.undo", json!({})).expect("an undo");
        check(&s, "an undo");
        s.execute("edit.redo", json!({})).expect("a redo");
        check(&s, "a redo");
        s.execute("cell.set", json!({"cell": "B1", "input": "7"})).expect("another value edit");
        check(&s, "another value edit");
    }

    /// A snapshot of a filled sheet costs its deflated pages, a fraction of the sheet: the ratchet
    /// the compressed history is held to.
    #[test]
    fn a_compressed_snapshot_costs_a_fraction_of_its_sheet() {
        let mut s = fresh();
        fill(&mut s, 1, 1000);
        formulas(&mut s, 1, 1000);
        let cells = s.memory_report().sheets[0].cells.total();
        let before = latest_retained(&s);
        assert!(before > 0, "the step holds the sheet the fill replaced");
        assert!(compress_latest(&mut s), "the step has bands of its own to spill");
        let after = latest_retained(&s);
        // Its pages, plus the delta of the thousand formulas the fill wrote (sixteen bytes a cell):
        // both are memory the step keeps, and both are charged. The delta does not compress, so the
        // saving is the pages — more than a third of a step whose row side tables are 72 B a row
        // now, not 144.
        assert!(before - after > before / 3, "compressed to {after} from {before} bytes");
        assert!(after * 4 < cells, "{after} bytes of step against {cells} of live cells");
        // The report charges the step what it now costs, not what it used to. Two thirds, not a
        // half: the pages are the sheet's own cells deflated and the formula delta does not
        // compress, while the live figure no longer carries 144 B a row of row side tables.
        let report = s.memory_report();
        // Three quarters, re-pinned after R34: a text-only formula's text is boxed now, so the
        // step that holds a thousand of them is charged eight bytes a formula more than it was.
        assert!(report.undo * 4 < cells * 3, "{} against {cells}", report.undo);
        // And the step still reads back exactly.
        s.execute("edit.undo", json!({})).unwrap();
        assert!(v(&s, "F1000").is_empty());
        assert_eq!(v(&s, "A1000"), Value::from("Item 1000"));
    }

    /// An undo of a compressed step restores every cell — values, text, styles and formulas — saves
    /// the same bytes the pre-edit save did, and calculates nothing.
    #[test]
    fn an_undo_of_a_compressed_fill_restores_the_sheet_and_saves_the_same_bytes() {
        let mut s = fresh();
        fill(&mut s, 1, 200);
        formulas(&mut s, 1, 200);
        s.execute("home.bold", json!({"range": "A1:F1", "on": true})).unwrap();
        let before = saved_sha(&mut s);
        let bold = style(&s, "A1");
        let row_style = style(&s, "A200");
        // Ten thousand rows of values, formulas and a style: the step the undo takes back.
        fill(&mut s, 201, 10_000);
        formulas(&mut s, 201, 10_000);
        s.execute("home.italic", json!({"range": "A201:A10200", "on": true})).unwrap();
        assert!(compress_latest(&mut s), "the step is compressed before the undo takes it");
        // The style, the two auto-fill steps and the value fill: four edits, the first of which is
        // the compressed one (the step the style edit replaced).
        for _ in 0..4 {
            s.execute("edit.undo", json!({})).unwrap();
            assert_eq!(s.doc().unwrap().calc.last_recalc_cells, 0, "an undo restores values; it never calculates");
        }
        assert!(v(&s, "A201").is_empty());
        assert!(v(&s, "F201").is_empty());
        assert!(v(&s, "A10200").is_empty());
        assert_eq!(v(&s, "A200"), Value::from("Item 200"));
        assert_eq!(v(&s, "F200"), Value::from(200.0 * f64::from(200 % 97) + f64::from(200 % 13) * 1.5));
        assert_eq!(style(&s, "A1"), bold, "the style the fill left alone is still there");
        assert_eq!(style(&s, "A200"), row_style, "and so is the row's own");
        assert_eq!(saved_sha(&mut s), before, "a save taken back is the same file byte for byte");
        // Redo puts all four steps back.
        for _ in 0..4 {
            s.execute("edit.redo", json!({})).unwrap();
        }
        assert_eq!(v(&s, "A201"), Value::from("Item 201"));
        assert_eq!(v(&s, "A10200"), Value::from("Item 10200"));
        assert_ne!(style(&s, "A201"), style(&s, "A200"), "the italic step came back with them");
        assert_ne!(v(&s, "F201"), Value::Empty, "and so did the formulas");
    }

    /// An undo group becomes one step like any other, and a compressed group is taken back whole.
    #[test]
    fn a_compressed_undo_group_is_taken_back_as_one_step() {
        let mut s = fresh();
        fill(&mut s, 1, 1000);
        s.grouped("Bulk edit", |s| {
            s.execute("cell.set", json!({"cell": "A1", "input": "first"}))?;
            s.execute("cell.set", json!({"cell": "A2", "input": "second"}))?;
            Ok(())
        })
        .unwrap();
        assert_eq!(s.doc().unwrap().undo.len(), 2, "the group made one step of the two edits");
        assert!(compress_latest(&mut s), "the group's step is compressed like any other");
        assert!(s.doc().unwrap().undo.last().unwrap().compressed, "the step is a compressed one");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(v(&s, "A1"), Value::from("Item 1"));
        assert_eq!(v(&s, "A2"), Value::from("Item 2"));
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(v(&s, "A1"), Value::from("first"));
        assert_eq!(v(&s, "A2"), Value::from("second"));
    }

    /// A compressed step after a structural edit, after a sort and after a style-only edit: each is
    /// taken back exactly as it was, which is what a band map, not a band list, buys.
    #[test]
    fn compressed_steps_after_a_row_insert_a_sort_and_a_style_are_taken_back() {
        // A row insert moves the row map instead of copying bands, so the step it leaves behind
        // owns no band at all and there is nothing for it to compress — and it is taken back all
        // the same, through a snapshot taken after it and restored from pages.
        let mut s = fresh();
        fill(&mut s, 1, 500);
        s.execute("selection.set", json!({"range": "A5:A20"})).unwrap();
        s.execute("home.insertRows", json!({"rows": "5:20"})).unwrap();
        assert!(!compress_latest(&mut s), "a structural step remaps rows; it copies no band");
        s.execute("home.italic", json!({"range": "A1:A500", "on": true})).unwrap();
        assert!(compress_latest(&mut s), "the step after it does own its bands");
        s.execute("edit.undo", json!({})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(v(&s, "A5"), Value::from("Item 5"), "the inserted rows are gone again");
        assert_eq!(v(&s, "A20"), Value::from("Item 20"));
        assert_eq!(v(&s, "A21"), Value::from("Item 21"));
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(v(&s, "A5"), Value::Empty, "the insert left its gap");
        assert_eq!(v(&s, "A21"), Value::from("Item 5"));

        // A sort writes every row of its range: the step before it is a whole range of cells.
        let mut s = fresh();
        fill(&mut s, 1, 500);
        s.execute("data.sortDescending", json!({"range": "A1:F500", "column": "B"})).unwrap();
        assert!(compress_latest(&mut s));
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(v(&s, "A1"), Value::from("Item 1"));
        assert_eq!(v(&s, "A500"), Value::from("Item 500"));

        // A style-only edit: the band's style runs and its style table.
        let mut s = fresh();
        fill(&mut s, 1, 500);
        let plain = style(&s, "B1");
        s.execute("home.italic", json!({"range": "B1:B400", "on": true})).unwrap();
        assert_ne!(style(&s, "B1"), plain);
        assert!(compress_latest(&mut s));
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(style(&s, "B1"), plain);
        assert_eq!(v(&s, "B1"), Value::from(1.0));
    }

    /// A snapshot of a paged store, and a store that starts paging after a snapshot was taken: the
    /// pages a store opened with belong to its own file, so history compression leaves them alone,
    /// and a snapshot taken before that file existed keeps its own bands.
    #[test]
    fn a_paged_store_and_a_store_paged_after_a_snapshot() {
        let mut s = fresh();
        fill(&mut s, 1, 2000);
        let paged = {
            let d = s.doc_mut().expect("a document");
            let wb = std::sync::Arc::make_mut(&mut d.wb);
            wb.sheet_mut(0).map(|sheet| sheet.cells.enable_paging_with_cache(1 << 20)).unwrap_or(false)
        };
        assert!(paged, "a page file was created");
        fill(&mut s, 2001, 200);
        // The step shares that file: compressing it would write a copy and free nothing, so it is
        // already as cheap as it gets and nothing is spilled.
        let step = s.doc().expect("a document").undo.len().saturating_sub(1);
        let pages_before = paged_bands(&s, step);
        assert!(compress_latest(&mut s), "a paged store has nothing left to spill");
        assert_eq!(paged_bands(&s, step), pages_before, "and spilling it wrote nothing");
        s.execute("edit.undo", json!({})).unwrap();
        assert!(v(&s, "A2001").is_empty());
        assert_eq!(v(&s, "A2000"), Value::from("Item 2000"));

        // A snapshot taken while the store was live keeps its own bands, and the file the live
        // store opens afterwards does not touch them.
        let mut s = fresh();
        fill(&mut s, 1, 2000);
        formulas(&mut s, 1, 2000);
        let older = s.doc().expect("a document").undo.len().saturating_sub(2);
        {
            let d = s.doc_mut().expect("a document");
            let wb = std::sync::Arc::make_mut(&mut d.wb);
            if let Some(sheet) = wb.sheet_mut(0) {
                assert!(sheet.cells.enable_paging_with_cache(1 << 20));
            }
        }
        // The older step did not page when it was taken, so it is still worth compressing.
        let compressed = {
            let live = s.doc().expect("a document").wb.clone();
            let d = s.doc_mut().expect("a document");
            match d.undo.get_mut(older) {
                Some(entry) => crate::compress_history_entry(entry, &live, None),
                None => false,
            }
        };
        assert!(compressed, "a step taken before the store paged keeps its own bands");
        assert_eq!(v(&s, "A2000"), Value::from("Item 2000"));
    }

    /// The budget still drops what it cannot keep, and a newest step that fits the budget is left
    /// live — it is the one the next undo restores, and an undo of a live step decodes nothing.
    #[test]
    fn the_budget_still_drops_the_steps_it_cannot_keep() {
        use std::sync::Arc;

        use cella_model::{Cell, Formula, Workbook};

        let mut current = Arc::new(Workbook::new());
        let mut history = Vec::new();
        let budget = 64 * 1024;
        for version in 0..4 {
            let previous = current.clone();
            let mut next = (*previous).clone();
            let sheet = next.sheet_mut(0).expect("a sheet");
            for row in 0..128 {
                sheet.cells.set(CellRef::new(row, 0), Cell::formula(Formula::new(format!("=B{}+{version}", row + 1).as_str())));
            }
            current = Arc::new(next);
            crate::push_test_history(&mut history, format!("edit {version}"), previous, &current, crate::Selection::default(), budget);
        }
        assert_eq!(history.last().map(|entry| entry.label.as_str()), Some("edit 3"), "the latest step is kept");
        assert!(!history.last().expect("a step").compressed, "a newest step the budget can hold is left live");
        // Whatever stayed is charged what it costs, and the stack fits the budget (or is one step).
        let total: usize = history.iter().map(|entry| entry.retained_bytes).sum();
        assert!(total <= budget || history.len() == 1, "{total} bytes for {} steps", history.len());
    }

    /// The encode gate itself: a step is offered its compressed chance only when its own bands are
    /// few enough to encode in the 60 ms an edit may spend, and when the projected pages leave room
    /// for it beside the newer steps. Either half failing costs nothing — the step is dropped.
    #[test]
    fn the_encode_gate_refuses_a_step_too_big_to_compress_cheaply() {
        let budget = 128 << 20;
        assert!(crate::can_compress(1, 0, budget), "a small step is offered the chance");
        assert!(crate::can_compress(crate::COMPRESS_MAX_BANDS, 0, budget), "six hundred bands is the limit");
        assert!(!crate::can_compress(0, 0, budget), "a step with no band of its own has nothing to spill");
        assert!(
            !crate::can_compress(crate::COMPRESS_MAX_BANDS + 1, 0, budget),
            "a whole sheet of bands is over the gate: an encode that costs a second is not offered"
        );
        assert!(!crate::can_compress(15_625, 0, budget), "the million-row sheet is refused outright");
        // 600 bands project 3 MB of pages: they fit a 4 MB budget beside nothing, and not beside 2 MB.
        assert!(crate::can_compress(600, 0, 4 << 20));
        assert!(!crate::can_compress(600, 2 << 20, 4 << 20), "the newer steps leave no room for it");
        assert!(!crate::can_compress(600, u32::MAX as usize, budget), "saturating, never wrapping");
    }

    /// With the gate, a step small enough to encode quickly is compressed and kept where it would
    /// have been dropped, and a step whose bands are too many to encode is dropped without an
    /// encode — both through the same push path the budget uses.
    #[test]
    fn a_small_step_is_kept_compressed_where_a_big_one_is_dropped() {
        use std::sync::Arc;

        use cella_model::{Cell, Formula, Workbook};

        /// Pushes `versions` steps, each rewriting `rows` rows of one column, into `history`.
        fn push(history: &mut Vec<crate::HistoryEntry>, versions: u32, rows: u32, budget: usize) -> Arc<Workbook> {
            let mut current = Arc::new(Workbook::new());
            for version in 0..versions {
                let previous = current.clone();
                let mut next = (*previous).clone();
                let sheet = next.sheet_mut(0).expect("a sheet");
                for row in 0..rows {
                    let cell = Cell::formula(Formula::new(format!("=B{}+{version}", row + 1).as_str()));
                    sheet.cells.set(CellRef::new(row, 0), cell);
                }
                current = Arc::new(next);
                crate::push_test_history(history, format!("edit {version}"), previous, &current, crate::Selection::default(), budget);
            }
            current
        }

        // 400 rows is seven bands, and a step of them is about 52 kB: cheap to encode (the gate
        // projects 5 kB a band, so 35 kB of pages) and bigger than its pages by a wide margin.
        // Two such steps are 107 kB, which a 100 kB budget cannot hold as they are — so the older
        // one is kept as its pages and no step is dropped for want of room.
        let mut small = Vec::new();
        push(&mut small, 3, 400, 100 * 1024);
        assert_eq!(small.len(), 3, "every step is kept: pages made the room");
        // The first step is the empty workbook the edits started from: it has no band to spill.
        assert!(small[1].compressed, "the step the budget would have dropped survived as pages");
        assert!(small[1].retained_bytes * 2 < small[2].retained_bytes, "{} against {}", small[1].retained_bytes, small[2].retained_bytes);
        let total: usize = small.iter().map(|entry| entry.retained_bytes).sum();
        assert!(total < 300 * 1024, "the pages made it fit: {total} bytes");
        assert!(!small.last().expect("a step").compressed, "the newest step still fits as it is");

        // 38,500 rows is just over six hundred bands, the encode gate. A budget that has room for
        // the pages (and no room for the step itself) is still refused: the step is dropped, and —
        // which is what the gate is for — nothing is encoded to find that out.
        let mut probe = Vec::new();
        push(&mut probe, 2, 38_500, usize::MAX);
        let step = probe.last().expect("a step").retained_bytes;
        assert!(step > 0, "the step keeps its bands");
        let mut big = Vec::new();
        // Room for the step's pages beside the newer step (3 MB of 22 MB), and no room for the
        // step itself: the encode gate is the only thing that can refuse it.
        push(&mut big, 3, 38_500, step.saturating_mul(3) / 2);
        assert_eq!(big.len(), 1, "the step the budget could hold as pages was dropped instead");
        assert!(big.iter().all(|entry| !entry.compressed), "a step past the gate is never encoded");
        assert_eq!(big.last().map(|entry| entry.label.as_str()), Some("edit 2"), "the latest step is the one that stayed");
    }

    /// The newest-step rule itself: only a step that costs more than the whole budget by itself is
    /// offered its spill, only the part that does not fit is priced, and that part is gated by the
    /// same encode ceiling every other step is — a million-row step answers no.
    #[test]
    fn only_a_newest_step_over_the_whole_budget_is_offered_its_spill() {
        let budget = 128 << 20;
        assert!(!crate::worth_spilling_newest(budget / 2, 0, 600, budget), "a step the budget holds is left live");
        assert!(!crate::worth_spilling_newest(budget + 1, 0, 0, budget), "a step with no band has nothing to spill");
        // The million-row case: 241 MB retained, 15,625 bands, so the 107 MB that does not fit is
        // about 6,900 bands — far past the 600 an edit may spend encoding. The step stays live.
        assert!(
            !crate::worth_spilling_newest(241_000_000, 0, 15_625, budget),
            "a part of the sheet is thousands of bands, and that encode belongs to no edit"
        );
        // A step just over the budget whose unfitting part is a handful of bands is spilled.
        assert!(crate::worth_spilling_newest(budget + budget / 8, 0, 60, budget), "a part of a few bands is cheap to spill");
        // The older steps have taken all but a sixteenth of the budget, so most of a large step has
        // to go: thousands of bands again, refused.
        assert!(
            !crate::worth_spilling_newest(budget * 2, budget * 15 / 16, 15_625, budget),
            "the part that does not fit is the step, and the step is the sheet"
        );
        assert!(!crate::worth_spilling_newest(usize::MAX, 0, 15_625, budget), "saturating, never wrapping");
    }

    /// The gate end to end, through the push path: a newest step a small budget cannot hold is
    /// turned into its own pages at push when the unfitting part is a couple of bands, and is left
    /// live when that part is the whole step.
    #[test]
    fn a_newest_step_is_spilled_at_push_only_when_the_unfitting_part_is_cheap() {
        use std::sync::Arc;

        use cella_model::{Cell, Formula, Workbook};

        /// Pushes `versions` steps of `rows` formula rows into `history`.
        fn push(history: &mut Vec<crate::HistoryEntry>, versions: u32, rows: u32, budget: usize) -> Arc<Workbook> {
            let mut current = Arc::new(Workbook::new());
            for version in 0..versions {
                let previous = current.clone();
                let mut next = (*previous).clone();
                let sheet = next.sheet_mut(0).expect("a sheet");
                for row in 0..rows {
                    sheet.cells.set(CellRef::new(row, 0), Cell::formula(Formula::new(format!("=B{}+{version}", row + 1).as_str())));
                }
                current = Arc::new(next);
                crate::push_test_history(history, format!("edit {version}"), previous, &current, crate::Selection::default(), budget);
            }
            current
        }

        // One step of 400 rows (seven bands) measured without a budget, so the small one below is
        // set against the step's real cost.
        let mut probe = Vec::new();
        push(&mut probe, 2, 400, usize::MAX);
        let step = probe.last().expect("a step").retained_bytes;
        assert!(step > 0);

        // A budget of three quarters of the step: the quarter that does not fit is two bands.
        let mut cheap = Vec::new();
        push(&mut cheap, 2, 400, step - step / 4);
        assert_eq!(cheap.len(), 2, "the step is kept, as pages");
        assert!(cheap.last().expect("a step").compressed, "the part that does not fit is a couple of bands, so it is spilled");
        assert!(
            cheap.last().expect("a step").retained_bytes < step,
            "and the step is charged its pages: {} against {step}",
            cheap.last().expect("a step").retained_bytes
        );

        // A budget of a quarter of the step: spilling every band would still leave it over, because
        // a page costs most of what its band frees. The step is left live and charged what it is —
        // and, being the newest, never dropped: the stack of one stays.
        let mut quarter = Vec::new();
        push(&mut quarter, 2, 400, step / 4 + 1);
        assert_eq!(quarter.len(), 1, "the newest step is kept, however little of the budget it fits");
        assert!(!quarter[0].compressed, "a step that cannot be made to fit is not encoded at all");
        assert_eq!(quarter[0].retained_bytes, step, "and it is charged what it costs");
    }

    /// An undo of a spilled step hands the snapshot back **paged**: the edit was a value write, so
    /// the step recorded no formula change, the restore decodes no page, and the workbook that
    /// comes back reads its pages as cells in them are read. Nothing is recalculated, and the save
    /// that follows writes the pre-edit file byte for byte through the uncached scan.
    #[test]
    fn an_undo_of_a_spilled_step_hands_back_a_paged_workbook() {
        let mut s = fresh();
        fill(&mut s, 1, 2_000);
        formulas(&mut s, 1, 2_000);
        let before = saved_sha(&mut s);
        // A value write: it recalculates the sheet but rewrites no formula.
        s.execute("cell.set", json!({"cell": "B1", "input": "5"})).unwrap();
        assert!(compress_latest(&mut s), "the step is spilled");
        assert!(paged_bands(&s, s.doc().expect("a document").undo.len() - 1) > 0);
        s.execute("edit.undo", json!({})).unwrap();
        {
            let d = s.doc().expect("a document");
            assert_eq!(d.calc.last_recalc_cells, 0, "an undo restores values; it never calculates");
            assert_eq!(d.calc.last_restore_cells, Some(0), "the step recorded no formula change, so none had to be found");
            let sheet = d.wb.active().expect("a sheet");
            assert!(sheet.cells.paged_band_count() > 0, "the restored workbook keeps its pages instead of decoding them");
            let stats = sheet.cells.page_cache_stats().expect("the restored store reads through a page cache");
            assert_eq!(stats.misses, 0, "the undo decoded no page: {stats:?}");
        }
        // Cells in bands nobody has read yet are right, and reading one is what decodes its band —
        // one band, not the sheet, and the restored store is still a paged one afterwards.
        assert_eq!(v(&s, "B1"), Value::from(1.0), "the value the edit replaced");
        assert_eq!(v(&s, "A250"), Value::from("Item 250"));
        assert_eq!(v(&s, "A900"), Value::from("Item 900"));
        assert_eq!(v(&s, "A1500"), Value::from("Item 1500"));
        assert_eq!(v(&s, "F900"), Value::from(900.0 * f64::from(900 % 97) + f64::from(900 % 13) * 1.5), "and so is a formula's value");
        assert_eq!(v(&s, "F2000"), Value::from(2000.0 * f64::from(2000 % 97) + f64::from(2000 % 13) * 1.5));
        {
            let sheet = s.doc().expect("a document").wb.active().expect("a sheet");
            let stats = sheet.cells.page_cache_stats().expect("still paged");
            assert!(stats.misses > 0, "reading a cell in a paged band decodes that band: {stats:?}");
            assert!(stats.misses <= 8, "and only the bands it read: {stats:?}");
            assert!(sheet.cells.paged_band_count() > 0, "the rest of the sheet is still pages after those reads");
        }
        assert_eq!(saved_sha(&mut s), before, "a save taken back is the same file byte for byte");
        // A sort of the workbook an undo handed back reads its range as a permutation, so it takes
        // the sheet back into memory first instead of decoding a band per line: it finishes, and it
        // leaves no pages behind.
        s.execute("data.sortDescending", json!({"range": "A1:F2000", "column": "B"})).unwrap();
        assert_eq!(v(&s, "A1"), Value::from("Item 2000"), "the sort ran on the restored sheet");
        assert_eq!(v(&s, "A2000"), Value::from("Item 1"));
        assert_eq!(
            s.doc().expect("a document").wb.active().expect("a sheet").cells.paged_band_count(),
            0,
            "the sort took the sheet back into memory"
        );
    }

    /// The other half: a step that *did* change a formula records which cells, so the undo of a
    /// spilled sheet reads those cells' formulas from the pages and decodes nothing else — one band
    /// for one edited formula, on a sheet of a few hundred bands.
    #[test]
    fn an_undo_of_a_formula_edit_decodes_only_the_band_it_reads() {
        let mut s = fresh();
        fill(&mut s, 1, 20_000);
        formulas(&mut s, 1, 20_000);
        let before = saved_sha(&mut s);
        s.execute("cell.set", json!({"cell": "F1", "input": "=B1+C1"})).unwrap();
        let edited = v(&s, "F1");
        assert!(compress_latest(&mut s), "the step is spilled");
        s.execute("edit.undo", json!({})).unwrap();
        {
            let d = s.doc().expect("a document");
            assert_eq!(d.calc.last_recalc_cells, 0);
            assert_eq!(d.calc.last_restore_cells, Some(1), "one cell's formula changed, and the step recorded it");
            let sheet = d.wb.active().expect("a sheet");
            assert!(sheet.cells.paged_band_count() > 0, "the restored workbook is paged");
            let stats = sheet.cells.page_cache_stats().expect("a page cache");
            assert_eq!(stats.misses, 1, "one band decoded for the one cell read: {stats:?}");
        }
        // Row 1 of the fixture: B=1, C=1, D=1.5, so =B1*C1+D1 is 2.5 — the value the edit replaced.
        assert_eq!(v(&s, "F1"), Value::from(2.5), "the formula the edit replaced");
        assert_eq!(saved_sha(&mut s), before, "and the file is the one the pre-edit save wrote");
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(v(&s, "F1"), edited);
    }

    /// An edit written into the workbook an undo restored — a paged one — is undone and redone like
    /// any other: the materialized band comes back live, the step after it compares the two versions
    /// band by band across the page, and the undo of that step needs no rebuild.
    #[test]
    fn an_edit_into_the_restored_paged_workbook_is_undone_and_redone() {
        let mut s = fresh();
        fill(&mut s, 1, 2_000);
        formulas(&mut s, 1, 2_000);
        s.execute("cell.set", json!({"cell": "B1", "input": "5"})).unwrap();
        assert!(compress_latest(&mut s));
        s.execute("edit.undo", json!({})).unwrap();
        let live = s.doc().expect("a document").wb.active().expect("a sheet").cells.paged_band_count();
        assert!(live > 0, "the live workbook is the paged snapshot");
        // A write into a band that is still a page: it has to come back before it is written.
        s.execute("cell.set", json!({"cell": "C1", "input": "99"})).unwrap();
        assert_eq!(v(&s, "C1"), Value::from(99.0));
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(s.doc().expect("a document").calc.last_recalc_cells, 0);
        assert_eq!(v(&s, "C1"), Value::from(1.0), "the edit is taken back");
        assert_eq!(v(&s, "B1"), Value::from(1.0));
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(v(&s, "C1"), Value::from(99.0), "and comes back");
        assert_eq!(v(&s, "B1"), Value::from(1.0));
    }
}
#[test]
fn a_large_parameter_is_journalled_without_its_bytes() {
    // A file.open from base64 carries the whole workbook: one such entry held ~94 MB alive for
    // the reference workbook. The entry keeps the fact and the size, not the bytes.
    let mut s = Session::new();
    let mut csv = String::from("a,b\n");
    for i in 0..20_000 {
        csv.push_str(&format!("{i},{}\n", i * 2));
    }
    assert!(csv.len() > 100_000);
    let b64 = crate::io::base64_encode(csv.as_bytes());
    s.execute("file.open", json!({"name": "big.csv", "base64": b64})).expect("open");
    let (id, params) = s.journal.last().cloned().expect("the open is journaled");
    assert_eq!(id, "file.open");
    let kept = params["base64"].as_str().expect("the param is still there");
    assert!(kept.starts_with("<omitted: "), "{kept}");
    assert!(kept.ends_with(" chars>"), "{kept}");
    assert!(s.journal_bytes < crate::JOURNAL_MAX_BYTES, "one open cannot blow the budget: {}", s.journal_bytes);
    // The document opened; only replay of that entry would need the bytes again.
    assert_eq!(s.doc().expect("a document").wb.active().expect("a sheet").used_range().map(|r| r.height()), Some(20_001));
}

#[test]
fn journal_params_keep_short_strings_and_drop_only_the_huge_ones() {
    let small = json!({"path": "book.xlsx", "sheet": "Data", "rows": [["a", "b"], ["c", "d"]]});
    assert_eq!(crate::cmd::journal_params(small.clone()), small, "ordinary params move through untouched");
    let long = "x".repeat(crate::cmd::JOURNAL_MAX_STRING + 1);
    let p = crate::cmd::journal_params(json!({"name": "big.xlsx", "base64": long, "nested": {"values": [long]}}));
    assert_eq!(p["name"], json!("big.xlsx"));
    assert!(p["base64"].as_str().expect("string").starts_with("<omitted: "));
    assert!(p["nested"]["values"][0].as_str().expect("string").starts_with("<omitted: "), "any depth");
    // A secret is still removed, not boxed.
    let p = crate::cmd::journal_params(json!({"password": "hunter2", "name": "a"}));
    assert!(p.get("password").is_none());
}

/// The journal entry for an ordinary bulk edit keeps its params intact: the by-value
/// `journal_params` moves such a tree instead of rebuilding it, and the entry's byte count
/// is still the serialization `to_vec` would have produced.
#[test]
fn the_journal_keeps_a_small_bulk_values_entry_intact() {
    let mut s = s();
    s.execute("range.setValues", json!({"range": "A1", "values": [[1, 2], [3, 4]]})).unwrap();
    let (id, params) = s.journal.last().cloned().expect("the edit is journaled");
    assert_eq!(id, "range.setValues");
    assert_eq!(params["range"], json!("A1"));
    assert_eq!(params["values"], json!([[1, 2], [3, 4]]), "nothing was dropped or boxed");
    assert!(s.journal_bytes > 0, "the entry's bytes were counted as they were written");
    assert_eq!(v(&s, "B2"), Value::Number(4.0));
}
/// The soak's four-step repro (CELLA_FUZZ_SEEDS=8 CELLA_FUZZ_STEPS=150, seed 2, shrunk): Remove
/// Duplicates compacts the rows of its range, which moves the formulas that sit inside it. A moved
/// formula must keep the references its own text names - its shape holds relative references as
/// offsets from the cell it was interned at, so a stale one resolved somewhere else and the cell
/// showed #REF! in memory while the file, which only ever holds the text, calculated 0 on reload.
#[test]
fn a_row_compacted_by_remove_duplicates_keeps_the_references_its_text_names() {
    let mut s = Session::new();
    let run = |s: &mut Session, id: &str, p: serde_json::Value| -> serde_json::Value { s.execute(id, p).unwrap_or_else(|e| panic!("{id}: {e}")) };
    run(&mut s, "file.new", json!({"sample": "grades"}));
    run(&mut s, "home.insertSheet", json!({"before": 3, "name": "Data"}));
    run(&mut s, "range.setValues", json!({"range": "J11", "values": [[true], ["=XLOOKUP(D15,G1:G20,G1:G20)"], ["#N/A"], [""]]}));
    run(
        &mut s,
        "range.setValues",
        json!({"range": "K8", "values": [[128, null, ""], ["=SEQUENCE(4,3)", "22%", "=SUM(my_list)"], ["134", "TRUE", "=SORT(I19:J19)"], ["='Sheet1'!E9*2", "64.56", "=INDIRECT(\"C22\")"]]}),
    );
    run(&mut s, "data.removeDuplicates", json!({"header": false, "range": "G7:J14"}));
    // The XLOOKUP was written at J11 and the compaction moved it up to J10.
    let at = cella_core::CellRef::new(9, 9);
    let read = |wb: &cella_model::Workbook| {
        wb.sheets.iter().find(|x| x.name == "Data").and_then(|x| x.cells.get(at)).map(|c| (c.formula.as_ref().and_then(|f| f.text_at(at)), c.value))
    };
    let before = read(&s.doc().expect("a document").wb);
    assert_eq!(before.as_ref().map(|(f, _)| f.as_deref()), Some(Some("XLOOKUP(D15,G1:G20,G1:G20)")));
    let bytes = crate::io::save_bytes(&s.doc().expect("a document").wb, "dupes.xlsx").expect("save");
    let (mut back, _) = crate::io::open_bytes("dupes.xlsx", &bytes).expect("open");
    cella_calc::recalc::Calc::new().recalc_all(&mut back);
    assert_eq!(before, read(&back), "the cell changed across a save and a reload");
}

/// The release queue behind the history budget (see `DocState::defer_release`): an evicted
/// step leaves its stack the moment the budget decides to drop it — as it always did — and
/// the `free()` of its snapshot moves off the evicting command onto later cheap commands (one
/// a command), the host's idle drain (`Session::release_deferred`), or the document closing.
/// Nothing undo or redo can reach changes, the queue cannot grow without bound, and the memory
/// report gives the bytes that wait their own line.
mod deferred_release {
    use cella_core::Value;
    use serde_json::json;

    use super::{s, v};
    use crate::{PENDING_RELEASE_MAX, Session};

    fn edits(s: &mut Session, n: usize) {
        for i in 0..n {
            s.execute("cell.set", json!({"cell": format!("A{}", i + 1), "input": (i + 1).to_string()})).unwrap();
        }
    }

    fn pending(s: &Session) -> usize {
        s.doc().expect("document").pending_release.len()
    }

    /// However many evicted steps arrive, at most `PENDING_RELEASE_MAX` wait, and the room for
    /// a new one is made by releasing the cheapest — never by growing.
    #[test]
    fn the_release_queue_stays_bounded_however_many_steps_arrive() {
        let mut s = s();
        edits(&mut s, 6);
        let mut arrived = 0;
        {
            let d = s.doc_mut().expect("document");
            while let Some(entry) = d.undo.pop() {
                d.defer_release(vec![entry]);
                arrived += 1;
            }
        }
        assert!(arrived > PENDING_RELEASE_MAX, "{arrived} steps arrived");
        assert_eq!(pending(&s), PENDING_RELEASE_MAX, "the queue is bounded");
    }

    /// Undo, redo and the undoable edits never pay a deferred release; the cheap commands a
    /// session runs between its edits take the waiting steps one at a time.
    #[test]
    fn only_cheap_commands_release_the_waiting_steps() {
        let mut s = s();
        edits(&mut s, 3);
        {
            let d = s.doc_mut().expect("document");
            let evicted: Vec<_> = (0..2).map(|_| d.undo.pop().expect("a step")).collect();
            d.defer_release(evicted);
        }
        assert_eq!(pending(&s), 2);
        s.execute("cell.set", json!({"cell": "B9", "input": "1"})).unwrap();
        assert_eq!(pending(&s), 2, "an edit pays no release");
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(pending(&s), 2, "undo pays no release");
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!(pending(&s), 2, "redo pays no release");
        s.execute("selection.set", json!({"cell": "A1"})).unwrap();
        assert_eq!(pending(&s), 1, "a cheap command releases one waiting step");
        s.execute("cell.get", json!({"cell": "A1"})).unwrap();
        assert_eq!(pending(&s), 0, "and the next one takes the rest");
    }

    /// A step the budget dropped is out of both stacks' reach whether its memory is gone or
    /// waiting: undoing and redoing the steps that stayed is exact either way, and the
    /// waiting step is never handed back by either command.
    #[test]
    fn undo_and_redo_are_exact_while_a_release_waits() {
        let mut s = s();
        edits(&mut s, 3);
        {
            let d = s.doc_mut().expect("document");
            let oldest = d.undo.remove(0);
            d.defer_release(vec![oldest]);
        }
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!((v(&s, "A1"), v(&s, "A2"), v(&s, "A3")), (Value::from(1.0), Value::from(2.0), Value::Empty));
        s.execute("edit.undo", json!({})).unwrap();
        // The two steps that stayed undo exactly — and the dropped oldest stays behind the
        // budget's decision, as it was before the queue existed: the start state, all empty,
        // is no longer reachable, only the two edits that remained.
        assert_eq!((v(&s, "A1"), v(&s, "A2"), v(&s, "A3")), (Value::from(1.0), Value::Empty, Value::Empty));
        assert!(s.doc().expect("document").undo.is_empty());
        assert_eq!(pending(&s), 1, "the waiting step was not released or restored");
        s.execute("edit.redo", json!({})).unwrap();
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!((v(&s, "A1"), v(&s, "A2"), v(&s, "A3")), (Value::from(1.0), Value::from(2.0), Value::from(3.0)));
        assert!(s.doc().expect("document").redo.is_empty());
        assert_eq!(pending(&s), 1);
    }

    /// The memory report gives the waiting steps their own line: the same steps are still
    /// counted (heap the document holds is never hidden), but the undo line no longer moves
    /// with a queue that is not undo.
    #[test]
    fn the_memory_report_gives_the_waiting_steps_their_own_line() {
        let mut s = s();
        edits(&mut s, 3);
        let before = s.memory_report();
        assert_eq!(before.pending_release, 0, "nothing waits yet");
        {
            // Two steps fit the queue; a third would be released inline, which the bounded
            // test covers.
            let d = s.doc_mut().expect("document");
            let evicted: Vec<_> = (0..2).map(|_| d.undo.pop().expect("a step")).collect();
            d.defer_release(evicted);
        }
        let waiting = s.memory_report();
        assert!(waiting.pending_release > 0, "the waiting steps are on the heap and counted");
        assert!(waiting.undo < before.undo, "they left the undo stack");
        assert_eq!(waiting.undo.saturating_add(waiting.pending_release), before.undo, "the same steps, measured the same, on a line of their own");
        assert_eq!(waiting.total, before.total, "the total still counts them");
        // A cheap command releases one, and the report follows it out of the queue.
        s.execute("selection.set", json!({"cell": "A1"})).unwrap();
        assert!(s.memory_report().pending_release < waiting.pending_release, "one waiting step left the heap");
    }

    /// The idle drain empties the queue, returns what the report showed waiting, and is free to
    /// call again: that is what a frame loop does every frame it has something to do.
    #[test]
    fn the_idle_drain_empties_the_queue_and_returns_its_bytes() {
        let mut s = s();
        edits(&mut s, 3);
        let charged: usize = {
            let d = s.doc_mut().expect("document");
            let evicted: Vec<_> = (0..2).map(|_| d.undo.pop().expect("a step")).collect();
            let charged = evicted.iter().fold(0usize, |sum, entry| sum.saturating_add(entry.retained_bytes));
            d.defer_release(evicted);
            charged
        };
        assert!(s.has_pending_release());
        let before = s.memory_report();
        assert!(before.pending_release > 0);
        // The budget's charge was measured when the step was pushed; the queue line is measured
        // against the live workbook now, and the drain returns that second figure.
        assert!(charged > 0, "the budget charged the evicted steps");
        assert_eq!(s.release_deferred(), before.pending_release, "the bytes the report showed waiting come back");
        assert!(!s.has_pending_release(), "the queue is empty");
        assert_eq!(pending(&s), 0);
        let after = s.memory_report();
        assert_eq!(after.pending_release, 0, "the report's queue line is zero");
        assert_eq!(before.total, after.total.saturating_add(before.pending_release), "the total drops by exactly the queue line");
        assert_eq!(s.release_deferred(), 0, "nothing waits any more, and asking is free");
        assert_eq!(Session::new().release_deferred(), 0, "a session with no document is safe to drain");
        assert!(!Session::new().has_pending_release());
    }

    /// Releasing the waiting memory changes nothing undo or redo can reach: the dropped step
    /// was already behind the budget, and what stayed still steps back and forward exactly.
    #[test]
    fn undo_and_redo_are_exact_after_an_idle_release() {
        let mut s = s();
        edits(&mut s, 3);
        {
            let d = s.doc_mut().expect("document");
            let oldest = d.undo.remove(0);
            d.defer_release(vec![oldest]);
        }
        assert!(s.release_deferred() > 0);
        assert!(!s.has_pending_release());
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!((v(&s, "A1"), v(&s, "A2"), v(&s, "A3")), (Value::from(1.0), Value::from(2.0), Value::Empty));
        s.execute("edit.undo", json!({})).unwrap();
        // As while it was only waiting: the two steps that stayed undo exactly, and the dropped
        // oldest stays dropped — the release decided nothing, it only freed bytes.
        assert_eq!((v(&s, "A1"), v(&s, "A2"), v(&s, "A3")), (Value::from(1.0), Value::Empty, Value::Empty));
        assert!(s.doc().expect("document").undo.is_empty());
        s.execute("edit.redo", json!({})).unwrap();
        s.execute("edit.redo", json!({})).unwrap();
        assert_eq!((v(&s, "A1"), v(&s, "A2"), v(&s, "A3")), (Value::from(1.0), Value::from(2.0), Value::from(3.0)));
        assert!(s.doc().expect("document").redo.is_empty());
    }
}
