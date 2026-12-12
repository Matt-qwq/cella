//! `cargo xtask controls [--check] [--write]`: raw egui widgets drawn on the app's own UI
//! surfaces, where `docs/ui-controls.md` names a shared control — grouped by file, with a
//! committed baseline that ratchets the count down.
//!
//! - a bare run lists every finding with its file, line, function and kind
//! - `--write` rewrites `xtask/controls-baseline.txt` from the current tree
//! - `--check` fails when the number of findings for a (file, kind) pair rises above the baseline
//!
//! The scan masks comments and string, char and raw-string literals first, then walks the
//! remaining bytes, so a `ui.button(` quoted in a doc comment is not a finding and no input can
//! panic the scan (no slicing, no unwrap). The enclosing function is the last `fn` token before
//! the call; that is what exempts the shared implementations by name rather than by line.
//!
//! The surfaces are deliberately narrow:
//! - raw buttons in `ribbon/**`, `ribbon.rs`, `tabs.rs` and `dialogs/**`;
//! - `ui.separator()` only in the menu/dropdown surfaces (`ribbon/**`, `ribbon.rs`, `tabs.rs`,
//!   and `grid.rs`'s menu and popup functions). A dialog's `ui.separator()` is a full-width
//!   section rule between form sections, not a menu row, and no shared function draws it;
//!   flagging it would be a weekly false alarm, so it is left out and `docs/ui-controls.md`
//!   records it under "Not yet covered";
//! - `egui::Button::selectable` anywhere in the UI crate;
//! - `egui::Window::new`/`egui::Area::new` outside the three files that host popups.
//!
//! `grid.rs` is scanned only inside its menu and popup functions: the function name has to
//! contain `menu`, or be one of [`GRID_POPUPS`]. That is the file's own split between chrome and
//! the sheet.

use std::collections::BTreeMap;
use std::path::Path;

/// The committed baseline, relative to the workspace root.
pub const BASELINE: &str = "xtask/controls-baseline.txt";

/// The crate the scan reads, relative to the workspace root.
const UI_SRC: &str = "crates/ui-egui/src";

/// How deep the tree walk may go. The UI source is a handful of directories deep; the cap keeps a
/// hostile layout from recursing forever.
const MAX_DEPTH: usize = 8;

/// The `grid.rs` functions that host a popup without `menu` in the name: the data-validation
/// "pick from list" popup and the number-stored-as-text tag. Both draw rows that belong to the
/// menu family, so the gate reads them like the `*_menu` functions.
const GRID_POPUPS: &[&str] = &["list_picker", "error_check_tag"];

/// A widget the gate watches, spelled exactly as the code writes it.
const NEEDLES: &[(&[u8], Kind)] = &[
    (b".button(", Kind::Button),
    (b"Button::new(", Kind::Button),
    (b"ui.separator()", Kind::Separator),
    (b"Button::selectable(", Kind::Selectable),
    (b"egui::Window::new(", Kind::Popup),
    (b"egui::Area::new(", Kind::Popup),
];

/// What kind of raw widget was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// `ui.button(..)` / `.button(..)` or `egui::Button::new(..)` on one of the scanned surfaces.
    Button,
    /// `ui.separator()` on a menu/dropdown surface, where `menu_separator` is the shared row.
    Separator,
    /// `egui::Button::selectable(..)`, which `menu_row`/`list_row` replace.
    Selectable,
    /// `egui::Window::new(..)`/`egui::Area::new(..)` outside the popup host files.
    Popup,
}

impl Kind {
    /// The word written in the baseline.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Button => "button",
            Kind::Separator => "separator",
            Kind::Selectable => "selectable",
            Kind::Popup => "popup",
        }
    }

    fn parse(text: &str) -> Option<Kind> {
        match text {
            "button" => Some(Kind::Button),
            "separator" => Some(Kind::Separator),
            "selectable" => Some(Kind::Selectable),
            "popup" => Some(Kind::Popup),
            _ => None,
        }
    }
}

