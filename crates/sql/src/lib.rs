//! The SQL engine the data model runs on.
//!
//! A model table is deliberately bigger than a sheet — that is what it is for — and a pivot or a
//! slicer over one means grouping a few hundred thousand rows in a few milliseconds. That is a
//! database's job, so Cella uses a real one (DuckDB, in memory, no server process) rather than a
//! hand-written executor with its own quiet bugs. This crate is the **only** place in the tree
//! that knows which engine that is; everything else talks to [`Engine`], so the engine stays
//! replaceable.
//!
//! # Why an engine is two orders of magnitude under the target
//!
//! Measured in the tree (`docs/sql-engine-research.md`, `gaps` §60): 5 million rows × 10 columns
//! group into a 768-cell report in **14.5 ms**, a slicer narrowing 64 regions to 4 then grouping
//! takes **9.5 ms**, and those rows arrive from a Parquet file in **109 ms**. Our own sheet path
//! takes 352 ms for a million rows.
//!
//! # A build without the engine says so
//!
//! DuckDB is C++ compiled into the binary (`bundled`): several minutes of C++ build and a source
//! download, so it is an optional feature and a default build leaves it off. Without it every call
//! returns [`SqlError::Unavailable`] and [`available`] is `false` — the interface tells the truth
//! instead of pretending, which is what an optional engine means in practice (the product
//! decision of 11-25).
//!
//! `cargo xtask ci` leaves the feature off for that reason, so the engine's own tests run on
//! demand — `cargo test -p cella-sql --features duckdb` — and with the desktop binary. What the
//! gate does run is everything that would break without the engine: the quoting, the type
//! inference and the "this build has no engine" answer.
//!
//! # What it is careful about
//!
//! * **It writes nothing.** [`Engine::load_file`] reads a path the caller chose; the engine is
//!   never given a path to write to.
//! * **A result is bounded.** A `SELECT *` over a million rows is refused against [`MAX_ROWS`]
//!   and [`MAX_CELLS`] *while* it is being read, not after it has allocated.
//! * **Names and paths are quoted, never trusted.** [`quote_ident`] and [`quote_literal`] double
//!   the quote character, so a table named `Sales"; DROP TABLE x --` is a name and not a second
//!   statement.
//! * **Slow paths are named.** Handing rows to the engine costs ~720 ns a row (measured), while a
//!   file the engine reads itself costs 22–99 ns a row. Big data belongs in a file the engine
//!   reads, and [`Engine::load_rows`] is for the sheet a person loaded once.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
#![forbid(unsafe_code)]

use cella_core::Value;
use std::sync::Arc;
#[cfg(feature = "duckdb")]
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(feature = "duckdb")]
mod duck;
#[cfg(test)]
mod tests;

/// Excel's grid: no result taller than this goes into a table.
pub const MAX_ROWS: usize = 1_048_576;
/// Excel's grid: no result wider than this goes into a table.
pub const MAX_COLUMNS: usize = 16_384;
/// Cells one materialised result may hold (4M: a 2,000 × 2,000 answer). A result is read into
/// memory once before it is used, so the honest limit is the same one a loaded query gets.
pub const MAX_CELLS: usize = 4_194_304;
/// Longest table or column name accepted. A name is for a person to read in a field list.
const MAX_NAME: usize = 255;

/// Whether this build has a SQL engine at all.
///
/// The web build answers `false`; the UI uses this to say "the data model needs the desktop app"
/// instead of showing an empty table.
pub fn available() -> bool {
    cfg!(feature = "duckdb")
}

/// What a query returned: column names and rows of the same width, exactly the shape the query
/// pipeline's [`Table`](../../cella_query/struct.Table.html) has, so a result can be loaded onto a
/// sheet or into a model without a second representation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// Column names in order.
    pub columns: Vec<String>,
    /// One entry per row, each exactly [`Table::width`] long.
    pub rows: Vec<Vec<Value>>,
}

