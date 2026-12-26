//! Serde helpers for maps keyed by `CellRef`. JSON object keys must be strings, so the keys are
//! written as `A1`-style text.

use std::collections::BTreeMap;

use cella_core::CellRef;
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub fn serialize<S: Serializer, V: Serialize>(map: &BTreeMap<CellRef, V>, s: S) -> Result<S::Ok, S::Error> {
    s.collect_map(map.iter().map(|(k, v)| (k.a1(), v)))
}

pub fn deserialize<'de, D: Deserializer<'de>, V: Deserialize<'de>>(d: D) -> Result<BTreeMap<CellRef, V>, D::Error> {
    let raw = BTreeMap::<String, V>::deserialize(d)?;
    let mut out = BTreeMap::new();
    for (k, v) in raw {
        let cell = CellRef::parse(&k).ok_or_else(|| D::Error::custom(format!("invalid cell reference `{k}`")))?;
        out.insert(cell, v);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use crate::{Comment, Hyperlink, Sheet};
    use cella_core::CellRef;

    #[test]
    fn external_caches_survive_json_without_target() {
        use crate::{ExternalBook, ExternalCellCache, ExternalSheet, Workbook};
        use cella_core::Value;
        let mut wb = Workbook::new();
        wb.external_books.push(ExternalBook {
            target: "file:///C:/never/opened/Book2.xlsx".into(),
            sheets: vec![ExternalSheet { name: "SrcSheet".into(), cells: vec![(CellRef::new(1, 1), Value::Number(42.0))] }],
        });
        let sheet = std::sync::Arc::make_mut(&mut wb.sheets[0]);
        sheet.external_caches.insert(CellRef::new(0, 0), ExternalCellCache { formula: "'[1]SrcSheet'!$B$2".into(), value: Value::Number(42.0) });
        let json = serde_json::to_string(&wb).expect("serialize");
        assert!(!json.contains("never/opened"), "the external target must not be serialized: {json}");
        let back: Workbook = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.external_books.len(), 1);
        assert_eq!(back.external_books[0].target, "", "the target is not carried by JSON");
        assert_eq!(back.external_books[0].sheets, wb.external_books[0].sheets);
        assert_eq!(back.sheets[0].external_caches, wb.sheets[0].external_caches);
    }

    #[test]
    fn comments_and_hyperlinks_survive_json() {
        let mut s = Sheet::new("S");
        let a1 = CellRef::new(0, 0);
        let c3 = CellRef::new(2, 2);
        s.comments.insert(
            a1,
            Comment {
                author: "Example".into(),
                text: "note".into(),
                replies: vec![("B".into(), "r".into())],
                threaded: true,
                resolved: false,
                visible: false,
                dates: vec![],
                note_box: None,
            },
        );
        s.hyperlinks.insert(c3, Hyperlink { target: "Sheet1!A1".into(), tooltip: Some("jump".into()), display: None, external: false });
        let json = serde_json::to_string(&s).expect("serialize");
        let back: Sheet = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.comments, s.comments);
        assert_eq!(back.hyperlinks, s.hyperlinks);
    }
}
