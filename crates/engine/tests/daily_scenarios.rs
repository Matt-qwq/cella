//! Daily-work scenarios (batch 1): end-to-end command sequences on a few hundred
//! synthetic rows, each closed by a whole-table final-state assertion instead of a
//! single-cell spot check. Scenarios 1, 3 and 5 chain the filtered-range rules the
//! `fill_filtered` / `clear_filtered` / `copy_paste_filtered` suites pin one command
//! at a time (fill, delete-rows and copy must all skip filter-hidden rows, and the
//! composed workflow must still land every value on its own row). Scenario 2 adds
//! formula fill, paste-as-values, sort, header formatting and an XLSX save/reopen
//! round-trip; scenario 4 is the cross-sheet lookup-and-fix loop. Saving/reopening
//! is only exercised in scenario 2 to keep the suite fast.

use cella_engine::Session;
use cella_engine::calc::Calc;
use cella_engine::core::{CellRef, Value};
use cella_engine::io;
use serde_json::{Value as Json, json};

/// Data rows per scenario (Excel rows 2..=DATA_ROWS + 1).
const DATA_ROWS: u32 = 300;

fn run(s: &mut Session, id: &str, params: Json) {
    s.execute(id, params).unwrap_or_else(|e| panic!("{id} failed: {e}"));
}

fn value(s: &Session, cell: &str) -> Value {
    s.doc().expect("document").wb.active().expect("sheet").value(CellRef::parse(cell).expect("cell ref"))
}

fn value_on(s: &Session, sheet: &str, cell: &str) -> Value {
    let wb = &s.doc().expect("document").wb;
    let sh = wb.sheets.iter().find(|x| x.name == sheet).unwrap_or_else(|| panic!("no sheet {sheet}"));
    sh.value(CellRef::parse(cell).expect("cell ref"))
}

fn has_formula(s: &Session, sheet: &str, cell: &str) -> bool {
    let wb = &s.doc().expect("document").wb;
    let sh = wb.sheets.iter().find(|x| x.name == sheet).unwrap_or_else(|| panic!("no sheet {sheet}"));
    sh.cell(CellRef::parse(cell).expect("cell ref")).is_some_and(|c| c.formula.is_some())
}

fn a1(col: &str, row: u32) -> String {
    format!("{col}{row}")
}

/// Turn on AutoFilter and keep only `values` in `column`, the two-step sequence the
/// filtered suites use.
fn filter_keep(s: &mut Session, range: &str, column: &str, values: &[&str]) {
    run(s, "data.filter", json!({"range": range}));
    run(s, "data.filterBy", json!({"column": column, "values": values}));
}

fn new_session() -> Session {
    let mut s = Session::new();
    s.new_workbook();
    s
}

// ---------------------------------------------------------------- scenario 1

/// Clean the visible rows only: filter on 状态, type a mark into the first visible
/// row, Ctrl+D over the whole column, clear the filter. Visible rows carry the new
/// mark; rows the filter hid keep their original per-row value.
#[test]
fn data_cleaning_mark_visible() {
    // i is the 1-based data index (Excel row = i + 1). Every third row is 待处理 and
    // stays visible; the other two statuses are filtered out. Column B starts with a
    // distinct original value per row so a stray fill is obvious.
    let status = |i: u32| match i % 3 {
        1 => "待处理",
        2 => "已完成",
        _ => "已失败",
    };
    let mut rows: Vec<Json> = vec![json!(["状态", "检查标记"])];
    for i in 1..=DATA_ROWS {
        rows.push(json!([status(i), format!("旧标记{i}")]));
    }

    let mut s = new_session();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": rows}));
    filter_keep(&mut s, "A1:B301", "A", &["待处理"]);

    // Precondition: Excel row 2 visible, row 3 filter-hidden (0-based line indices).
    let sh = s.doc().expect("document").wb.active().expect("sheet");
    assert!(!sh.is_row_filtered(1), "the first data row stays visible");
    assert!(sh.is_row_filtered(2), "the second data row is filter-hidden");

    run(&mut s, "cell.set", json!({"cell": "B2", "input": "已核对"}));
    run(&mut s, "selection.set", json!({"range": "B2:B301"}));
    run(&mut s, "edit.fillDown", json!({}));
    run(&mut s, "data.clearFilter", json!({}));

    for i in 1..=DATA_ROWS {
        let r = i + 1;
        assert_eq!(value(&s, &a1("A", r)), Value::Text(status(i).into()), "row {r} status changed");
        let expected = if i % 3 == 1 { "已核对".to_string() } else { format!("旧标记{i}") };
        assert_eq!(value(&s, &a1("B", r)), Value::Text(expected.into()), "row {r} mark");
    }
    assert_eq!(value(&s, "B302"), Value::Empty, "nothing past the data block");
}

