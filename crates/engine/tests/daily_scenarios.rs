//! Daily-work scenarios (batch 1): end-to-end command sequences on a few hundred
//! synthetic rows, each closed by a whole-table final-state assertion instead of a
//! single-cell spot check. Scenarios 1, 3 and 5 chain the filtered-range rules the
//! `fill_filtered` / `clear_filtered` / `copy_paste_filtered` suites pin one command
//! at a time (fill, delete-rows and copy must all skip filter-hidden rows, and the
//! composed workflow must still land every value on its own row). Scenario 2 adds
//! formula fill, paste-as-values, sort, header formatting and an XLSX save/reopen
//! round-trip; scenario 4 is the cross-sheet lookup-and-fix loop. Saving/reopening
//! is only exercised in scenario 2 to keep the suite fast.
//!
//! Batch 2 (scenarios 6-10) keeps the same shape on everyday chores the first batch
//! did not chain together: a SUMIF/COUNTIFS department summary that follows a detail
//! edit through an XLSX round-trip, dedupe then sort and total, an XLOOKUP/IFNA
//! reconciliation that clears once the missing codes are keyed in, a text paste whose
//! number- and date-looking fields only become numbers through VALUE (plus the
//! Convert to Number column command for the plain numbers), and an undo/redo stack
//! walk checked cell-for-cell against a session that took the direct route.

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

// --------------------------------------------------------------- scenario 6