impl Table {
    pub fn width(&self) -> usize {
        self.columns.len()
    }

    pub fn height(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// A cell, or [`Value::Empty`] outside the table (a caller that trusts an index gets a blank,
    /// not a panic).
    pub fn cell(&self, row: usize, column: usize) -> &Value {
        self.rows.get(row).and_then(|r| r.get(column)).unwrap_or(&Value::Empty)
    }
}

/// Why a call to the engine failed.
///
/// The engine's own message is kept as text rather than as an engine type: this enum is compiled
/// into the browser build, where the engine is not.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SqlError {
    /// This build has no engine (the web build, or a native build with the feature off).
    #[error("this build has no SQL engine: the data model needs the desktop app")]
    Unavailable,
    /// The engine refused: bad SQL, a missing column, a file it cannot read.
    #[error("{0}")]
    Engine(String),
    /// The request was refused before it reached the engine (an empty query, a blank name).
    #[error("{0}")]
    Invalid(String),
    /// The result cannot fit in a table.
    #[error("the query returns {rows} rows and {columns} columns, more than a table may hold")]
    TooBig { rows: usize, columns: usize },
    /// The caller cancelled the work.
    #[error("the query was cancelled")]
    Cancelled,
}

/// A shared cancel flag for a running preview. Calling [`Cancellation::cancel`] sets the flag and
/// interrupts the engine query this handle is attached to; loading checks the flag between rows,
/// so cancelling covers source loading, execution and result reading.
#[derive(Clone, Default)]
pub struct Cancellation {
    cancelled: Arc<AtomicBool>,
    #[cfg(feature = "duckdb")]
    handle: Arc<Mutex<Option<Arc<duckdb::InterruptHandle>>>>,
}

impl std::fmt::Debug for Cancellation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cancellation").field("cancelled", &self.is_cancelled()).finish()
    }
}

impl Cancellation {
    pub fn new() -> Cancellation {
        Cancellation::default()
    }
    /// Whether cancellation was requested.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
    /// Requests cancellation and interrupts an attached engine query.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        #[cfg(feature = "duckdb")]
        {
            if let Ok(guard) = self.handle.lock()
                && let Some(h) = guard.as_ref()
            {
                h.interrupt();
            }
        }
    }
    #[cfg(feature = "duckdb")]
    fn attach(&self, handle: Arc<duckdb::InterruptHandle>) {
        if let Ok(mut guard) = self.handle.lock() {
            *guard = Some(handle);
        }
    }
}

/// The file formats [`Engine::load_file`] reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileFormat {
    /// Parquet: typed columns and real nulls, what the engine reads fastest.
    Parquet,
    /// Delimited text. The engine sniffs the header, the delimiter and the type of each column.
    Csv,
}

/// The type a loaded column gets in the engine.
///
/// The choice is made by looking at the column's values once, the way the Parquet writer types a
/// sheet (`crates/parquet`), so the same data gets the same type whichever direction it travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    /// Whole numbers that fit a `BIGINT` and survive an exact round trip through `f64`.
    Int64,
    /// Any other number.
    Double,
    /// `TRUE`/`FALSE`.
    Bool,
    /// Everything else: text, errors (`#N/A`), a mix of numbers and text.
    Text,
}