// ---------------------------------------------------------------- scenario 2

/// Tidy a report and save it: fill a SUM column under an active filter, paste it
/// back as values, clear the filter, sort, bold the header, then save to XLSX and
/// reopen. The reloaded workbook must hold the same whole table, static values in
/// the formerly-formula column included.
#[test]
fn report_tidy_and_save() {
    const REGIONS: [&str; 5] = ["华东", "华北", "华南", "华西", "华中"];
    // B is a permutation of 1..=300 (37 is coprime with 300), so the sort by B has
    // one exact expected order. E (合计) only exists on 华东 rows: the filter is on
    // while the SUM column is filled and pasted as values, so filtered-out rows
    // never receive it.
    let region = |i: u32| REGIONS[((i - 1) % 5) as usize];
    let b_val = |i: u32| ((i * 37) % 300 + 1) as i64;
    let c_val = |i: u32| (i % 7 + 1) as i64;
    let d_val = |i: u32| (i % 5 + 1) as i64;

    let mut rows: Vec<Json> = vec![json!(["地区", "一月", "二月", "三月", "合计"])];
    for i in 1..=DATA_ROWS {
        rows.push(json!([region(i), b_val(i), c_val(i), d_val(i), null]));
    }

    let mut s = new_session();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": rows}));
    filter_keep(&mut s, "A1:E301", "A", &["华东"]);

    run(&mut s, "cell.set", json!({"cell": "E2", "input": "=SUM(B2:D2)"}));
    run(&mut s, "selection.set", json!({"range": "E2:E301"}));
    run(&mut s, "edit.fillDown", json!({}));

    // Copy the (packed, visible-only) SUM column and paste it back in place as
    // values: visible rows become static numbers, hidden rows stay empty.
    run(&mut s, "selection.set", json!({"range": "E2:E301"}));
    run(&mut s, "edit.copy", json!({}));
    run(&mut s, "edit.pasteSpecial", json!({"what": "values", "at": "E2"}));
    run(&mut s, "data.clearFilter", json!({}));

    // Sort by 一月 descending (unique values, so the final order is exact), then
    // bold the header row.
    run(&mut s, "data.sort", json!({"range": "A1:E301", "header": true, "keys": [{"column": "B", "order": "desc"}]}));
    run(&mut s, "home.bold", json!({"range": "A1:E1"}));

    // Expected final table: the source rows with E present exactly on 华东 rows,
    // ordered by B descending.
    let mut expected: Vec<(String, i64, i64, i64, Option<i64>)> = (1..=DATA_ROWS)
        .map(|i| {
            let e = (region(i) == "华东").then(|| b_val(i) + c_val(i) + d_val(i));
            (region(i).to_string(), b_val(i), c_val(i), d_val(i), e)
        })
        .collect();
    expected.sort_by_key(|x| std::cmp::Reverse(x.1));

    let check = |get: &dyn Fn(&str) -> Value, where_: &str, styles: &dyn Fn(&str) -> u32| {
        let headers = ["地区", "一月", "二月", "三月", "合计"];
        for (k, h) in headers.iter().enumerate() {
            let cell = a1(["A", "B", "C", "D", "E"][k], 1);
            assert_eq!(get(&cell), Value::Text((*h).into()), "{where_}: header {cell}");
            assert_ne!(styles(&cell), 0, "{where_}: header {cell} is not bold-formatted");
        }
        for (k, (reg, b, c, d, e)) in expected.iter().enumerate() {
            let r = k as u32 + 2;
            assert_eq!(get(&a1("A", r)), Value::Text(reg.clone().into()), "{where_}: row {r} 地区");
            assert_eq!(get(&a1("B", r)), Value::Number(*b as f64), "{where_}: row {r} 一月");
            assert_eq!(get(&a1("C", r)), Value::Number(*c as f64), "{where_}: row {r} 二月");
            assert_eq!(get(&a1("D", r)), Value::Number(*d as f64), "{where_}: row {r} 三月");
            match e {
                Some(v) => assert_eq!(get(&a1("E", r)), Value::Number(*v as f64), "{where_}: row {r} 合计"),
                None => assert_eq!(get(&a1("E", r)), Value::Empty, "{where_}: row {r} 合计 must stay empty"),
            }
        }
        assert_eq!(get("A302"), Value::Empty, "{where_}: nothing past the data block");
    };

    let style_of =
        |s: &Session, cell: &str| s.doc().expect("document").wb.active().expect("sheet").style_id(CellRef::parse(cell).expect("cell ref")).0;
    check(&|c| value(&s, c), "before save", &|c| style_of(&s, c));
    // The pasted-as-values column holds no formulas any more, on any row.
    for r in 2..=DATA_ROWS + 1 {
        let sheet = s.doc().expect("document").wb.active().expect("sheet").name.clone();
        assert!(!has_formula(&s, &sheet, &a1("E", r)), "row {r} 合计 still carries a formula after pasteSpecial values");
    }

    // Save to XLSX, reopen, recalculate like opening does, and compare again.
    let wb = (*s.doc().expect("document").wb).clone();
    let bytes = io::save_bytes(&wb, "daily.xlsx").expect("save xlsx");
    let (mut back, _) = io::open_bytes("daily.xlsx", &bytes).expect("reopen xlsx");
    Calc::new().recalc_all(&mut back);
    assert_eq!(back.sheets.len(), 1, "reopened workbook sheet count");
    let back_style = |cell: &str| back.active().expect("sheet").style_id(CellRef::parse(cell).expect("cell ref")).0;
    check(&|c| back.active().expect("sheet").value(CellRef::parse(c).expect("cell ref")), "after reopen", &|c| back_style(c));
    let sheet = back.active().expect("sheet");
    for r in 2..=DATA_ROWS + 1 {
        let cell = sheet.cell(CellRef::parse(&a1("E", r)).expect("cell ref"));
        assert!(cell.is_none_or(|c| c.formula.is_none()), "reopened row {r} 合计 regained a formula");
    }
}