/// Department summary that follows the detail: SUMIF totals and COUNTIFS counts per
/// department over a 300-row detail table, one detail amount changed, then the whole
/// workbook saved to XLSX and reopened. The summary (and every detail row) must read
/// the same after the round-trip.
#[test]
fn dept_summary_save_reopen() {
    const DEPTS: [&str; 4] = ["销售部", "技术部", "财务部", "人事部"];
    let dept = |i: u32| DEPTS[((i - 1) % 4) as usize];
    let amount0 = |i: u32| ((i * 37) % 500 + 1) as i64;
    // amounts[k] is the current amount of data row k + 1; the edit below mutates it.
    let mut amounts: Vec<i64> = (1..=DATA_ROWS).map(amount0).collect();

    let mut s = new_session();
    run(&mut s, "sheet.rename", json!({"name": "明细"}));
    let mut rows: Vec<Json> = vec![json!(["部门", "金额"])];
    for i in 1..=DATA_ROWS {
        rows.push(json!([dept(i), amount0(i)]));
    }
    run(&mut s, "range.setValues", json!({"range": "A1", "values": rows}));
    run(&mut s, "home.insertSheet", json!({"name": "汇总"}));
    run(&mut s, "sheet.activate", json!({"sheet": "汇总"}));

    let mut summary: Vec<Json> = vec![json!(["部门", "总金额", "大额笔数"])];
    for d in DEPTS {
        summary.push(json!([d, null, null]));
    }
    run(&mut s, "range.setValues", json!({"range": "A1", "values": summary}));
    run(&mut s, "cell.set", json!({"cell": "B2", "input": "=SUMIF(明细!$A$2:$A$301,$A2,明细!$B$2:$B$301)"}));
    run(&mut s, "selection.set", json!({"range": "B2:B5"}));
    run(&mut s, "edit.fillDown", json!({}));
    run(&mut s, "cell.set", json!({"cell": "C2", "input": "=COUNTIFS(明细!$A$2:$A$301,$A2,明细!$B$2:$B$301,\">200\")"}));
    run(&mut s, "selection.set", json!({"range": "C2:C5"}));
    run(&mut s, "edit.fillDown", json!({}));
    run(&mut s, "formulas.calculateNow", json!({}));

    let check_summary = |s: &Session, amounts: &[i64], stage: &str| {
        for (k, h) in ["部门", "总金额", "大额笔数"].iter().enumerate() {
            let cell = a1(["A", "B", "C"][k], 1);
            assert_eq!(value_on(s, "汇总", &cell), Value::Text((*h).into()), "{stage}: summary header {cell}");
        }
        for (k, d) in DEPTS.iter().enumerate() {
            let row = k as u32 + 2;
            let mut total = 0i64;
            let mut big = 0i64;
            for i in 1..=DATA_ROWS {
                if dept(i) == *d {
                    let v = amounts[(i - 1) as usize];
                    total += v;
                    if v > 200 {
                        big += 1;
                    }
                }
            }
            assert_eq!(value_on(s, "汇总", &a1("A", row)), Value::Text((*d).into()), "{stage}: row {row} department");
            assert_eq!(value_on(s, "汇总", &a1("B", row)), Value::Number(total as f64), "{stage}: row {row} SUMIF total");
            assert_eq!(value_on(s, "汇总", &a1("C", row)), Value::Number(big as f64), "{stage}: row {row} COUNTIFS count");
        }
    };
    check_summary(&s, &amounts, "before edit");

    // One detail amount changes (data row 1: 销售部, 38 -> 9999); the summary follows.
    amounts[0] = 9999;
    run(&mut s, "sheet.activate", json!({"sheet": "明细"}));
    run(&mut s, "cell.set", json!({"cell": "B2", "input": "9999"}));
    run(&mut s, "formulas.calculateNow", json!({}));
    run(&mut s, "sheet.activate", json!({"sheet": "汇总"}));
    check_summary(&s, &amounts, "after edit");

    // Save to XLSX, reopen, recalculate like opening does, and compare both sheets.
    let wb = (*s.doc().expect("document").wb).clone();
    let bytes = io::save_bytes(&wb, "dept_summary.xlsx").expect("save xlsx");
    let (mut back, _) = io::open_bytes("dept_summary.xlsx", &bytes).expect("reopen xlsx");
    Calc::new().recalc_all(&mut back);
    assert_eq!(back.sheets.len(), 2, "reopened workbook sheet count");

    let summary_sheet = back.sheets.iter().find(|x| x.name == "汇总").expect("summary sheet after reopen");
    for (k, d) in DEPTS.iter().enumerate() {
        let row = k as u32 + 2;
        let mut total = 0i64;
        let mut big = 0i64;
        for i in 1..=DATA_ROWS {
            if dept(i) == *d {
                let v = amounts[(i - 1) as usize];
                total += v;
                if v > 200 {
                    big += 1;
                }
            }
        }
        assert_eq!(
            summary_sheet.value(CellRef::parse(&a1("B", row)).expect("cell ref")),
            Value::Number(total as f64),
            "after reopen: row {row} SUMIF total"
        );
        assert_eq!(
            summary_sheet.value(CellRef::parse(&a1("C", row)).expect("cell ref")),
            Value::Number(big as f64),
            "after reopen: row {row} COUNTIFS count"
        );
    }
    let detail_sheet = back.sheets.iter().find(|x| x.name == "明细").expect("detail sheet after reopen");
    for i in 1..=DATA_ROWS {
        let r = i + 1;
        assert_eq!(
            detail_sheet.value(CellRef::parse(&a1("A", r)).expect("cell ref")),
            Value::Text(dept(i).into()),
            "after reopen: detail row {r} department"
        );
        assert_eq!(
            detail_sheet.value(CellRef::parse(&a1("B", r)).expect("cell ref")),
            Value::Number(amounts[(i - 1) as usize] as f64),
            "after reopen: detail row {r} amount"
        );
    }
}

// --------------------------------------------------------------- scenario 7

