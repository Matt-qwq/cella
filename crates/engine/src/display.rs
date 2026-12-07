//! A cell's displayed text and the number-format helpers around it.
//!
//! The model owns this now (`cella_model::display`): the filter criteria and a file's read had
//! to format a cell the same way the grid does, and the model is the only layer both can see.
//! Re-exported here so the engine's call sites keep their `crate::display::…` path.

pub use cella_model::display::*;

#[cfg(test)]
mod tests {
    use super::stats;
    use cella_core::RangeRef;
    use serde_json::json;

    fn session(cells: &[(&str, &str)]) -> crate::Session {
        let mut s = crate::Session::default();
        s.new_workbook();
        for (cell, input) in cells {
            s.execute("cell.set", json!({"cell": cell, "input": input})).expect("cell.set");
        }
        s
    }

    fn r(a: &str) -> RangeRef {
        RangeRef::parse(a).expect("a range")
    }

    #[test]
    fn overlapping_areas_count_a_shared_cell_once() {
        // Two areas that overlap still need the `seen` set; disjoint ones skip it (the fast path).
        let s = session(&[("A1", "1"), ("A2", "2"), ("A3", "4")]);
        let d = s.doc().expect("a document");
        let sh = d.wb.sheet(0).expect("a sheet");
        let st = stats(sh, &[r("A1:A2"), r("A2:A3")]);
        assert_eq!(st.count, 3, "A2 lies in both areas and counts once");
        assert_eq!(st.sum, 7.0);
        let st = stats(sh, &[r("A1:A1"), r("A3:A3")]);
        assert_eq!(st.count, 2);
        assert_eq!(st.sum, 5.0);
        assert_eq!(st.min, 1.0);
        assert_eq!(st.max, 4.0);
        assert_eq!(st.average, Some(2.5));
    }

    #[test]
    fn a_hidden_row_is_left_out_of_the_statistics() {
        let mut s = session(&[("A1", "1"), ("A2", "2"), ("B1", "10")]);
        s.execute("home.hideRows", json!({"rows": "2"})).expect("hide row 2");
        let d = s.doc().expect("a document");
        let sh = d.wb.sheet(0).expect("a sheet");
        let st = stats(sh, &[r("A1:B2")]);
        assert_eq!(st.count, 2, "row 2 is hidden on both columns");
        assert_eq!(st.sum, 11.0);
        assert_eq!(st.min, 1.0);
    }
}