// ---------------------------------------------------------------- scenario 3

/// Bulk-delete the invalid rows: filter 状态 = 作废, select the body rows and delete
/// rows. Deleting on a selection under a filter removes exactly the visible (作废)
/// rows; the surviving rows keep their values and relative order.
#[test]
fn bulk_delete_invalid_rows() {
    // Every fourth row is 作废. B carries the unique source index and C a per-row
    // note, so any reordering or value mix-up shows up in the final whole-table compare.
    let mut rows: Vec<Json> = vec![json!(["状态", "编号", "备注"])];
    for i in 1..=DATA_ROWS {
        let st = if i % 4 == 0 { "作废" } else { "有效" };
        rows.push(json!([st, i, format!("备注{i}")]));
    }
    let remaining: Vec<u32> = (1..=DATA_ROWS).filter(|i| i % 4 != 0).collect();

    let mut s = new_session();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": rows}));
    filter_keep(&mut s, "A1:C301", "A", &["作废"]);

    run(&mut s, "selection.set", json!({"range": "2:301"}));
    run(&mut s, "home.deleteRows", json!({}));
    run(&mut s, "data.clearFilter", json!({}));

    for (k, i) in remaining.iter().enumerate() {
        let r = k as u32 + 2;
        assert_eq!(value(&s, &a1("A", r)), Value::Text("有效".into()), "row {r} must not be 作废");
        assert_eq!(value(&s, &a1("B", r)), Value::Number(*i as f64), "row {r} keeps source row {i}");
        assert_eq!(value(&s, &a1("C", r)), Value::Text(format!("备注{i}").into()), "row {r} note");
    }
    let past = remaining.len() as u32 + 2;
    assert_eq!(value(&s, &a1("A", past)), Value::Empty, "the deleted block left no residue at row {past}");
    assert_eq!(value(&s, &a1("B", past)), Value::Empty, "the deleted block left no residue at row {past}");
}

// ---------------------------------------------------------------- scenario 4

