//! SQL queries saved with the workbook, in a part of our own: `xl/cella/sql-queries.json`.
//!
//! A workbook's SQL queries are recipes — the statement, the table mappings, the header switch
//! and where the last answer went — and they belong to the workbook, not to one machine. They
//! live in a versioned JSON part separate from the ordinary Get & Transform queries
//! (`xl/queries.json`) and model PivotTables (`xl/cella/pivots.json`): one damaged part is one
//! warning, never a failed open and never the loss of the other parts.
//!
//! Opening a file never runs a query. A query read from a file carries no session provenance, so
//! its first refresh has to be explicitly authorized after the source and target are checked
//! (`data.sqlRefresh` with `authorize`). The declared `rows`/`cols` are only a description of
//! the last answer: they are never permission to clear cells.

use cella_model::Workbook;
use cella_model::sql::SqlQuery;
use serde::{Deserialize, Serialize};

use crate::IoError;
use crate::read::Ctx;
use crate::write::Out;

/// The part a workbook's SQL queries are written to.
pub(crate) const PART: &str = "xl/cella/sql-queries.json";
/// Shared with the other Cella parts; the content-type map keeps the first declaration.
pub(crate) const EXTENSION: &str = "json";
pub(crate) const CONTENT_TYPE: &str = "application/json";
/// The only part format this version reads and writes.
const VERSION: u32 = 1;
/// The most this reader will decompress and parse.
pub(crate) const MAX_PART_BYTES: u64 = 8 * 1024 * 1024;
/// Upper bounds applied before a query is accepted into the model.
const MAX_QUERIES: usize = 10_000;
const MAX_SQL_CHARS: usize = 1_000_000;
const MAX_NAME_CHARS: usize = 255;
const MAX_TABLES: usize = 512;
const MAX_TABLE_NAME_CHARS: usize = 255;
const MAX_RANGE_CHARS: usize = 512;
const MAX_SHEET_CHARS: usize = 255;
const MAX_AT_CHARS: usize = 32;
const MAX_WARNINGS: usize = 20;

#[derive(Serialize, Deserialize)]
struct SavedPart {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    queries: Vec<SqlQuery>,
}

/// Why one stored query is not usable as written.
fn validate(q: &SqlQuery) -> Result<(), String> {
    let name = q.name.trim();
    if name.is_empty() {
        return Err("its name is blank".into());
    }
    if q.name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("its name is longer than {MAX_NAME_CHARS} characters"));
    }
    if q.sql.trim().is_empty() {
        return Err("its SQL is empty".into());
    }
    if q.sql.chars().count() > MAX_SQL_CHARS {
        return Err(format!("its SQL is longer than {MAX_SQL_CHARS} characters"));
    }
    if q.sheet.chars().count() > MAX_SHEET_CHARS {
        return Err("its result sheet name is too long".into());
    }
    if q.at.chars().count() > MAX_AT_CHARS || cella_core::CellRef::parse(&q.at).is_none() {
        return Err(format!("its target `{}` is not a cell", q.at));
    }
    if q.tables.len() > MAX_TABLES {
        return Err(format!("it maps more than {MAX_TABLES} tables"));
    }
    for (name, range) in &q.tables {
        if name.is_empty() || name.chars().count() > MAX_TABLE_NAME_CHARS {
            return Err("a mapped table name is blank or too long".into());
        }
        if range.is_empty() || range.chars().count() > MAX_RANGE_CHARS {
            return Err(format!("the range for table `{name}` is blank or too long"));
        }
    }
    if q.rows > cella_core::MAX_ROWS || q.cols > cella_core::MAX_COLS {
        return Err("its result size is larger than a sheet".into());
    }
    if q.rows > 0 && q.cols > 0 && (q.rows as u64) * (q.cols as u64) > 4_194_304 {
        return Err("its result area exceeds the cell limit".into());
    }
    if q.rows == 0 || q.cols == 0 {
        // A never-written query is a valid definition, but one half only is not a size.
        if q.rows != 0 || q.cols != 0 {
            return Err("its result size has only one dimension".into());
        }
    }
    Ok(())
}

/// Reads the saved SQL queries into the workbook. A missing part is normal; a broken, oversized
/// or unknown-version part is a warning, and invalid individual definitions are skipped with a
/// warning naming them, never silently.
pub(crate) fn read(cx: &mut Ctx<'_>, wb: &mut Workbook) {
    let bytes = match cx.pkg.read_limited(PART, MAX_PART_BYTES) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return,
        Err(IoError::TooLarge(_)) => {
            cx.warn(format!("{PART}: the part is larger than {} MB and was not read", MAX_PART_BYTES / (1024 * 1024)));
            return;
        }
        Err(e) => {
            cx.warn(format!("{PART}: the part could not be read ({e})"));
            return;
        }
    };
    let saved: SavedPart = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => {
            let msg: String = e.to_string().chars().take(200).collect();
            cx.warn(format!("{PART}: {msg}; the workbook has no saved SQL queries"));
            return;
        }
    };
    if saved.version != VERSION {
        cx.warn(format!("{PART}: version {} is not supported by this version of Cella; the saved SQL queries were not restored", saved.version));
        return;
    }
    let mut dropped = 0usize;
    let mut warned = 0usize;
    let mut restored = 0usize;
    for (index, q) in saved.queries.into_iter().enumerate() {
        if restored >= MAX_QUERIES {
            dropped += 1;
            continue;
        }
        if let Err(why) = validate(&q) {
            dropped += 1;
            if warned < MAX_WARNINGS {
                cx.warn(format!(
                    "{PART}: query {} was skipped because {why}",
                    if q.name.trim().is_empty() { format!("#{}", index + 1) } else { format!("\"{}\"", q.name) }
                ));
                warned += 1;
            }
            continue;
        }
        if wb.sql_queries.iter().any(|old| old.name.eq_ignore_ascii_case(&q.name)) {
            dropped += 1;
            if warned < MAX_WARNINGS {
                cx.warn(format!("{PART}: duplicate query name \"{}\" was skipped", q.name));
                warned += 1;
            }
            continue;
        }
        wb.sql_queries.push(q);
        restored += 1;
    }
    if dropped > warned {
        cx.warn(format!("{PART}: {} more saved SQL queries were skipped", dropped - warned));
    }
}

/// Writes the workbook's saved SQL queries, or nothing when it holds none. Every definition is
/// validated first: a query that cannot be written whole fails the save with a reason instead
/// of saving a workbook that quietly lost it.
pub(crate) fn write(wb: &Workbook, out: &mut Out) -> Result<(), IoError> {
    if wb.sql_queries.is_empty() {
        return Ok(());
    }
    for q in &wb.sql_queries {
        if let Err(why) = validate(q) {
            return Err(IoError::Format(format!(
                "SQL query \"{}\" cannot be saved: {why}",
                if q.name.trim().is_empty() { "(unnamed)" } else { q.name.as_str() }
            )));
        }
    }
    let saved = SavedPart { version: VERSION, queries: wb.sql_queries.clone() };
    let bytes = serde_json::to_vec(&saved).map_err(|e| IoError::Format(format!("saved SQL queries could not be written: {e}")))?;
    if bytes.len() as u64 > MAX_PART_BYTES {
        return Err(IoError::Format(format!("the saved SQL queries are larger than {} MB and cannot be saved", MAX_PART_BYTES / (1024 * 1024))));
    }
    out.part(PART, None, bytes);
    out.default_type(EXTENSION, CONTENT_TYPE);
    Ok(())
}