/// One raw widget on a surface that has a shared replacement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// Workspace-relative path with forward slashes, so the baseline is byte-identical on every
    /// platform.
    pub file: String,
    /// The line the call starts on. A hint for the reviewer only: matching is by file and kind.
    pub line: usize,
    pub kind: Kind,
    /// The function the call sits in (the last `fn` before it), used by the exemptions and by the
    /// `grid.rs` menu/popup split.
    pub function: String,
    /// The source line, trimmed, for the report.
    pub text: String,
}

/// One row of the committed baseline: path:line, a tab, then the kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub file: String,
    pub line: usize,
    pub kind: Kind,
}

pub fn run(root: &Path, args: &[&str]) -> Result<(), String> {
    let mut write = false;
    let mut verify_only = false;
    for a in args {
        match *a {
            "--check" => verify_only = true,
            "--write" => write = true,
            other => {
                return Err(format!("controls: unknown argument {other:?} (usage: cargo xtask controls [--check | --write])"));
            }
        }
    }
    if write && verify_only {
        return Err("controls: --check and --write are mutually exclusive".into());
    }
    let hits = scan_tree(root)?;
    if verify_only {
        return check(root, &hits);
    }
    print_report(&hits);
    if !write {
        println!("\ncontrols: {} raw widget(s) in {} file(s); --write refreshes {}, --check verifies it", hits.len(), file_count(&hits), BASELINE);
        return Ok(());
    }
    let path = root.join(BASELINE);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    let text = crate::eol::for_write(&path, &render(&hits));
    std::fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
    println!("\ncontrols: wrote {} ({} entries)", path.display(), hits.len());
    Ok(())
}

/// `--check`: every (file, kind) pair is at or under its baseline count.
fn check(root: &Path, hits: &[Hit]) -> Result<(), String> {
    let path = root.join(BASELINE);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e} (run cargo xtask controls --write)", path.display()))?;
    let rows = parse_baseline(&text)?;
    println!("{}", verify(&rows, hits)?);
    Ok(())
}

/// The comparison behind `--check`, without the file: the summary line, or the new findings.
pub fn verify(baseline: &[Row], found: &[Hit]) -> Result<String, String> {
    let mut allowed: BTreeMap<(&str, Kind), usize> = BTreeMap::new();
    for row in baseline {
        *allowed.entry((row.file.as_str(), row.kind)).or_insert(0) += 1;
    }
    let mut seen: BTreeMap<(&str, Kind), usize> = BTreeMap::new();
    let mut added: Vec<&Hit> = Vec::new();
    for hit in found {
        let count = seen.entry((hit.file.as_str(), hit.kind)).or_insert(0);
        *count += 1;
        let cap = allowed.get(&(hit.file.as_str(), hit.kind)).copied().unwrap_or(0);
        if *count > cap {
            added.push(hit);
        }
    }
    if !added.is_empty() {
        let mut msg = format!("{} raw widget(s) are outside {BASELINE}:\n", added.len());
        for hit in &added {
            msg.push_str(&format!("  {}:{}  {}  {}  {}\n", hit.file, hit.line, hit.kind.label(), hit.function, hit.text));
        }
        msg.push_str("\nUse the shared control in docs/ui-controls.md, or accept the raw one deliberately with `cargo xtask controls --write`.");
        return Err(msg);
    }
    let matched: usize =
        allowed.iter().map(|((file, kind), cap)| found.iter().filter(|h| h.file == *file && h.kind == *kind).count().min(*cap)).sum();
    let gone = baseline.len().saturating_sub(matched);
    let stale = if gone > 0 { format!(", {gone} row(s) gone (run --write to prune)") } else { String::new() };
    Ok(format!("controls: {} raw widget(s), all in {BASELINE} ({} rows{stale})", found.len(), baseline.len()))
}

/// The grouped listing: one block per file, then a per-file count table.
fn print_report(hits: &[Hit]) {
    let mut by_file: BTreeMap<&str, Vec<&Hit>> = BTreeMap::new();
    for hit in hits {
        by_file.entry(hit.file.as_str()).or_default().push(hit);
    }
    for (file, list) in &by_file {
        println!("\n{file} ({}):", list.len());
        for hit in list {
            println!("  {:>5}  {:<10}  {:<28}  {}", hit.line, hit.kind.label(), hit.function, hit.text);
        }
    }
    println!("\n{} raw widget(s) in {} file(s):", hits.len(), by_file.len());
    for (file, list) in &by_file {
        let name = file.strip_prefix(UI_SRC).and_then(|s| s.strip_prefix('/')).unwrap_or(file);
        println!("  {:>5}  {name}", list.len());
    }
}

