//! Data Validation list source text: manual comma-separated literals vs a cell reference,
//! and how a stored source reads back into the dialog's fields. Pure UI parsing, no engine call.

use cella_engine::core::RangeRef;

/// Largest number of cells a list reference may cover (matches the dialog's 10000 cap).
const MAX_LIST_CELLS: u64 = 10_000;
/// Excel's list literal limit: the quoted value, UTF-16 code units, up to 255.
const MAX_LIST_LITERAL_UTF16: usize = 255;

/// Parses what the Source field holds into the string the `data.validation` command stores.
///
/// - `manual` (manual list, comma-separated): each comma-separated item is trimmed; empty items,
///   items containing a double quote or a line break, and results over 255 UTF-16 units are
///   refused. Returns the whole list wrapped in one double-quoted literal (`"a,b,c"`).
/// - reference: optional leading `=`; the rest must be exactly one A1 single cell or a one-row /
///   one-column range (no sheet prefix, no name, no formula, no 2-D range, at most 10,000 cells).
///   `$` absolute markers are accepted and kept as written; the returned string has no `=`.
pub(super) fn parse_source(raw: &str, manual: bool) -> Result<String, &'static str> {
    if manual {
        return parse_manual(raw);
    }
    parse_reference(raw)
}

fn parse_manual(raw: &str) -> Result<String, &'static str> {
    // A line break anywhere in the raw text refuses the list up front: checking after the
    // per-item trim would let `a,\nb` slip through, because trim eats the break at the
    // start of the second item.
    if raw.contains('\n') || raw.contains('\r') {
        return Err("The list cannot span more than one line.");
    }
    if raw.trim().is_empty() {
        return Err("Enter a list of values separated by commas.");
    }
    // Accumulate the joined length as we go and refuse past the cap before the oversized
    // item is copied anywhere: a huge pasted Source allocates nothing but its own &str.
    let mut joined = String::new();
    let mut units = 0usize;
    let mut first = true;
    for part in raw.split(',') {
        let item = part.trim();
        if item.is_empty() {
            return Err("The list has an empty item. Remove the extra comma.");
        }
        if item.contains('"') {
            return Err("The list item cannot contain a double quotation mark.");
        }
        let extra = item.encode_utf16().count() + usize::from(!first);
        units = match units.checked_add(extra) {
            Some(u) if u <= MAX_LIST_LITERAL_UTF16 => u,
            _ => return Err("The list is longer than 255 characters."),
        };
        if !first {
            joined.push(',');
        }
        joined.push_str(item);
        first = false;
    }
    Ok(format!("\"{joined}\""))
}

fn parse_reference(raw: &str) -> Result<String, &'static str> {
    let text = raw.trim();
    let text = text.strip_prefix('=').unwrap_or(text).trim();
    if text.is_empty() {
        return Err("Enter a cell or range, such as A1:A5.");
    }
    if text.contains('!') {
        return Err("The list source must be on the same sheet: remove the sheet name.");
    }
    if text.contains(',') || text.contains(' ') {
        return Err("Enter a single cell or one-row or one-column range, such as A1:A5.");
    }
    let range = RangeRef::parse(text).ok_or("Enter a valid cell or range, such as A1:A5.")?;
    let rows = u64::from(range.end.row) - u64::from(range.start.row) + 1;
    let cols = u64::from(range.end.col) - u64::from(range.start.col) + 1;
    if rows > 1 && cols > 1 {
        // Not a single row and not a single column (a true 2-D block).
        return Err("The list source must be a single row or a single column.");
    }
    if rows.saturating_mul(cols) > MAX_LIST_CELLS {
        return Err("The list source covers more than 10,000 cells.");
    }
    Ok(text.to_string())
}

/// Reads a stored list source (`formula1`) back into the dialog: the field text and whether the
/// dialog starts in manual (list) mode. A quoted literal loses its outer double quotes and
/// returns manual = true. A reference keeps its `$` markers and loses a leading `=`; anything
/// unrecognised is returned as-is with manual = false (never silently converted).
pub(super) fn source_fields(stored: &str) -> (String, bool) {
    let s = stored.trim();
    if s.is_empty() {
        // Nothing stored: the dialog's default is an empty manual list.
        return (String::new(), true);
    }
    if let Some(inner) = s.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) {
        return (inner.to_string(), true);
    }
    if let Some(rest) = s.strip_prefix('=') {
        return (rest.to_string(), false);
    }
    (s.to_string(), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_list_quotes_the_joined_items() {
        assert_eq!(parse_source("a, b ,c", true), Ok("\"a,b,c\"".into()));
        assert_eq!(parse_source("one", true), Ok("\"one\"".into()));
    }

    #[test]
    fn manual_list_rejects_empty_items_quotes_newlines_and_long_text() {
        assert!(parse_source("", true).is_err());
        assert!(parse_source("   ", true).is_err());
        assert!(parse_source("a,,b", true).is_err());
        assert!(parse_source("a,", true).is_err());
        assert!(parse_source("a\"b", true).is_err());
        assert!(parse_source("a\nb", true).is_err());
        // A break right after a comma is in the raw text even though trim would eat it.
        assert!(parse_source("a,\nb", true).is_err());
        assert!(parse_source("a, \n b", true).is_err());
        assert!(parse_source("a,\rb", true).is_err());
        let long: String = "x".repeat(MAX_LIST_LITERAL_UTF16 + 1);
        assert!(parse_source(&long, true).is_err());
        let ok: String = "x".repeat(MAX_LIST_LITERAL_UTF16);
        assert!(parse_source(&ok, true).is_ok());
    }

    #[test]
    fn reference_accepts_one_row_or_one_column_and_keeps_dollars() {
        assert_eq!(parse_source("A1:A5", false), Ok("A1:A5".into()));
        assert_eq!(parse_source("=A1:A5", false), Ok("A1:A5".into()));
        assert_eq!(parse_source("$A$1:$A$5", false), Ok("$A$1:$A$5".into()));
        assert!(parse_source("Sheet1!A1:A5", false).is_err());
        assert!(parse_source("A1:B2", false).is_err());
        assert_eq!(parse_source("A2:A1", false), Ok("A2:A1".into()));
        assert_eq!(parse_source("B1", false), Ok("B1".into()));
        assert!(parse_source("$B$3", false).is_ok());
    }

    #[test]
    fn reference_rejects_sheet_names_formulas_two_dimensions_and_too_many_cells() {
        assert!(parse_source("Other!A1:A3", false).is_err());
        assert!(parse_source("=SUM(A1:A3)", false).is_err());
        assert!(parse_source("A1:B2", false).is_err());
        assert!(parse_source("A1:A10001", false).is_err());
        assert!(parse_source("A1:A10000", false).is_ok());
        assert!(parse_source("", false).is_err());
        assert!(parse_source("not_a_range", false).is_err());
    }

    #[test]
    fn source_fields_round_trips_quoted_manual_and_reference() {
        assert_eq!(source_fields("\"a,b\""), ("a,b".into(), true));
        assert_eq!(source_fields("=D1:D3"), ("D1:D3".into(), false));
        assert_eq!(source_fields("D1:D3"), ("D1:D3".into(), false));
        assert_eq!(source_fields("$D$1:$D$3"), ("$D$1:$D$3".into(), false));
        // Unsupported text is kept as shown, not converted.
        assert_eq!(source_fields("=Other!A1"), ("Other!A1".into(), false));
        // No stored source at all reads back as an empty manual list (the dialog's default).
        assert_eq!(source_fields(""), ("".into(), true));
    }
}