/// Clean an imported block: 300 rows holding each of 100 documents three times.
/// Remove Duplicates over the whole block (header kept, every column compared), sort
/// by amount descending, then a SUM total row. The final table is exactly the 100
/// unique rows in amount order plus the total, with nothing past it.
#[test]
fn dedupe_and_total() {
    const UNIQUE: u32 = 100;
    // 37 is coprime with 100, so the amounts are a permutation of 10, 20, ..., 1000:
    // the descending sort has one exact expected order.
    let amount = |i: u32| (((i * 37) % UNIQUE) + 1) as i64 * 10;
    let name = |i: u32| format!("单据{i:03}");

    let mut rows: Vec<Json> = vec![json!(["编号", "名称", "金额"])];
    for _copy in 0..3 {
        for i in 1..=UNIQUE {
            rows.push(json!([i, name(i), amount(i)]));
        }
    }

    let mut s = new_session();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": rows}));
    run(&mut s, "data.removeDuplicates", json!({"range": "A1:C301", "header": true}));

    // After dedupe: the 100 first occurrences in their original order, nothing below.
    for (k, h) in ["编号", "名称", "金额"].iter().enumerate() {
        let cell = a1(["A", "B", "C"][k], 1);
        assert_eq!(value(&s, &cell), Value::Text((*h).into()), "header {cell} survives dedupe");
    }
    for k in 0..UNIQUE {
        let i = k + 1;
        let r = k + 2;
        assert_eq!(value(&s, &a1("A", r)), Value::Number(i as f64), "deduped row {r} keeps first occurrence {i}");
        assert_eq!(value(&s, &a1("B", r)), Value::Text(name(i).into()), "deduped row {r} name");
        assert_eq!(value(&s, &a1("C", r)), Value::Number(amount(i) as f64), "deduped row {r} amount");
    }
    assert_eq!(value(&s, "A102"), Value::Empty, "no duplicate block left at row 102");
    assert_eq!(value(&s, "C102"), Value::Empty, "no duplicate amount left at row 102");

    run(&mut s, "data.sort", json!({"range": "A1:C101", "header": true, "keys": [{"column": "C", "order": "desc"}]}));
    run(&mut s, "cell.set", json!({"cell": "A102", "input": "合计"}));
    run(&mut s, "cell.set", json!({"cell": "C102", "input": "=SUM(C2:C101)"}));
    run(&mut s, "formulas.calculateNow", json!({}));

    let mut expected: Vec<u32> = (1..=UNIQUE).collect();
    expected.sort_by_key(|&i| std::cmp::Reverse(amount(i)));
    let total: i64 = (1..=UNIQUE).map(amount).sum();
    for (k, i) in expected.iter().enumerate() {
        let r = k as u32 + 2;
        assert_eq!(value(&s, &a1("A", r)), Value::Number(*i as f64), "sorted row {r} keeps its document {i}");
        assert_eq!(value(&s, &a1("B", r)), Value::Text(name(*i).into()), "sorted row {r} name");
        assert_eq!(value(&s, &a1("C", r)), Value::Number(amount(*i) as f64), "sorted row {r} amount descends");
    }
    assert_eq!(value(&s, "A102"), Value::Text("合计".into()), "total row label");
    assert_eq!(value(&s, "B102"), Value::Empty, "total row holds no document name");
    assert_eq!(value(&s, "C102"), Value::Number(total as f64), "total equals the sum of the deduped rows");
    assert_eq!(value(&s, "A103"), Value::Empty, "nothing past the total row");
    assert_eq!(value(&s, "C103"), Value::Empty, "no duplicate residue past the total row");
}

// --------------------------------------------------------------- scenario 8