fn file_count(hits: &[Hit]) -> usize {
    let mut files: Vec<&str> = hits.iter().map(|h| h.file.as_str()).collect();
    files.sort_unstable();
    files.dedup();
    files.len()
}

/// The baseline as committed: `#` comments and blank lines allowed, one `path:line<TAB>kind` per
/// finding, sorted by path, line and kind.
pub fn render(hits: &[Hit]) -> String {
    let mut s = String::from(HEADER);
    for hit in hits {
        s.push_str(&format!("{}:{}\t{}\n", hit.file, hit.line, hit.kind.label()));
    }
    s
}

const HEADER: &str = "\
# Raw egui widgets on the app's own surfaces: the ratchet for cargo xtask controls.
#
# One entry per line, path:line, a tab, then the kind of raw widget (button, separator,
# selectable, popup). The line is a hint for the reviewer; matching is by the count of
# (path, kind) pairs, so a call that moves down a file is the same entry and does not report the
# whole file as new.
#
# cargo xtask controls lists them, --write refreshes this file, --check (a cargo xtask ci step)
# fails when the count for a (path, kind) pair rises above it. Deleting a row is the ratchet
# clicking down; adding one is a deliberate \"this stays raw\" and belongs in the commit message
# with the reason. docs/ui-controls.md names the shared control to use instead.
";

/// Parse the baseline back. A malformed row is an error, not a silent skip: a baseline that
/// quietly stops parsing is a ratchet that quietly stops ratcheting.
pub fn parse_baseline(text: &str) -> Result<Vec<Row>, String> {
    let mut rows = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let at = format!("{BASELINE}:{}", n + 1);
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((where_text, kind_text)) = line.split_once('\t') else {
            return Err(format!("{at}: expected path:line, a tab, then the kind"));
        };
        let Some((file, number)) = where_text.trim().rsplit_once(':') else {
            return Err(format!("{at}: expected path:line before the tab"));
        };
        let Ok(line_no) = number.trim().parse::<usize>() else {
            return Err(format!("{at}: {number:?} is not a line number"));
        };
        let Some(kind) = Kind::parse(kind_text.trim()) else {
            return Err(format!("{at}: {:?} is not one of button, separator, selectable, popup", kind_text.trim()));
        };
        rows.push(Row { file: file.trim().to_string(), line: line_no, kind });
    }
    Ok(rows)
}

/// Every `.rs` file under the UI crate, sorted so the report and the baseline are stable run to
/// run.
fn scan_tree(root: &Path) -> Result<Vec<Hit>, String> {
    let mut hits = Vec::new();
    walk(&root.join(UI_SRC), "", 0, &mut hits)?;
    hits.sort_by(|a, b| (&a.file, a.line, a.kind).cmp(&(&b.file, b.line, b.kind)));
    Ok(hits)
}

fn walk(dir: &Path, rel: &str, depth: usize, out: &mut Vec<Hit>) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let entries = std::fs::read_dir(dir).map_err(|e| format!("read dir {}: {e}", dir.display()))?;
    let mut names: Vec<String> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("read dir {}: {e}", dir.display()))?;
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    for name in names {
        let rel_path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        let full = dir.join(&name);
        let kind = match std::fs::symlink_metadata(&full) {
            Ok(meta) => meta.file_type(),
            Err(e) => return Err(format!("stat {}: {e}", full.display())),
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            walk(&full, &rel_path, depth + 1, out)?;
            continue;
        }
        if !name.ends_with(".rs") {
            continue;
        }
        let source = std::fs::read_to_string(&full).map_err(|e| format!("read {}: {e}", full.display()))?;
        out.extend(scan_source(&format!("{UI_SRC}/{rel_path}"), &source));
    }
    Ok(())
}

