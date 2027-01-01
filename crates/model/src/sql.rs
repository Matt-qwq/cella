//! SQL queries saved with the workbook: the text, the tables it names and where the answer goes.
//!
//! A saved query is a recipe, not data: refreshing it re-reads the sheets and rewrites the result,
//! which is what makes it a query rather than a one-off paste. The engine that runs it lives in
//! `cella-sql`; nothing here knows how to execute SQL.

use serde::{Deserialize, Serialize};

/// One saved query.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SqlQuery {
    /// Unique across the workbook; refreshing by name finds it.
    pub name: String,
    pub sql: String,
    /// Extra tables the query names: table name -> range (a sheet's used range is a table already).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<(String, String)>,
    /// Whether the first row of each source range names its columns. Missing in files written
    /// before the flag existed, where the old behaviour was always a header row.
    #[serde(default = "default_header")]
    pub header: bool,
    /// Marked as a favorite by the user; kept with the definition and never creates a second task.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub starred: bool,
    /// Where the result goes, and at which cell.
    #[serde(default = "default_sheet")]
    pub sheet: String,
    #[serde(default = "default_at")]
    pub at: String,
    /// The answer's size as the last run wrote it (0 until it has run): the area the grid marks.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rows: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cols: u32,
}

fn default_sheet() -> String {
    "Query".to_string()
}

fn default_at() -> String {
    "A1".to_string()
}

fn default_header() -> bool {
    true
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}