/// Reconcile missing prices: each main row looks its code up on the price sheet with
/// XLOOKUP inside IFNA, so unknown codes read 缺. Filter down to the 缺 rows and count
/// them, key the missing codes onto the price sheet, recalculate, and every row must
/// then hold its price with no 缺 left.
#[test]
fn reconcile_missing() {
    const PRESENT: u32 = 90;
    const ALL_CODES: u32 = 100;
    let code = |i: u32| format!("CP{i:03}");
    let price = |i: u32| if i <= PRESENT { (100 + i) as i64 } else { (500 + i) as i64 };

    let mut s = new_session();
    run(&mut s, "sheet.rename", json!({"name": "主表"}));
    run(&mut s, "home.insertSheet", json!({"name": "查找表"}));
    run(&mut s, "sheet.activate", json!({"sheet": "查找表"}));
    let mut lookup: Vec<Json> = vec![json!(["编码", "单价"])];
    for i in 1..=PRESENT {
        lookup.push(json!([code(i), price(i)]));
    }
    run(&mut s, "range.setValues", json!({"range": "A1", "values": lookup}));

    run(&mut s, "sheet.activate", json!({"sheet": "主表"}));
    let mut main_rows: Vec<Json> = vec![json!(["订单号", "编码", "查价"])];
    for r in 0..DATA_ROWS {
        let i = r % ALL_CODES + 1;
        main_rows.push(json!([format!("ORD{:03}", r + 1), code(i), null]));
    }
    run(&mut s, "range.setValues", json!({"range": "A1", "values": main_rows}));
    run(&mut s, "cell.set", json!({"cell": "C2", "input": "=IFNA(XLOOKUP($B2,查找表!$A$2:$A$101,查找表!$B$2:$B$101),\"缺\")"}));
    run(&mut s, "selection.set", json!({"range": "C2:C301"}));
    run(&mut s, "edit.fillDown", json!({}));
    run(&mut s, "formulas.calculateNow", json!({}));

    // Codes 91..=100 are on no price row: 10 per 100-row cycle, 30 rows in all.
    let mut missing = 0u32;
    for r in 0..DATA_ROWS {
        let i = r % ALL_CODES + 1;
        let row = r + 2;
        assert_eq!(value_on(&s, "主表", &a1("A", row)), Value::Text(format!("ORD{:03}", r + 1).into()), "row {row} order id");
        assert_eq!(value_on(&s, "主表", &a1("B", row)), Value::Text(code(i).into()), "row {row} code");
        if i <= PRESENT {
            assert_eq!(value_on(&s, "主表", &a1("C", row)), Value::Number(price(i) as f64), "row {row} priced from the lookup sheet");
        } else {
            assert_eq!(value_on(&s, "主表", &a1("C", row)), Value::Text("缺".into()), "row {row} marked missing");
            missing += 1;
        }
    }
    assert_eq!(missing, 30, "codes 91..=100 miss 10 rows per cycle");

    // Filter to the 缺 rows: exactly those 30 stay visible.
    filter_keep(&mut s, "A1:C301", "C", &["缺"]);
    let visible = {
        let sh = s.doc().expect("document").wb.active().expect("sheet");
        (1..=DATA_ROWS).filter(|&r| !sh.is_row_filtered(r)).count()
    };
    assert_eq!(visible, 30, "the filter keeps exactly the missing rows");
    run(&mut s, "data.clearFilter", json!({}));

    // Key the ten missing codes onto the price sheet (rows 92..=101) and recalculate.
    run(&mut s, "sheet.activate", json!({"sheet": "查找表"}));
    let mut missing_codes: Vec<Json> = Vec::new();
    for i in (PRESENT + 1)..=ALL_CODES {
        missing_codes.push(json!([code(i), price(i)]));
    }
    run(&mut s, "range.setValues", json!({"range": "A92", "values": missing_codes}));
    run(&mut s, "formulas.calculateNow", json!({}));
    run(&mut s, "sheet.activate", json!({"sheet": "主表"}));

    let mut missing = 0u32;
    for r in 0..DATA_ROWS {
        let i = r % ALL_CODES + 1;
        let row = r + 2;
        assert_eq!(value_on(&s, "主表", &a1("C", row)), Value::Number(price(i) as f64), "row {row} priced after the补录");
        if value_on(&s, "主表", &a1("C", row)) == Value::Text("缺".into()) {
            missing += 1;
        }
    }
    assert_eq!(missing, 0, "no missing mark survives the补录");
    assert_eq!(value_on(&s, "主表", "C92"), Value::Number(price(91) as f64), "first previously-missing row (CP091) now priced");
    assert_eq!(value_on(&s, "主表", "C2"), Value::Number(price(1) as f64), "neighbouring rows keep their price");
}

// --------------------------------------------------------------- scenario 9