/// Scan one file's source. The file name only labels the hits and decides which surfaces apply.
pub fn scan_source(file: &str, source: &str) -> Vec<Hit> {
    let masked = mask(source);
    let lines: Vec<&str> = source.lines().collect();
    let newlines = newline_offsets(&masked);
    let fns = fn_starts(&masked);
    let mut hits = Vec::new();
    for (needle, kind) in NEEDLES {
        let mut from = 0usize;
        while let Some(at) = find_from(&masked, needle, from) {
            from = at.saturating_add(needle.len());
            // `.button(` starts at the dot, so it needs no word boundary; the named forms do, or
            // `MyButton::new` would read as `Button::new`.
            if needle.first().is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_') && !starts_a_word(&masked, at) {
                continue;
            }
            let function = enclosing_fn(&fns, at);
            if exemption(file, function).is_some() {
                continue;
            }
            if !on_surface(file, function, *kind) {
                continue;
            }
            let line = line_at(&newlines, at);
            let text = lines.get(line.saturating_sub(1)).copied().unwrap_or_default().trim().to_string();
            hits.push(Hit { file: file.to_string(), line, kind: *kind, function: function.to_string(), text });
        }
    }
    hits.sort_by(|a, b| (&a.file, a.line, a.kind).cmp(&(&b.file, b.line, b.kind)));
    hits
}

/// The shared implementations themselves draw the raw widget exactly once: they are the family,
/// so the gate exempts the function, never the line. A new raw widget in one of these functions is
/// still the family's own drawing; a new raw widget anywhere else is a second family.
fn exemption(file: &str, function: &str) -> Option<&'static str> {
    match (file, function) {
        ("crates/ui-egui/src/widgets.rs", "menu_entry") => Some("the shared menu row itself draws the raw row"),
        ("crates/ui-egui/src/widgets.rs", "list_row") => Some("the shared list row itself draws the raw row"),
        ("crates/ui-egui/src/dialogs/show.rs", "dialog_button") => Some("the shared dialog button itself draws the raw button"),
        ("crates/ui-egui/src/dialogs/show.rs", "button_row") => Some("the shared dialog button row composes dialog_button"),
        _ => None,
    }
}

/// Whether a finding on this file and function is one of the surfaces the catalogue owns.
fn on_surface(file: &str, function: &str, kind: Kind) -> bool {
    let rel = file.strip_prefix(UI_SRC).and_then(|s| s.strip_prefix('/')).unwrap_or(file);
    match kind {
        Kind::Button => menu_file(rel) || (rel == "grid.rs" && grid_popup(function)),
        Kind::Separator => menu_surface(rel) || (rel == "grid.rs" && grid_popup(function)),
        Kind::Selectable => true,
        Kind::Popup => !matches!(rel, "dialogs/show.rs" | "grid.rs" | "widgets.rs"),
    }
}

/// Files whose raw buttons belong to the menu/dialog families: the ribbon (host and tabs), the
/// sheet-tab and status bars, and every dialog body. `ribbon.rs` is named separately because it
/// sits beside the `ribbon/` directory rather than in it.
fn menu_file(rel: &str) -> bool {
    rel.starts_with("ribbon/") || rel == "ribbon.rs" || rel == "tabs.rs" || rel.starts_with("dialogs/") || rel == "dialogs.rs"
}

/// Menu/dropdown surfaces for `ui.separator()`: a dialog's rule is a section rule, not a menu row,
/// so dialogs are deliberately absent here (see the module note).
fn menu_surface(rel: &str) -> bool {
    rel.starts_with("ribbon/") || rel == "ribbon.rs" || rel == "tabs.rs"
}

fn grid_popup(function: &str) -> bool {
    function.contains("menu") || GRID_POPUPS.contains(&function)
}

/// The identifier before the match must not continue one (`MyButton::new` is not `Button::new`).
fn starts_a_word(src: &[u8], at: usize) -> bool {
    !at.checked_sub(1).and_then(|i| src.get(i)).copied().is_some_and(is_ident_continue)
}