/// Cross-sheet lookup and fix: the main sheet prices each row with XLOOKUP over the
/// lookup sheet. Check the full table after a full recalculation, change one entry
/// on the lookup sheet, recalculate again, and check every main-sheet row follows —
/// the changed price on its rows, the old prices everywhere else.
#[test]
fn cross_sheet_lookup_and_fix() {
    const CODES: u32 = 100;
    let code = |i: u32| format!("CP{i:03}");
    let price = |i: u32| (100 + i) as i64; // code i (1-based) -> lookup row i + 1

    let mut s = new_session();
    run(&mut s, "sheet.rename", json!({"name": "主表"}));
    run(&mut s, "home.insertSheet", json!({"name": "查找表"}));
    run(&mut s, "sheet.activate", json!({"sheet": "查找表"}));

    let mut lookup: Vec<Json> = vec![json!(["编码", "单价"])];
    for i in 1..=CODES {
        lookup.push(json!([code(i), price(i)]));
    }
    run(&mut s, "range.setValues", json!({"range": "A1", "values": lookup}));

    run(&mut s, "sheet.activate", json!({"sheet": "主表"}));
    let mut main_rows: Vec<Json> = vec![json!(["编码", "数量", "单价"])];
    for r in 0..DATA_ROWS {
        let i = r % CODES + 1;
        main_rows.push(json!([code(i), (r % 9 + 1) as i64, null]));
    }
    run(&mut s, "range.setValues", json!({"range": "A1", "values": main_rows}));

    run(&mut s, "cell.set", json!({"cell": "C2", "input": "=XLOOKUP(A2,查找表!$A$2:$A$101,查找表!$B$2:$B$101)"}));
    run(&mut s, "selection.set", json!({"range": "C2:C301"}));
    run(&mut s, "edit.fillDown", json!({}));
    run(&mut s, "formulas.calculateNow", json!({}));

    // Every main row: C2 corresponds to source cycle position 1..=100 repeated.
    let expected = |cycle_pos: u32, changed: Option<(u32, i64)>| -> f64 {
        match changed {
            Some((code_i, p)) if cycle_pos == code_i => p as f64,
            _ => price(cycle_pos) as f64,
        }
    };
    for r in 0..DATA_ROWS {
        let pos = r % CODES + 1;
        let row = r + 2;
        assert_eq!(value_on(&s, "主表", &a1("C", row)), Value::Number(expected(pos, None)), "main row {row} initial price");
    }

    // Change lookup entry CP007 (lookup row 8) from 107 to 999 and recalculate.
    run(&mut s, "sheet.activate", json!({"sheet": "查找表"}));
    run(&mut s, "cell.set", json!({"cell": "B8", "input": "999"}));
    run(&mut s, "formulas.calculateNow", json!({}));
    run(&mut s, "sheet.activate", json!({"sheet": "主表"}));

    let mut hits = 0;
    for r in 0..DATA_ROWS {
        let pos = r % CODES + 1;
        let row = r + 2;
        assert_eq!(value_on(&s, "主表", &a1("C", row)), Value::Number(expected(pos, Some((7, 999)))), "main row {row} after lookup fix");
        if pos == 7 {
            hits += 1;
        }
    }
    assert_eq!(hits, 3, "CP007 appears on main rows 8, 108 and 208");
    assert_eq!(value_on(&s, "主表", "C8"), Value::Number(999.0));
    assert_eq!(value_on(&s, "主表", "C9"), Value::Number(price(8) as f64), "neighbouring rows keep their price");
}

// ---------------------------------------------------------------- scenario 5

/// Copy the filtered result to a new sheet: filter 地区 = 华南, copy the whole
/// visible block (header included), paste it onto a fresh sheet. The new sheet must
/// hold exactly the visible rows, in order, with no filtered-out value packed in.
#[test]
fn copy_filtered_result_to_new_sheet() {
    const REGIONS: [&str; 5] = ["华东", "华北", "华南", "华西", "华中"];
    let region = |i: u32| REGIONS[((i - 1) % 5) as usize];
    let visible = |i: u32| region(i) == "华南";
    let order_id = |i: u32| 10000 + i as i64;
    let amount = |i: u32| ((i * 3) % 500 + 1) as i64;

    let mut rows: Vec<Json> = vec![json!(["地区", "订单号", "金额"])];
    for i in 1..=DATA_ROWS {
        rows.push(json!([region(i), order_id(i), amount(i)]));
    }
    let expected: Vec<u32> = (1..=DATA_ROWS).filter(|&i| visible(i)).collect();

    let mut s = new_session();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": rows}));
    filter_keep(&mut s, "A1:C301", "A", &["华南"]);

    run(&mut s, "selection.set", json!({"range": "A1:C301"}));
    run(&mut s, "edit.copy", json!({}));
    run(&mut s, "home.insertSheet", json!({"name": "导出"}));
    run(&mut s, "sheet.activate", json!({"sheet": "导出"}));
    run(&mut s, "edit.paste", json!({"at": "A1"}));
    let dest = "导出";

    for (k, h) in ["地区", "订单号", "金额"].iter().enumerate() {
        let cell = a1(["A", "B", "C"][k], 1);
        assert_eq!(value_on(&s, dest, &cell), Value::Text((*h).into()), "export header {cell}");
    }
    for (k, i) in expected.iter().enumerate() {
        let r = k as u32 + 2;
        assert_eq!(value_on(&s, dest, &a1("A", r)), Value::Text("华南".into()), "export row {r} is a visible row");
        assert_eq!(value_on(&s, dest, &a1("B", r)), Value::Number(order_id(*i) as f64), "export row {r} keeps source row {i}");
        assert_eq!(value_on(&s, dest, &a1("C", r)), Value::Number(amount(*i) as f64), "export row {r} amount");
    }
    let past = expected.len() as u32 + 2;
    assert_eq!(value_on(&s, dest, &a1("A", past)), Value::Empty, "no extra row packed into the export at row {past}");
    assert_eq!(value_on(&s, dest, &a1("B", past)), Value::Empty, "no filtered-out order id at row {past}");
}