/// Import text, then convert: tab-separated text (the clipboard shape edit.paste
/// takes) lands with the amount and date columns preformatted as Text, so number- and
/// date-looking fields stay text. VALUE columns turn both back into numbers; the
/// Convert to Number command then does the same job on the amount column itself
/// (it flags plain numbers stored as text, but not date text, so the dates stay
/// text in column C and numeric only through VALUE in column E).
#[test]
fn csv_text_import() {
    fn grouped(n: i64) -> String {
        let digits = n.to_string();
        let mut out = String::new();
        for (k, ch) in digits.chars().enumerate() {
            if k > 0 && (digits.len() - k).is_multiple_of(3) {
                out.push(',');
            }
            out.push(ch);
        }
        out
    }
    // Howard Hinnant's days_from_civil; the Excel serial is the day count from
    // 1899-12-30 (anchored by VALUE("2020-01-01") = 43831 in the functions suite).
    fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
        let ya = if m <= 2 { y - 1 } else { y };
        let era = if ya >= 0 { ya } else { ya - 399 } / 400;
        let yoe = ya - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }
    let amount_parts = |i: u32| -> (f64, String) {
        let whole = ((i * 37) % 9000 + 100) as i64;
        let (frac, frac_text) = if i.is_multiple_of(2) { (0.5f64, "5") } else { (0.25f64, "25") };
        (whole as f64 + frac, format!("{}.{}", grouped(whole), frac_text))
    };
    let date_parts = |i: u32| -> (String, f64) {
        let (y, m, d) = (2026i64, (i % 12 + 1) as i64, (i % 28 + 1) as i64);
        let serial = (days_from_civil(y, m, d) - days_from_civil(1899, 12, 30)) as f64;
        (format!("{y:04}-{m:02}-{d:02}"), serial)
    };

    let mut tsv = String::from("编号\t金额文本\t日期文本\n");
    for i in 1..=DATA_ROWS {
        let (_, amount_text) = amount_parts(i);
        let (date_text, _) = date_parts(i);
        tsv.push_str(&format!("X{i:03}\t{amount_text}\t{date_text}\n"));
    }

    let mut s = new_session();
    // Format the two value columns as Text first, so the paste keeps them as text.
    run(&mut s, "home.numberFormat", json!({"range": "B2:C301", "format": "Text"}));
    run(&mut s, "edit.paste", json!({"at": "A1", "text": tsv}));

    // After the paste every field is text, numbers and dates included.
    for (k, h) in ["编号", "金额文本", "日期文本"].iter().enumerate() {
        let cell = a1(["A", "B", "C"][k], 1);
        assert_eq!(value(&s, &cell), Value::Text((*h).into()), "pasted header {cell}");
    }
    for i in 1..=DATA_ROWS {
        let r = i + 1;
        let (_, amount_text) = amount_parts(i);
        let (date_text, _) = date_parts(i);
        assert_eq!(value(&s, &a1("A", r)), Value::Text(format!("X{i:03}").into()), "row {r} code stays text");
        assert_eq!(value(&s, &a1("B", r)), Value::Text(amount_text.into()), "row {r} amount stored as text");
        assert_eq!(value(&s, &a1("C", r)), Value::Text(date_text.into()), "row {r} date stored as text");
    }

    // VALUE converts both columns; the sources stay text.
    run(&mut s, "cell.set", json!({"cell": "D1", "input": "金额数值"}));
    run(&mut s, "cell.set", json!({"cell": "E1", "input": "日期数值"}));
    run(&mut s, "cell.set", json!({"cell": "D2", "input": "=VALUE(B2)"}));
    run(&mut s, "selection.set", json!({"range": "D2:D301"}));
    run(&mut s, "edit.fillDown", json!({}));
    run(&mut s, "cell.set", json!({"cell": "E2", "input": "=VALUE(C2)"}));
    run(&mut s, "selection.set", json!({"range": "E2:E301"}));
    run(&mut s, "edit.fillDown", json!({}));
    run(&mut s, "formulas.calculateNow", json!({}));
    for i in 1..=DATA_ROWS {
        let r = i + 1;
        let (amount, _) = amount_parts(i);
        let (_, serial) = date_parts(i);
        assert_eq!(value(&s, &a1("D", r)), Value::Number(amount), "row {r} VALUE amount is a number");
        assert_eq!(value(&s, &a1("E", r)), Value::Number(serial), "row {r} VALUE date is the Excel serial");
    }

    // The column command converts the plain-number column in place; date text is
    // not a number stored as text, so column C stays text.
    run(&mut s, "formulas.convertToNumber", json!({"range": "B2:B301"}));
    for i in 1..=DATA_ROWS {
        let r = i + 1;
        let (amount, _) = amount_parts(i);
        let (date_text, serial) = date_parts(i);
        assert_eq!(value(&s, &a1("B", r)), Value::Number(amount), "row {r} amount converted in place");
        assert_eq!(value(&s, &a1("C", r)), Value::Text(date_text.into()), "row {r} date text untouched by convertToNumber");
        assert_eq!(value(&s, &a1("D", r)), Value::Number(amount), "row {r} VALUE amount unchanged");
        assert_eq!(value(&s, &a1("E", r)), Value::Number(serial), "row {r} VALUE date unchanged");
    }
    assert_eq!(value(&s, "F2"), Value::Empty, "nothing past the converted columns");
}