/// The index of `needle` at or after `from`.
fn find_from(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= hay.len() {
        return None;
    }
    let last = hay.len().checked_sub(needle.len())?;
    let mut i = from;
    while i <= last {
        if hay.get(i..i + needle.len()) == Some(needle) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Every `fn NAME` token in the masked source, at its offset.
fn fn_starts(masked: &[u8]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < masked.len() {
        if masked.get(i) == Some(&b'f') && masked.get(i + 1) == Some(&b'n') && starts_a_word(masked, i) {
            let start = skip_space(masked, i + 2);
            let mut end = start;
            while masked.get(end).is_some_and(|b| is_ident_continue(*b)) {
                end += 1;
            }
            if end > start
                && let Some(name) = masked.get(start..end).and_then(|s| std::str::from_utf8(s).ok())
            {
                out.push((i, name.to_string()));
            }
            i = end.max(i + 1);
            continue;
        }
        i += 1;
    }
    out
}

/// The name of the last `fn` before `at`, or "" above the first one.
fn enclosing_fn(fns: &[(usize, String)], at: usize) -> &str {
    let idx = fns.partition_point(|(start, _)| *start <= at);
    idx.checked_sub(1).and_then(|i| fns.get(i)).map(|(_, name)| name.as_str()).unwrap_or("")
}

/// Mask comments, strings, char literals and raw strings with spaces, keeping every newline so
/// line numbers still match the source.
fn mask(source: &str) -> Vec<u8> {
    let src = source.as_bytes();
    let mut out = src.to_vec();
    let mut i = 0usize;
    while i < src.len() {
        let b = src.get(i).copied().unwrap_or(0);
        if b == b'/' && src.get(i + 1) == Some(&b'/') {
            let end = skip_line_comment(src, i);
            blank(&mut out, i, end);
            i = end.max(i + 1);
            continue;
        }
        if b == b'/' && src.get(i + 1) == Some(&b'*') {
            let end = skip_block_comment(src, i);
            blank(&mut out, i, end);
            i = end.max(i + 1);
            continue;
        }
        if let Some(end) = raw_string_end(src, i) {
            blank(&mut out, i, end);
            i = end.max(i + 1);
            continue;
        }
        if b == b'"' {
            if let Some(end) = string_end(src, i) {
                blank(&mut out, i, end);
                i = end.max(i + 1);
            } else {
                i += 1;
            }
            continue;
        }
        if b == b'\'' {
            if let Some(end) = char_end(src, i) {
                blank(&mut out, i, end);
                i = end.max(i + 1);
            } else {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    out
}

fn blank(out: &mut [u8], from: usize, to: usize) {
    let end = to.min(out.len());
    for slot in out.iter_mut().take(end).skip(from) {
        if *slot != b'\n' {
            *slot = b' ';
        }
    }
}

fn newline_offsets(src: &[u8]) -> Vec<usize> {
    let mut v = Vec::new();
    for (i, b) in src.iter().enumerate() {
        if *b == b'\n' {
            v.push(i);
        }
    }
    v
}

fn line_at(newlines: &[usize], offset: usize) -> usize {
    newlines.partition_point(|p| *p < offset) + 1
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn skip_space(src: &[u8], mut i: usize) -> usize {
    while src.get(i).is_some_and(|b| b.is_ascii_whitespace()) {
        i += 1;
    }
    i
}

fn skip_line_comment(src: &[u8], mut i: usize) -> usize {
    while let Some(b) = src.get(i) {
        if *b == b'\n' {
            return i;
        }
        i += 1;
    }
    i
}

fn skip_block_comment(src: &[u8], i: usize) -> usize {
    let mut depth = 0usize;
    let mut j = i;
    while let Some(b) = src.get(j) {
        if *b == b'/' && src.get(j + 1) == Some(&b'*') {
            depth = depth.saturating_add(1);
            j += 2;
            continue;
        }
        if *b == b'*' && src.get(j + 1) == Some(&b'/') {
            depth = depth.saturating_sub(1);
            j += 2;
            if depth == 0 {
                return j;
            }
            continue;
        }
        j += 1;
    }
    j
}

/// A plain string literal: the index just past the closing quote.
fn string_end(src: &[u8], i: usize) -> Option<usize> {
    if src.get(i) != Some(&b'"') {
        return None;
    }
    let mut j = i + 1;
    while let Some(b) = src.get(j) {
        match *b {
            b'\\' => j = j.saturating_add(2),
            b'"' => return Some(j + 1),
            _ => j += 1,
        }
    }
    None
}

/// `r".."`, `r#".."#` and their byte-string forms: the index just past the closing quote.
fn raw_string_end(src: &[u8], i: usize) -> Option<usize> {
    let mut j = i;
    if src.get(j) == Some(&b'b') {
        j += 1;
    }
    if src.get(j) != Some(&b'r') {
        return None;
    }
    if i > 0 && src.get(i - 1).is_some_and(|b| is_ident_continue(*b)) {
        return None;
    }
    j += 1;
    let mut hashes = 0usize;
    while src.get(j) == Some(&b'#') {
        hashes += 1;
        j += 1;
    }
    if src.get(j) != Some(&b'"') {
        return None;
    }
    let mut k = j + 1;
    while let Some(b) = src.get(k) {
        if *b == b'"' {
            let mut seen = 0usize;
            while seen < hashes && src.get(k + 1 + seen) == Some(&b'#') {
                seen += 1;
            }
            if seen == hashes {
                return Some(k + 1 + hashes);
            }
        }
        k += 1;
    }
    None
}

/// `'a'` (including a non-ASCII char and escapes like the newline one): the index just past the
/// closing quote. `None` for a lifetime, which the caller steps past one byte at a time.
fn char_end(src: &[u8], i: usize) -> Option<usize> {
    if src.get(i) != Some(&b'\'') {
        return None;
    }
    if src.get(i + 1) == Some(&b'\\') {
        let mut j = i + 2;
        while j < i + 16 {
            match src.get(j) {
                Some(b'\'') => return Some(j + 1),
                Some(_) => j += 1,
                None => return None,
            }
        }
        return None;
    }
    let len = utf8_len(src.get(i + 1).copied().unwrap_or(0));
    if len > 0 && src.get(i + 1 + len) == Some(&b'\'') { Some(i + 2 + len) } else { None }
}

/// How many bytes the UTF-8 character starting with `b` takes, or 0 when `b` cannot start one.
fn utf8_len(b: u8) -> usize {
    if b < 0x80 {
        1
    } else if b >> 5 == 0b110 {
        2
    } else if b >> 4 == 0b1110 {
        3
    } else if b >> 3 == 0b11110 {
        4
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIBBON: &str = "crates/ui-egui/src/ribbon/demo.rs";
    const GRID: &str = "crates/ui-egui/src/grid.rs";
    const SHOW: &str = "crates/ui-egui/src/dialogs/show.rs";
    const WIDGETS: &str = "crates/ui-egui/src/widgets.rs";
    const FIND: &str = "crates/ui-egui/src/dialogs/find.rs";

    fn found(file: &str, source: &str) -> Vec<(usize, Kind, String)> {
        scan_source(file, source).into_iter().map(|h| (h.line, h.kind, h.function)).collect()
    }

    #[test]
    fn finds_raw_widgets_but_not_comments_or_strings() {
        let src = "\
fn demo(ui: &mut egui::Ui) {
    ui.button(\"Raw\");
    // ui.button(\"A comment is not a call\");
    let s = \"ui.button(\\\"a string is not a call\\\")\";
    let r: &str = r#\"ui.separator()\"#;
    ui.add(egui::Button::new(\"Raw too\"));
    ui
        .button(\"Split over lines\");
    ui.separator();
    ui.add(egui::Button::selectable(true, \"Row\"));
    egui::Window::new(\"w\").show(ui.ctx(), |_ui| {});
    egui::Area::new(egui::Id::new(\"a\")).show(ui.ctx(), |_ui| {});
}
";
        assert_eq!(
            found(RIBBON, src),
            vec![
                (2, Kind::Button, "demo".to_string()),
                (6, Kind::Button, "demo".to_string()),
                (8, Kind::Button, "demo".to_string()),
                (9, Kind::Separator, "demo".to_string()),
                (10, Kind::Selectable, "demo".to_string()),
                (11, Kind::Popup, "demo".to_string()),
                (12, Kind::Popup, "demo".to_string()),
            ],
            "comments, strings, the raw string and the char/byte forms are not calls"
        );
    }

    #[test]
    fn grid_is_read_only_inside_its_menu_and_popup_functions() {
        let src = "\
fn paint(ui: &mut egui::Ui) {
    ui.button(\"sheet chrome, not a menu\");
    ui.add(egui::Button::new(\"still not a popup\"));
}
fn filter_menu(ui: &mut egui::Ui) {
    ui.button(\"menu row\");
    ui.separator();
}
fn list_picker(ui: &mut egui::Ui) {
    ui.add(egui::Button::new(\"popup row\"));
}
fn error_check_tag(ui: &mut egui::Ui) {
    ui.separator();
}
";
        assert_eq!(
            found(GRID, src),
            vec![
                (6, Kind::Button, "filter_menu".to_string()),
                (7, Kind::Separator, "filter_menu".to_string()),
                (10, Kind::Button, "list_picker".to_string()),
                (13, Kind::Separator, "error_check_tag".to_string()),
            ],
            "the sheet's own buttons are not menu code"
        );
    }

    #[test]
    fn the_shared_implementations_are_exempt_by_function() {
        let src = "\
fn dialog_button(ui: &mut egui::Ui) {
    ui.add(egui::Button::new(\"OK\"));
}
fn body(ui: &mut egui::Ui) {
    ui.button(\"Raw\");
}
";
        assert_eq!(found(SHOW, src), vec![(5, Kind::Button, "body".to_string())], "the raw button inside dialog_button is the family");

        let list = "fn list_row(ui: &mut egui::Ui) {\n    ui.add(egui::Button::selectable(true, \"row\"));\n}\n";
        assert!(found(WIDGETS, list).is_empty(), "selectable inside the shared list row is the family");
    }

    #[test]
    fn a_dialog_separator_is_a_section_rule_and_is_not_scanned() {
        let src = "\
fn find(ui: &mut egui::Ui) {
    ui.separator();
    ui.button(\"Find Next\");
}
";
        assert_eq!(
            found(FIND, src),
            vec![(3, Kind::Button, "find".to_string())],
            "the dialog's full-width rule has no shared menu-row replacement, so it is left out"
        );
    }

    #[test]
    fn the_baseline_counts_each_file_and_kind() {
        let before = scan_source(RIBBON, "fn f(ui: &mut egui::Ui) {\n    ui.button(\"a\");\n}\n");
        let baseline = parse_baseline(&render(&before)).expect("the baseline parses");
        verify(&baseline, &before).expect("a finding already in the baseline passes --check");

        let after = scan_source(RIBBON, "fn f(ui: &mut egui::Ui) {\n    ui.button(\"a\");\n    ui.button(\"b\");\n}\n");
        let err = verify(&baseline, &after).expect_err("a new finding fails --check");
        assert!(err.contains("1 raw widget"), "{err}");
        assert!(err.contains(&format!("{RIBBON}:3")), "the failure names the file and line: {err}");
        assert!(err.contains("ui.button(\"b\")"), "the failure shows the line: {err}");

        let gone = scan_source(RIBBON, "fn f(ui: &mut egui::Ui) {\n    let _ = 1;\n}\n");
        assert!(verify(&baseline, &gone).is_ok(), "a removed finding is the ratchet clicking down");
    }

    #[test]
    fn baseline_round_trips_through_the_tab_format() {
        let hits = scan_source(RIBBON, "fn f(ui: &mut egui::Ui) {\n    ui.button(\"a\");\n}\n");
        let text = render(&hits);
        assert!(text.contains(&format!("{RIBBON}:2\tbutton")), "{text}");
        assert_eq!(parse_baseline(&text).expect("the rendered baseline parses"), vec![Row { file: RIBBON.to_string(), line: 2, kind: Kind::Button }]);
        assert!(parse_baseline("not a row").is_err(), "a malformed row is an error, not a silent skip");
        assert!(parse_baseline("a.rs:x\tbutton").is_err());
        assert!(parse_baseline("a.rs:1\twidget").is_err());
    }
}