impl Type {
    /// The engine's SQL name for the type.
    pub fn as_sql(self) -> &'static str {
        match self {
            Type::Int64 => "BIGINT",
            Type::Double => "DOUBLE",
            Type::Bool => "BOOLEAN",
            Type::Text => "VARCHAR",
        }
    }

    /// The type a column's values give it. A blank never decides anything; a column with no
    /// values at all is text, like a column of nothing.
    pub fn infer<'a>(values: impl IntoIterator<Item = &'a Value>) -> Type {
        let mut seen = false;
        let mut ints = true;
        let mut nums = true;
        let mut bools = true;
        for v in values {
            if v.is_empty() {
                continue;
            }
            seen = true;
            match v {
                // `2^53` is the largest integer an `f64` (a cell's number) holds exactly.
                Value::Number(n) if n.is_finite() => {
                    bools = false;
                    if n.fract() != 0.0 || n.abs() > 9_007_199_254_740_992.0 {
                        ints = false;
                    }
                }
                Value::Number(_) => {
                    bools = false;
                    ints = false;
                }
                Value::Bool(_) => {
                    ints = false;
                    nums = false;
                }
                _ => {
                    ints = false;
                    nums = false;
                    bools = false;
                }
            }
        }
        match (seen, ints, nums, bools) {
            (true, true, _, _) => Type::Int64,
            (true, false, true, _) => Type::Double,
            (true, false, false, true) => Type::Bool,
            _ => Type::Text,
        }
    }
}

/// The data model's SQL engine: one in-memory database per workbook.
///
/// Every method is total: a build without the engine, bad SQL, a result too big for a table and a
/// database error each come back as a [`SqlError`], never as a panic.
pub struct Engine {
    #[cfg(feature = "duckdb")]
    duck: duck::Duck,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Engine")
    }
}

impl Engine {
    /// A new, empty in-memory database, using up to eight threads.
    ///
    /// Nothing is created until the caller does it: a workbook with no model pays for no tables.
    pub fn in_memory() -> Result<Engine, SqlError> {
        #[cfg(feature = "duckdb")]
        {
            Ok(Engine { duck: duck::Duck::new()? })
        }
        #[cfg(not(feature = "duckdb"))]
        {
            Err(SqlError::Unavailable)
        }
    }

    /// A new, empty in-memory database for SQL a workbook carries: the engine cannot reach
    /// external files or the network, cannot install or load extensions, and its settings are
    /// locked after that. Queries are further held to one read-only statement.
    ///
    /// Model operations that intentionally import a file keep using [`Engine::in_memory`]:
    /// workbook SQL is untrusted input, the model's own load actions are not.
    pub fn in_memory_sandboxed() -> Result<Engine, SqlError> {
        #[cfg(feature = "duckdb")]
        {
            Ok(Engine { duck: duck::Duck::new_sandboxed()? })
        }
        #[cfg(not(feature = "duckdb"))]
        {
            Err(SqlError::Unavailable)
        }
    }

    /// Runs a query and reads every row into a [`Table`].
    ///
    /// The result is capped by [`MAX_ROWS`] and [`MAX_CELLS`] as it is read: a query that would
    /// return more is a [`SqlError::TooBig`], not an allocation.
    pub fn query(&self, sql: &str) -> Result<Table, SqlError> {
        self.query_cancellable(sql, None)
    }

    /// [`Engine::query`] with a cancellation handle: the engine query is interrupted and reading
    /// stops between rows when the caller cancels.
    pub fn query_cancellable(&self, sql: &str, cancel: Option<&Cancellation>) -> Result<Table, SqlError> {
        check_query(sql)?;
        #[cfg(feature = "duckdb")]
        {
            self.duck.query_cancellable(sql, cancel)
        }
        #[cfg(not(feature = "duckdb"))]
        {
            let _ = cancel;
            Err(SqlError::Unavailable)
        }
    }

    /// Runs a statement that returns no rows (a `CREATE`, a `DROP`, an `INSERT`), and reports how
    /// many rows it changed.
    pub fn execute(&self, sql: &str) -> Result<u64, SqlError> {
        check_sql(sql)?;
        #[cfg(feature = "duckdb")]
        {
            self.duck.execute(sql)
        }
        #[cfg(not(feature = "duckdb"))]
        {
            Err(SqlError::Unavailable)
        }
    }