// -------------------------------------------------------------- scenario 10

/// The base table for the undo/redo walk, with the amount of data rows 1 and 2.
fn undo_stack_base() -> (Vec<Json>, i64, i64) {
    const DEPTS: [&str; 3] = ["销售部", "技术部", "财务部"];
    let amount = |i: u32| ((i * 29) % 700 + 1) as i64;
    let mut rows: Vec<Json> = vec![json!(["部门", "金额", "备注"])];
    for i in 1..=DATA_ROWS {
        rows.push(json!([DEPTS[((i - 1) % 3) as usize], amount(i), format!("备注{i}")]));
    }
    (rows, amount(1), amount(2))
}

/// Undo/redo stack: change B2, undo, redo, change B3, undo twice, redo once. The end
/// state must be the base table with only B2 changed — checked cell for cell against
/// a second session that went straight to that state.
#[test]
fn undo_redo_stack() {
    let (rows, base_b2, base_b3) = undo_stack_base();
    let mut s = new_session();
    run(&mut s, "range.setValues", json!({"range": "A1", "values": rows}));

    run(&mut s, "cell.set", json!({"cell": "B2", "input": "1111"}));
    assert_eq!(value(&s, "B2"), Value::Number(1111.0), "B2 changed");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(value(&s, "B2"), Value::Number(base_b2 as f64), "undo takes B2 back");
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(value(&s, "B2"), Value::Number(1111.0), "redo puts B2 back");

    run(&mut s, "cell.set", json!({"cell": "B3", "input": "2222"}));
    assert_eq!(value(&s, "B3"), Value::Number(2222.0), "B3 changed");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(value(&s, "B3"), Value::Number(base_b3 as f64), "first undo takes B3 back");
    assert_eq!(value(&s, "B2"), Value::Number(1111.0), "first undo leaves B2 alone");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(value(&s, "B2"), Value::Number(base_b2 as f64), "second undo takes B2 back");
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(value(&s, "B2"), Value::Number(1111.0), "redo reapplies B2 only");
    assert_eq!(value(&s, "B3"), Value::Number(base_b3 as f64), "B3 stays at its base value");

    // The direct route to the same end state: base table, B2 changed, nothing else.
    let (rows, _, _) = undo_stack_base();
    let mut direct = new_session();
    run(&mut direct, "range.setValues", json!({"range": "A1", "values": rows}));
    run(&mut direct, "cell.set", json!({"cell": "B2", "input": "1111"}));

    for r in 1..=DATA_ROWS + 1 {
        for col in ["A", "B", "C"] {
            let cell = a1(col, r);
            assert_eq!(value(&s, &cell), value(&direct, &cell), "cell {cell} differs between the undo walk and the direct route");
        }
    }
}