    /// Creates `name` from rows Cella already holds (a sheet range, a query's result) and returns
    /// how many rows it took.
    ///
    /// This is the **slow** way in — measured at ~720 ns a row, because every value crosses the
    /// engine's own interface — so it is for the one-time "add this to the model" action, not for
    /// a refresh loop. A file the engine can read itself belongs in [`Engine::load_file`], at
    /// 22–99 ns a row.
    pub fn load_rows(&mut self, name: &str, columns: &[String], rows: &[Vec<Value>]) -> Result<usize, SqlError> {
        self.load_rows_cancellable(name, columns, rows, None)
    }

    /// [`Engine::load_rows`] with a cancellation handle checked before each row is appended.
    pub fn load_rows_cancellable(
        &mut self,
        name: &str,
        columns: &[String],
        rows: &[Vec<Value>],
        cancel: Option<&Cancellation>,
    ) -> Result<usize, SqlError> {
        check_name(name)?;
        if columns.is_empty() {
            return Err(SqlError::Invalid("a table needs at least one column".into()));
        }
        for column in columns {
            check_name(column)?;
        }
        if columns.len() > MAX_COLUMNS {
            return Err(SqlError::TooBig { rows: rows.len(), columns: columns.len() });
        }
        #[cfg(feature = "duckdb")]
        {
            self.duck.load_rows_cancellable(name, columns, rows, cancel)
        }
        #[cfg(not(feature = "duckdb"))]
        {
            let _ = (rows, cancel);
            Err(SqlError::Unavailable)
        }
    }

    /// Creates (or replaces) `name` from one or more files **the engine reads itself**.
    ///
    /// Several paths are read as one table, which is how a folder of Parquet parts becomes a
    /// dataset. Nothing is copied into memory Cella controls: this is the fast way in.
    pub fn load_file(&mut self, name: &str, paths: &[String], format: FileFormat) -> Result<(), SqlError> {
        check_name(name)?;
        if paths.is_empty() {
            return Err(SqlError::Invalid("no file to load".into()));
        }
        for path in paths {
            if path.is_empty() {
                return Err(SqlError::Invalid("a file path cannot be empty".into()));
            }
            if path.contains('\0') {
                return Err(SqlError::Invalid("a file path cannot contain a NUL".into()));
            }
        }
        #[cfg(feature = "duckdb")]
        {
            self.duck.load_file(name, paths, format)
        }
        #[cfg(not(feature = "duckdb"))]
        {
            let _ = (paths, format);
            Err(SqlError::Unavailable)
        }
    }
}

/// A table or column name as SQL quotes it: the name's own double quotes are doubled, so
/// `Sales"; DROP TABLE t --` stays a name.
pub fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// A text literal as SQL quotes it (a file path, a slicer value): the quote character is doubled.
pub fn quote_literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// Whether a statement only reads.
///
/// [`Engine::query`] runs against the database the model lives in, so a query box must not become
/// a way to write to the disk or to attach another database: a statement that does not start with
/// a reading keyword is refused before it reaches the engine. Comments are skipped first, so
/// `-- get everything\nDROP TABLE t` is still a `DROP`.
///
/// It is a first-keyword test, not a parser — `prepare` is what guarantees a single statement.
pub fn is_read_only(sql: &str) -> bool {
    let mut rest = sql.trim_start();
    loop {
        if let Some(after) = rest.strip_prefix("--") {
            rest = after.split_once('\n').map_or("", |(_, tail)| tail).trim_start();
        } else if let Some(after) = rest.strip_prefix("/*") {
            rest = after.split_once("*/").map_or("", |(_, tail)| tail).trim_start();
        } else {
            break;
        }
    }
    let word: String = rest.chars().take_while(char::is_ascii_alphabetic).collect();
    matches!(word.to_ascii_uppercase().as_str(), "SELECT" | "WITH" | "DESCRIBE" | "SHOW" | "SUMMARIZE" | "VALUES")
}

fn check_sql(sql: &str) -> Result<(), SqlError> {
    if sql.trim().is_empty() {
        return Err(SqlError::Invalid("a query cannot be empty".into()));
    }
    Ok(())
}

/// A query has to be exactly one reading statement. This is the boundary a workbook's SQL
/// crosses: the first-keyword test is not enough once `WITH ... DELETE` and a second statement
/// after a semicolon are considered. Comments, quoted identifiers, string literals and
/// dollar-quoted bodies are scanned so a `;` or a keyword inside them is not mistaken for SQL.
fn check_query(sql: &str) -> Result<(), SqlError> {
    check_sql(sql)?;
    if sql.len() > 1024 * 1024 {
        return Err(SqlError::Invalid("a query longer than 1 MB is refused".into()));
    }
    let statements = scan_statements(sql)?;
    if statements.len() != 1 {
        return Err(SqlError::Invalid("run exactly one SQL statement at a time".into()));
    }
    let Some(stmt) = statements.first() else {
        return Err(SqlError::Invalid("a query cannot be empty".into()));
    };
    if !statement_is_read_only(stmt) {
        return Err(SqlError::Invalid("only a read-only SELECT query can run here".into()));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Tok {
    Word(String),
    Ident,
    Literal,
    Open,
    Close,
    Comma,
    Other,
}

/// Splits SQL into statements, dropping comments and whitespace. Strings, quoted identifiers
/// and dollar-quoted bodies stay whole tokens; nested block comments are bounded. An
/// unterminated string, identifier or comment is refused rather than guessed at.
fn scan_statements(sql: &str) -> Result<Vec<Vec<Tok>>, SqlError> {
    const MAX_COMMENT_DEPTH: usize = 32;
    let bytes = sql.as_bytes();
    let mut i = 0usize;
    let mut statements: Vec<Vec<Tok>> = vec![Vec::new()];
    let mut depth = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
        } else if b == b'-' && bytes.get(i + 1) == Some(&b'-') {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
            }
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut level = 1usize;
            i += 2;
            while i < bytes.len() && level > 0 {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    level += 1;
                    if level > MAX_COMMENT_DEPTH {
                        return Err(SqlError::Invalid("block comments are nested too deeply".into()));
                    }
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    level -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if level > 0 {
                return Err(SqlError::Invalid("a block comment is not closed".into()));
            }
        } else if b == b'\'' {
            i += 1;
            loop {
                if i >= bytes.len() {
                    return Err(SqlError::Invalid("a text literal is not closed".into()));
                }
                if bytes[i] == b'\'' {
                    if bytes.get(i + 1) == Some(&b'\'') {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            if let Some(s) = statements.last_mut() {
                s.push(Tok::Literal);
            }
        } else if b == b'"' {
            i += 1;
            loop {
                if i >= bytes.len() {
                    return Err(SqlError::Invalid("a quoted identifier is not closed".into()));
                }
                if bytes[i] == b'"' {
                    if bytes.get(i + 1) == Some(&b'"') {
                        i += 2;
                    } else {
                        i += 1;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            if let Some(s) = statements.last_mut() {
                s.push(Tok::Ident);
            }
        } else if b == b'$' {
            // Dollar-quoted string: `$tag$ ... $tag$` with an optional tag.
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'$' {
                let tag = &sql.as_bytes()[i..=j];
                let mut k = j + 1;
                let mut closed = false;
                while k + tag.len() <= bytes.len() {
                    if &bytes[k..k + tag.len()] == tag {
                        k += tag.len();
                        closed = true;
                        break;
                    }
                    k += 1;
                }
                if !closed {
                    return Err(SqlError::Invalid("a dollar-quoted literal is not closed".into()));
                }
                i = k;
                if let Some(s) = statements.last_mut() {
                    s.push(Tok::Literal);
                }
            } else {
                i += 1;
                if let Some(s) = statements.last_mut() {
                    s.push(Tok::Other);
                }
            }
        } else if b.is_ascii_alphabetic() || b == b'_' || b >= 0x80 {
            let start = i;
            if b >= 0x80 {
                // A non-ASCII word: advance by whole UTF-8 characters.
                while i < bytes.len() && (bytes[i] >= 0x80 || bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
            } else {
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
            }
            let word = sql.get(start..i).unwrap_or_default().to_string();
            if let Some(s) = statements.last_mut() {
                s.push(Tok::Word(word));
            }
        } else if b.is_ascii_digit() {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_') {
                i += 1;
            }
            if let Some(s) = statements.last_mut() {
                s.push(Tok::Other);
            }
        } else {
            i += 1;
            let tok = match b {
                b'(' => {
                    depth = depth.saturating_add(1);
                    Tok::Open
                }
                b')' => {
                    depth = depth.saturating_sub(1);
                    Tok::Close
                }
                b',' => Tok::Comma,
                b';' if depth == 0 => {
                    statements.push(Vec::new());
                    continue;
                }
                _ => Tok::Other,
            };
            if let Some(s) = statements.last_mut() {
                s.push(tok);
            }
        }
    }
    statements.retain(|s| !s.is_empty());
    Ok(statements)
}

fn is_word(tok: Option<&Tok>, word: &str) -> bool {
    matches!(tok, Some(Tok::Word(w)) if w.eq_ignore_ascii_case(word))
}

/// Whether one scanned statement is a reading query. `WITH` is followed through its CTE
/// definitions to make sure the statement it finally introduces is a `SELECT` or `VALUES` —
/// `WITH x AS (...) DELETE FROM t` starts with `WITH` and still writes.
fn statement_is_read_only(tokens: &[Tok]) -> bool {
    let Some(Tok::Word(first)) = tokens.first() else { return false };
    let upper = first.to_ascii_uppercase();
    if matches!(upper.as_str(), "SELECT" | "VALUES" | "DESCRIBE" | "SHOW" | "SUMMARIZE") {
        return true;
    }
    if upper != "WITH" {
        return false;
    }
    let mut i = 1usize;
    if is_word(tokens.get(i), "RECURSIVE") {
        i += 1;
    }
    loop {
        // CTE name.
        let Some(Tok::Word(_)) = tokens.get(i) else { return false };
        i += 1;
        // Optional column list.
        if tokens.get(i) == Some(&Tok::Open) {
            let Some(next) = skip_group(tokens, i) else { return false };
            i = next;
        }
        if !is_word(tokens.get(i), "AS") {
            return false;
        }
        i += 1;
        if is_word(tokens.get(i), "NOT") {
            i += 1;
        }
        if is_word(tokens.get(i), "MATERIALIZED") {
            i += 1;
        }
        if tokens.get(i) != Some(&Tok::Open) {
            return false;
        }
        let Some(next) = skip_group(tokens, i) else { return false };
        i = next;
        if tokens.get(i) == Some(&Tok::Comma) {
            i += 1;
            continue;
        }
        break;
    }
    matches!(tokens.get(i), Some(Tok::Word(w)) if w.eq_ignore_ascii_case("SELECT") || w.eq_ignore_ascii_case("VALUES"))
}

/// The index just past the `)` matching the `(` at `open`, or `None` when unbalanced.
fn skip_group(tokens: &[Tok], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (at, tok) in tokens.iter().enumerate().skip(open) {
        match tok {
            Tok::Open => depth += 1,
            Tok::Close => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at + 1);
                }
            }
            _ => {}
        }
    }
    None
}

fn check_name(name: &str) -> Result<(), SqlError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(SqlError::Invalid("a name cannot be blank".into()));
    }
    if trimmed.chars().count() > MAX_NAME {
        return Err(SqlError::Invalid(format!("a name cannot be longer than {MAX_NAME} characters")));
    }
    if trimmed.contains('\0') {
        return Err(SqlError::Invalid("a name cannot contain a NUL".into()));
    }
    Ok(())
}
