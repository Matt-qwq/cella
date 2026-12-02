//! `cargo xtask corpus <dir>`: open every `.xlsx` in a directory through Cella, report each
//! workbook's warnings, save and reopen a sample to prove the writer keeps what the reader read,
//! and (when python + openpyxl are installed) read the saved copy back through a foreign parser.
//!
//! The run never writes into the corpus directory: saved copies go to a temporary directory that
//! is removed afterwards. A directory over the caps is refused, not sampled.
//!
//! `--no-openpyxl` skips the foreign readback; `--all` saves and reopens every file (the default is
//! one in five); `--recursive` descends into subdirectories (eight levels at most).

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

use cella_engine::core::Value;
use cella_engine::model::Workbook;

/// Most workbooks one run reads, and the most bytes it will read in total.
const MAX_FILES: usize = 2_000;
const MAX_TOTAL_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// A workbook bigger than this is reported and skipped (the engine has its own limits).
const MAX_FILE_BYTES: u64 = 200 * 1024 * 1024;
/// Deepest subdirectory `--recursive` descends.
const MAX_DEPTH: usize = 8;

/// Where `--fetch` puts the pinned corpus when no directory is named.
const PINNED_DIR: &str = "target/pinned-corpus";
/// The independent-application probe (`--excel`): opens each saved copy and the published file it
/// came from, so a file that was already broken cannot be blamed on our writer.
const EXCEL_PS1: &str = include_str!("excel_open.ps1");
/// The manifest of the pinned corpus, relative to the repository root (xtask runs there).
const PINNED_MANIFEST: &str = "corpus/pinned.txt";

/// One file of the pinned corpus, as the manifest pins it.
struct PinnedFile {
    name: String,
    size: u64,
    sha256: String,
}

#[derive(Default)]
struct FileResult {
    name: String,
    size: u64,
    sheets: usize,
    cells: usize,
    warnings: usize,
    /// The warning texts (capped): the first ones are worth reading when a run finds a new class.
    warning_texts: Vec<String>,
    /// `Some(Ok(()))` when the file was saved and reopened and the digest matched.
    round_trip: Option<Result<(), String>>,
    /// The openpyxl readback of the saved copy, when it ran.
    foreign: Option<Result<usize, String>>,
    /// The saved copy's file name, when one was written (for `--keep`).
    saved: Option<String>,
    error: Option<String>,
}

impl FileResult {
    fn ok(&self) -> bool {
        self.error.is_none() && self.round_trip.as_ref().is_none_or(|r| r.is_ok())
    }
}

fn main_usage() -> &'static str {
    "usage: cargo xtask corpus <dir> [--recursive] [--all] [--no-openpyxl] [--keep <dir>] [--excel]\n       cargo xtask corpus --fetch [<dir>]   (the pinned corpus, corpus/pinned.txt)"
}

/// `corpus/pinned.txt`: the download prefix and every file. A malformed line, a name that is not a
/// plain file name (a path would escape the corpus directory) or a short hash is an error — the
/// manifest is committed data, so a broken one is a bug, never something to skip past.
fn parse_manifest(text: &str) -> Result<(String, Vec<PinnedFile>), String> {
    let mut prefix = String::new();
    let mut files = Vec::new();
    for (at, line) in text.lines().enumerate() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') || line == "name\tsize\tsha256" {
            continue;
        }
        if let Some(rest) = line.strip_prefix("url ") {
            prefix = rest.trim().to_string();
            continue;
        }
        let mut parts = line.split('\t');
        let (Some(name), Some(size), Some(sha), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
            return Err(format!("{PINNED_MANIFEST}:{}: expected `name<TAB>size<TAB>sha256`", at + 1));
        };
        if name.is_empty() || name.contains(['/', '\\']) || name.contains("..") {
            return Err(format!("{PINNED_MANIFEST}:{}: {name:?} is not a plain file name", at + 1));
        }
        let size: u64 = size.parse().map_err(|_| format!("{PINNED_MANIFEST}:{}: {size:?} is not a byte count", at + 1))?;
        if size == 0 {
            return Err(format!("{PINNED_MANIFEST}:{}: {name} is pinned empty", at + 1));
        }
        if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("{PINNED_MANIFEST}:{}: {name} needs a 64-digit sha256", at + 1));
        }
        files.push(PinnedFile { name: name.to_string(), size, sha256: sha.to_ascii_lowercase() });
    }
    if prefix.is_empty() || files.is_empty() {
        return Err(format!("{PINNED_MANIFEST}: needs a `url` line and at least one file"));
    }
    if !prefix.starts_with("https://") {
        return Err(format!("{PINNED_MANIFEST}: the corpus is fetched over https only, not {prefix:?}"));
    }
    Ok((prefix, files))
}

/// Fetches what `corpus/pinned.txt` names into `dir`, keeping files that already match, and
/// refuses the run when a download does not match its pin. The corpus is fetched, never committed.
fn fetch_pinned(dir: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(PINNED_MANIFEST).map_err(|e| format!("{PINNED_MANIFEST}: {e}"))?;
    let (prefix, files) = parse_manifest(&text)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let missing = files.iter().filter(|f| check_pinned(&dir.join(&f.name), f).is_err()).count();
    println!("corpus: {} pinned file(s), {missing} to fetch from {prefix}", files.len());
    for file in &files {
        let path = dir.join(&file.name);
        if check_pinned(&path, file).is_ok() {
            continue;
        }
        download(&format!("{prefix}{}", file.name), &path)?;
        check_pinned(&path, file).map_err(|e| format!("{e} — the download does not match its pin"))?;
    }
    Ok(())
}

/// Whether `path` is the file the manifest pins: same byte count and same sha256.
fn check_pinned(path: &Path, file: &PinnedFile) -> Result<(), String> {
    let meta = std::fs::metadata(path).map_err(|_| format!("{}: missing", file.name))?;
    if !meta.is_file() {
        return Err(format!("{}: not a file", file.name));
    }
    if meta.len() != file.size {
        return Err(format!("{}: {} bytes, the manifest says {}", file.name, meta.len(), file.size));
    }
    let got = sha256(path)?;
    if !got.eq_ignore_ascii_case(&file.sha256) {
        return Err(format!("{}: sha256 {got}, the manifest says {}", file.name, file.sha256));
    }
    Ok(())
}

/// Downloads `url` to `dest` through the system `curl`, through a temporary name so a failed or
/// partial download never looks like a corpus file.
fn download(url: &str, dest: &Path) -> Result<(), String> {
    let tmp = dest.with_extension("part");
    let mut curl = Command::new("curl");
    curl.args(["-fsSL", "--retry", "2", "-o"]).arg(&tmp).arg(url);
    // curl reads proxies from the environment only, and a Windows machine's proxy lives in the
    // registry (that is the one the browser and PowerShell use). Hand it the same one. macOS
    // and Linux already set the environment variables their package managers use.
    if let Some(proxy) = proxy_url() {
        curl.env("http_proxy", &proxy).env("https_proxy", &proxy);
    }
    let status = curl.status().map_err(|e| format!("curl: {e} (fetching the pinned corpus needs curl on PATH)"))?;
    if !status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("downloading {url} failed ({status})"));
    }
    std::fs::rename(&tmp, dest).map_err(|e| format!("{}: {e}", dest.display()))
}

/// The proxy the machine uses, in the form curl wants: the environment's first, then (on
/// Windows) the system setting under `Internet Settings`.
fn proxy_url() -> Option<String> {
    for key in ["https_proxy", "HTTPS_PROXY", "http_proxy", "HTTP_PROXY", "all_proxy", "ALL_PROXY"] {
        if let Some(value) = std::env::var_os(key).map(|v| v.to_string_lossy().into_owned()).filter(|v| !v.is_empty()) {
            return Some(value);
        }
    }
    #[cfg(windows)]
    {
        let out = Command::new("reg")
            .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings", "/v", "ProxyServer"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let server = text.split_whitespace().last()?.to_string();
        if server.is_empty() || !server.contains(':') { None } else { Some(format!("http://{server}")) }
    }
    #[cfg(not(windows))]
    None
}

/// The file's sha256, lowercase hex.
fn sha256(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    use std::fmt::Write as _;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let mut hex = String::with_capacity(64);
    for byte in hasher.finalize() {
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

/// Where the corpus comes from: the directory named on the command line, or the pinned corpus
/// when `--fetch` asks for it.
///
/// A separate function because `dir.unwrap_or(if fetch { .. } else { return Err(..) })` looked
/// right and was not: `unwrap_or` takes its argument eagerly, so the `return` fired even when a
/// directory was given, and the runner could not be pointed at a local folder at all.
fn corpus_dir(dir: Option<&str>, fetch: bool) -> Option<&str> {
    dir.or(if fetch { Some(PINNED_DIR) } else { None })
}

/// The independent-application half of the corpus run (`--excel`): each saved copy is opened in an
/// installed spreadsheet application, with the published file opened first as the control. A file
/// the application refuses *before* Cella touched it says nothing about our writer; one it accepts
/// as published and refuses afterwards is a defect.
fn excel_check(dir: &Path) -> Result<(usize, usize), String> {
    let manifest = dir.join("saved-copies.tsv");
    if !manifest.is_file() {
        return Err(format!("{}: no saved copies to open (the check needs --keep)", manifest.display()));
    }
    let Some(shell) = powershell() else {
        return Err("--excel needs PowerShell and a spreadsheet application installed on this machine".into());
    };
    let script = dir.join("excel-open.ps1");
    std::fs::write(&script, EXCEL_PS1).map_err(|e| format!("can't write {}: {e}", script.display()))?;
    let copies = dir.join("excel-out");
    let output = Command::new(&shell)
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script)
        .arg("-Manifest")
        .arg(&manifest)
        .arg("-Out")
        .arg(&copies)
        .output()
        .map_err(|e| format!("{shell}: {e}"))?;
    if output.status.code() == Some(2) {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let (mut opened, mut refused_before) = (0usize, 0usize);
    let mut refused_after: Vec<String> = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut parts = line.split('\t');
        let (Some(result), Some(name)) = (parts.next(), parts.next()) else { continue };
        match result {
            "opened" => opened += 1,
            "refused-before" => {
                refused_before += 1;
                println!("     . {name}: the published file is refused too, so it is not our writer");
            }
            "REFUSED-AFTER" => {
                println!("     x {name}: refused only after Cella saved it");
                refused_after.push(name.to_string());
            }
            _ => {}
        }
    }
    if !refused_after.is_empty() {
        return Err(format!("{} saved workbook(s) could not be opened: {}", refused_after.len(), refused_after.join(", ")));
    }
    if opened + refused_before == 0 {
        return Err("the application opened nothing; the check did not run".into());
    }
    Ok((opened, refused_before))
}

/// The shell the `--excel` probe runs in. Windows PowerShell is on every supported Windows install;
/// `pwsh` is the fallback for one that has replaced it.
fn powershell() -> Option<String> {
    for candidate in ["powershell", "pwsh"] {
        let ok = Command::new(candidate).args(["-NoProfile", "-Command", "exit 0"]).output().map(|o| o.status.success()).unwrap_or(false);
        if ok {
            return Some(candidate.to_string());
        }
    }
    None
}

pub fn run(args: &[&str]) -> Result<(), String> {
    let mut dir: Option<&str> = None;
    let mut recursive = false;
    let mut all = false;
    let mut openpyxl = true;
    let mut keep: Option<PathBuf> = None;
    let mut fetch = false;
    let mut excel = false;
    let mut i = 0;
    while i < args.len() {
        match args.get(i).copied().unwrap_or_default() {
            "--recursive" => recursive = true,
            "--all" => all = true,
            "--fetch" => fetch = true,
            "--no-openpyxl" => openpyxl = false,
            "--excel" => excel = true,
            "--keep" => {
                i += 1;
                let dir = args.get(i).ok_or_else(|| {
                    format!(
                        "--keep needs a directory
{}",
                        main_usage()
                    )
                })?;
                keep = Some(PathBuf::from(dir));
            }
            s if s.starts_with('-') => {
                return Err(format!(
                    "unknown flag `{s}`
{}",
                    main_usage()
                ));
            }
            s if dir.is_none() => dir = Some(s),
            s => {
                return Err(format!(
                    "unexpected argument `{s}`
{}",
                    main_usage()
                ));
            }
        }
        i += 1;
    }
    let Some(dir) = corpus_dir(dir, fetch) else {
        return Err(format!("missing the corpus directory\n{}", main_usage()));
    };
    if fetch {
        fetch_pinned(Path::new(dir))?;
    }
    let path = Path::new(dir);
    if !path.is_dir() {
        return Err(format!("{dir} is not a directory"));
    }
    let python = if openpyxl { python_with_openpyxl() } else { None };
    let mut files = Vec::new();
    collect(path, recursive, 0, &mut files)?;
    files.sort();
    // A synced folder (OneDrive, Baidu Sync and the like) can hold online-only placeholders: the
    // file is listed but reading it fails with "cloud file provider is not running". They are not
    // corpus evidence, so say how many were left out rather than reporting them as broken.
    let before = files.len();
    files.retain(|f| !is_cloud_placeholder(f));
    let cloud = before - files.len();
    if files.is_empty() {
        return Err(format!("{dir} has no readable .xlsx workbooks (the corpus standard expects .xlsx)"));
    }
    if files.len() > MAX_FILES {
        return Err(format!("{dir} has {} workbooks; the cap is {MAX_FILES} — split the corpus", files.len()));
    }
    let mut total = 0u64;
    for f in &files {
        let size = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
        if size > MAX_FILE_BYTES {
            return Err(format!("{} is {size} bytes, over the {MAX_FILE_BYTES}-byte per-file cap", f.display()));
        }
        total = total.saturating_add(size);
        if total > MAX_TOTAL_BYTES {
            return Err(format!("the directory is over the {MAX_TOTAL_BYTES}-byte cap"));
        }
    }
    // Saved copies go to a temporary directory that is removed at the end. `--keep` puts them
    // somewhere the caller can open in Excel instead, and leaves them there.
    let keep_dir = keep.as_ref();
    let temp = match keep_dir {
        Some(dir) => dir.clone(),
        None => std::env::temp_dir().join(format!("cella-corpus-{}", std::process::id())),
    };
    if openpyxl || keep_dir.is_some() {
        if keep_dir.is_none() {
            let _ = std::fs::remove_dir_all(&temp);
        }
        std::fs::create_dir_all(&temp).map_err(|e| format!("can't create {}: {e}", temp.display()))?;
    }
    println!("corpus: {} workbook(s) in {}", files.len(), path.display());
    if cloud > 0 {
        println!("corpus: {cloud} cloud-only file(s) skipped (make them available offline to include them)");
    }
    println!();
    println!(
        "{:<44} {:>9} {:>6} {:>9} {:>8} {:>11} {:>8}",
        "file",
        "size",
        "sheets",
        "cells",
        "warnings",
        "save/reopen",
        if python.is_some() { "openpyxl" } else { "" }
    );
    let mut results = Vec::new();
    for (i, f) in files.iter().enumerate() {
        let save = all || i % 5 == 0;
        let r = check(f, save, python.as_deref(), &temp, i);
        print_row(&r);
        if let Some(error) = &r.error {
            println!("     x {error}");
        }
        for warning in &r.warning_texts {
            println!("     ! {warning}");
        }
        results.push(r);
    }
    if openpyxl && keep_dir.is_none() {
        let _ = std::fs::remove_dir_all(&temp);
    }
    if let Some(dir) = keep_dir {
        let mut manifest = String::from(
            "source	saved
",
        );
        for r in &results {
            if let Some(saved) = &r.saved {
                manifest.push_str(&format!(
                    "{}	{}
",
                    r.name, saved
                ));
            }
        }
        let _ = std::fs::write(dir.join("saved-copies.tsv"), manifest);
        println!();
        println!("saved copies kept in {} (see saved-copies.tsv)", dir.display());
    }
    if excel {
        let Some(dir) = keep_dir else {
            return Err(format!(
                "--excel needs --keep <dir>: the application opens the saved copies
{}",
                main_usage()
            ));
        };
        println!();
        println!("excel: opening every workbook twice, the published one first");
        // A file refused only after Cella saved it fails the run inside the check, so reaching this
        // line means nothing Cella wrote was rejected.
        let (opened, refused_before) = excel_check(dir)?;
        println!("excel: {opened} opened; {refused_before} refused as published too, so not our writer's doing");
    }
    let opened = results.iter().filter(|r| r.error.is_none()).count();
    let failed: Vec<&FileResult> = results.iter().filter(|r| !r.ok()).collect();
    let warnings: usize = results.iter().map(|r| r.warnings).sum();
    let saved = results.iter().filter(|r| r.round_trip.is_some()).count();
    let mismatched = results.iter().filter(|r| r.round_trip.as_ref().is_some_and(|x| x.is_err())).count();
    println!();
    println!(
        "{} file(s): {} opened, {} failed, {} warning(s); {} save/reopen, {} mismatch(es){}",
        results.len(),
        opened,
        results.len() - opened,
        warnings,
        saved,
        mismatched,
        match &python {
            Some(p) => format!("; foreign readback with {p}"),
            None => String::new(),
        }
    );
    for r in failed.iter().take(10) {
        if let Some(e) = &r.error {
            println!("  {}: {e}", r.name);
        }
        if let Some(Err(e)) = &r.round_trip {
            println!("  {}: save/reopen: {e}", r.name);
        }
    }
    if failed.is_empty() { Ok(()) } else { Err(format!("{} workbook(s) failed", failed.len())) }
}

fn collect(dir: &Path, recursive: bool, depth: usize, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let entries = std::fs::read_dir(dir).map_err(|e| format!("can't read {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('~') || name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            if recursive {
                collect(&path, recursive, depth + 1, out)?;
            }
            continue;
        }
        if name.to_ascii_lowercase().ends_with(".xlsx") {
            if out.len() >= MAX_FILES {
                return Err(format!("more than {MAX_FILES} workbooks; split the corpus"));
            }
            out.push(path);
        }
    }
    Ok(())
}

fn check(path: &Path, save: bool, python: Option<&str>, temp: &Path, index: usize) -> FileResult {
    let name = path.display().to_string();
    let mut r = FileResult { name: name.clone(), size: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0), ..FileResult::default() };
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            r.error = Some(format!("read: {e}"));
            return r;
        }
    };
    let wb = match cella_engine::io::open_bytes(&name, &bytes) {
        Ok((wb, warnings)) => {
            r.warnings = warnings.len();
            r.warning_texts = warnings.iter().take(20).cloned().collect();
            wb
        }
        Err(e) => {
            r.error = Some(e.to_string());
            return r;
        }
    };
    r.sheets = wb.sheets.len();
    r.cells = wb.sheets.iter().map(|s| s.cells.iter().count()).sum();
    if save {
        r.round_trip = Some(round_trip(&wb, &name, temp, python, &mut r.foreign, index, &mut r.saved));
    }
    r
}

/// Save, reopen and compare a digest; the saved copy is also what openpyxl reads.
fn round_trip(
    wb: &Workbook,
    name: &str,
    temp: &Path,
    python: Option<&str>,
    foreign: &mut Option<Result<usize, String>>,
    index: usize,
    saved: &mut Option<String>,
) -> Result<(), String> {
    let before = digest(wb);
    let bytes = cella_engine::io::save_bytes(wb, name).map_err(|e| e.to_string())?;
    let (back, _) = cella_engine::io::open_bytes(name, &bytes).map_err(|e| format!("reopen: {e}"))?;
    let after = digest(&back);
    let file = temp.join(saved_name(index, name));
    if let Err(e) = std::fs::write(&file, &bytes) {
        if python.is_some() {
            *foreign = Some(Err(format!("write: {e}")));
        }
    } else {
        *saved = Some(file.display().to_string());
        if let Some(py) = python {
            *foreign = Some(read_foreign(py, &file));
        }
    }
    if before == after { Ok(()) } else { Err("the saved copy reads back differently".into()) }
}

/// What a save must keep: sheet names and state, the cell grid (values, formula text, styles),
/// merges, comments, hyperlinks, validation and conditional-format ranges, tables, defined names,
/// pictures, charts and shapes. Volatile or regenerated details (style ids' definitions, chart part
/// bytes, image bytes) are counted, not hashed byte for byte.
fn digest(wb: &Workbook) -> (usize, usize, u64) {
    let mut hasher = DefaultHasher::new();
    for n in &wb.names {
        (n.name.as_str(), n.scope, n.formula.as_str(), n.hidden).hash(&mut hasher);
    }
    let mut cells = 0usize;
    for sheet in &wb.sheets {
        sheet.name.hash(&mut hasher);
        format!("{:?}", sheet.visibility).hash(&mut hasher);
        sheet.freeze.hash(&mut hasher);
        (sheet.view_top_left.row, sheet.view_top_left.col).hash(&mut hasher);
        let mut merges: Vec<(u32, u32, u32, u32)> = sheet.merges.iter().map(|r| (r.start.row, r.start.col, r.end.row, r.end.col)).collect();
        merges.sort_unstable();
        merges.hash(&mut hasher);
        for (cell, comment) in &sheet.comments {
            (cell.row, cell.col, comment.author.as_str(), comment.text.as_str(), comment.threaded).hash(&mut hasher);
        }
        for (cell, link) in &sheet.hyperlinks {
            (cell.row, cell.col, link.target.as_str(), link.tooltip.as_deref(), link.external).hash(&mut hasher);
        }
        for v in &sheet.validations {
            (v.ranges.len(), format!("{:?}", v.kind), format!("{:?}", v.op), v.f1.as_str(), v.f2.as_deref()).hash(&mut hasher);
            for r in &v.ranges {
                (r.start.row, r.start.col, r.end.row, r.end.col).hash(&mut hasher);
            }
        }
        // Priorities are ranks: the writer renumbers them 1..n on save, which keeps the relative
        // order (what Excel applies) but not the absolute numbers a file happened to use.
        let mut cfs: Vec<&cella_engine::model::CondFormat> = sheet.cond_formats.iter().collect();
        cfs.sort_by_key(|c| c.priority);
        for (rank, cf) in cfs.iter().enumerate() {
            (rank, cf.stop_if_true, cf.ranges.len()).hash(&mut hasher);
            for r in &cf.ranges {
                (r.start.row, r.start.col, r.end.row, r.end.col).hash(&mut hasher);
            }
            format!("{:?}", cf.rule).hash(&mut hasher);
        }
        for t in &sheet.tables {
            (t.name.as_str(), t.range.start.row, t.range.start.col, t.range.end.row, t.range.end.col, t.header_row, t.totals_row).hash(&mut hasher);
            for c in &t.columns {
                (c.name.as_str(), format!("{:?}", c.totals), c.formula.as_deref()).hash(&mut hasher);
            }
        }
        for c in &sheet.charts {
            (format!("{:?}", c.kind), c.title.as_deref(), c.legend as u8, c.series.len()).hash(&mut hasher);
            for s in &c.series {
                (s.values.as_str(), s.categories.as_deref(), s.name.as_deref()).hash(&mut hasher);
            }
        }
        (sheet.images.len(), sheet.shapes.len(), sheet.kept_charts.len()).hash(&mut hasher);
        for s in &sheet.shapes {
            (format!("{:?}", s.kind), s.text.as_str(), s.anchor.cell.row, s.anchor.cell.col).hash(&mut hasher);
        }
        for image in &sheet.images {
            (image.mime.as_str(), image.data.len(), image.anchor.cell.row, image.anchor.cell.col).hash(&mut hasher);
        }
        for (c, cell) in sheet.cells.iter() {
            cells += 1;
            (c.row, c.col).hash(&mut hasher);
            value_text(&cell.value).hash(&mut hasher);
            cell.formula.as_ref().and_then(|f| f.text_at(c)).hash(&mut hasher);
            sheet.style_id(c).hash(&mut hasher);
        }
    }
    (wb.sheets.len(), cells, hasher.finish())
}

fn value_text(v: &Value) -> String {
    match v {
        Value::Number(n) => format!("n{n:?}"),
        Value::Text(t) => format!("t{t}"),
        Value::Bool(b) => format!("b{b}"),
        Value::Error(e) => format!("e{}", e.as_str()),
        Value::Empty => "e".into(),
        Value::Array(_) => value_text(&v.scalar()),
    }
}

fn sanitize(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

/// A saved copy's file name: the row's index (unique even when two names sanitize alike) and the
/// workbook's own file name — never the directories above it. Taking the tail of the whole path
/// turned a corpus kept deep in a tree into files called `0000-cella-target_pinned-corpus_…`.
fn saved_name(index: usize, name: &str) -> String {
    let base = Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| name.to_string());
    let base = sanitize(&base);
    let base = base.trim_end_matches("_xlsx");
    let stem: String = base.chars().take(60).collect();
    format!("{index:04}-{stem}.xlsx")
}

/// The installed python with openpyxl, for the foreign readback.
fn python_with_openpyxl() -> Option<String> {
    for candidate in ["python", "python3", "py"] {
        let ok = Command::new(candidate).args(["-c", "import openpyxl"]).output().map(|o| o.status.success()).unwrap_or(false);
        if ok {
            return Some(candidate.to_string());
        }
    }
    None
}

/// How many non-empty cells openpyxl sees in the saved copy.
fn read_foreign(python: &str, file: &Path) -> Result<usize, String> {
    let script = "import sys, openpyxl\nwb = openpyxl.load_workbook(sys.argv[1], data_only=True)\nprint(sum(1 for ws in wb.worksheets for row in ws.iter_rows() for c in row if c.value is not None))";
    let out = Command::new(python).args(["-c", script]).arg(file).output().map_err(|e| format!("can't run {python}: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("openpyxl refused the file").to_string());
    }
    String::from_utf8_lossy(&out.stdout).trim().parse::<usize>().map_err(|e| format!("unexpected openpyxl output: {e}"))
}

/// The file name a table row shows: the last 43 characters, with an ellipsis when it had to be
/// shortened. Characters, not bytes: a path with Chinese (or any non-ASCII) names must not be cut
/// inside a character.
fn short_name(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= 44 {
        return name.to_string();
    }
    let tail: String = chars[chars.len() - 43..].iter().collect();
    format!("…{tail}")
}

fn print_row(r: &FileResult) {
    let round = match &r.round_trip {
        None => "-",
        Some(Ok(())) => "ok",
        Some(Err(_)) => "MISMATCH",
    };
    let foreign = match &r.foreign {
        None => "",
        Some(Ok(n)) => {
            if *n > 0 {
                "ok"
            } else {
                "EMPTY"
            }
        }
        Some(Err(_)) => "FAILED",
    };
    let name = short_name(&r.name);
    println!(
        "{:<44} {:>9} {:>6} {:>9} {:>8} {:>11} {:>8}",
        name,
        human(r.size),
        r.sheets,
        r.cells,
        r.warnings,
        if r.error.is_some() { "FAILED" } else { round },
        foreign
    );
}

/// Whether `path` is a cloud-sync placeholder that is not stored locally. Reading one fails while
/// the provider is not running; on other platforms the attribute does not exist.
fn is_cloud_placeholder(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
        std::fs::metadata(path).is_ok_and(|m| m.file_attributes() & (OFFLINE | RECALL_ON_DATA_ACCESS) != 0)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

fn human(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} kB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod manifest_tests {
    use super::*;

    /// The runner takes its directory from the command line unless `--fetch` asks for the pinned
    /// one. This was broken by an eager `unwrap_or`: every run without `--fetch` failed with
    /// "missing the corpus directory", so a local corpus could not be opened at all.
    #[test]
    fn a_named_directory_is_the_corpus_even_without_fetch() {
        assert_eq!(corpus_dir(Some("tests/corpus"), false), Some("tests/corpus"));
        assert_eq!(corpus_dir(Some("tests/corpus"), true), Some("tests/corpus"), "the named one wins");
        assert_eq!(corpus_dir(None, true), Some(PINNED_DIR), "--fetch falls back to the pinned list");
        assert_eq!(corpus_dir(None, false), None, "nothing named and no --fetch is an error");
    }

    /// The committed manifest itself: every entry names a plain file, a real size and a full
    /// sha256, all fetched over https from one pin. Runs without the network.
    #[test]
    fn the_pinned_manifest_is_well_formed() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../corpus/pinned.txt");
        let text = std::fs::read_to_string(&path).expect("corpus/pinned.txt");
        let (prefix, files) = parse_manifest(&text).expect("a valid manifest");
        assert!(prefix.starts_with("https://"));
        assert!(prefix.contains("/test-data/spreadsheet/"), "{prefix}");
        assert!(files.len() >= 10, "the corpus has {} files", files.len());
        let names: std::collections::HashSet<&str> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names.len(), files.len(), "no file is pinned twice");
        assert!(files.iter().any(|f| f.name.contains("ivot")), "a pivot table is in the corpus");
        assert!(files.iter().any(|f| f.name.contains("chart") || f.name.contains("Chart")), "and a chart");
        assert!(files.iter().any(|f| f.name.contains("omment")), "and comments");
    }

    #[test]
    fn a_manifest_that_could_escape_the_corpus_directory_is_refused() {
        let hostile = "url https://example.com/x/\n../evil.xlsx\t12\t".to_string() + &"a".repeat(64) + "\n";
        assert!(parse_manifest(&hostile).is_err());
        let short = "url https://example.com/x/\na.xlsx\t12\tabc\n";
        assert!(parse_manifest(short).is_err(), "a short hash is not a pin");
        let http = "url http://example.com/x/\na.xlsx\t12\t".to_string() + &"a".repeat(64) + "\n";
        assert!(parse_manifest(&http).is_err(), "the corpus is fetched over https only");
        assert!(parse_manifest("\n").is_err(), "an empty manifest pins nothing");
    }

    #[test]
    fn a_file_that_does_not_match_its_pin_is_refused() {
        let dir = std::env::temp_dir().join(format!("cella-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp dir");
        let path = dir.join("a.xlsx");
        std::fs::write(&path, b"not the pinned bytes").expect("write");
        let file = PinnedFile { name: "a.xlsx".into(), size: 20, sha256: "0".repeat(64) };
        let err = check_pinned(&path, &file).expect_err("a wrong hash is refused");
        assert!(err.contains("sha256"), "{err}");
        let missing = PinnedFile { name: "b.xlsx".into(), size: 1, sha256: "0".repeat(64) };
        assert!(check_pinned(&dir.join("b.xlsx"), &missing).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{check, collect, digest, short_name};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cella-corpus-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sales() -> Vec<u8> {
        let mut s = cella_engine::Session::new();
        s.new_workbook();
        s.execute("file.new", serde_json::json!({"sample": "sales"})).unwrap();
        let wb = (*s.doc().unwrap().wb).clone();
        cella_engine::io::save_bytes(&wb, "sales.xlsx").unwrap()
    }

    #[test]
    fn a_corpus_round_trip_keeps_its_files_and_reopens_its_workbooks() {
        let dir = temp_dir("ok");
        let bytes = sales();
        std::fs::write(dir.join("sales.xlsx"), &bytes).unwrap();
        let mut files = Vec::new();
        collect(&dir, false, 0, &mut files).unwrap();
        assert_eq!(files.len(), 1);
        let before = std::fs::read(&files[0]).unwrap();
        let temp = dir.join("out");
        let r = check(&files[0], true, None, &temp, 0);
        assert!(r.error.is_none(), "{:?}", r.error);
        assert!(r.sheets >= 1 && r.cells > 0);
        assert!(r.round_trip.as_ref().is_some_and(|x| x.is_ok()), "{:?}", r.round_trip);
        // The corpus directory is untouched: no saved copy, the same bytes.
        assert_eq!(std::fs::read(&files[0]).unwrap(), before);
        assert!(!temp.exists() || std::fs::read_dir(&temp).map(|d| d.count()).unwrap_or(0) == 0);
    }

    #[test]
    fn a_saved_copy_keeps_the_workbooks_own_name() {
        let a = super::saved_name(0, "D:/数据/佛山/结果.xlsx");
        let b = super::saved_name(1, "D:/数据/佛山/结果.xlsx");
        assert!(a.starts_with("0000-"), "{a}");
        assert!(a.contains("结果"), "the file name, not the tail of the path: {a}");
        assert!(!a.contains("佛山"), "no directory names: {a}");
        assert_ne!(a, b);
        assert!(a.len() < 80, "{a}");
        assert!(a.ends_with(".xlsx"), "{a}");
    }

    #[test]
    fn a_local_file_is_not_a_cloud_placeholder() {
        let dir = temp_dir("cloud");
        let f = dir.join("local.xlsx");
        std::fs::write(&f, b"x").unwrap();
        assert!(!super::is_cloud_placeholder(&f));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn long_non_ascii_names_are_cut_on_a_character_boundary() {
        let name = "D:/百度同步盘/佛山/一个很长的目录名字/另一个很长很长的目录名字/备份数据表格.xlsx";
        let short = short_name(name);
        assert!(short.starts_with('…'), "{short}");
        assert_eq!(short.chars().count(), 44);
        assert!(short.ends_with("备份数据表格.xlsx"), "{short}");
        assert_eq!(short_name("short.xlsx"), "short.xlsx");
    }

    #[test]
    fn a_broken_workbook_is_reported_not_fatal() {
        let dir = temp_dir("bad");
        std::fs::write(dir.join("broken.xlsx"), b"").unwrap();
        std::fs::write(dir.join("~$locked.xlsx"), b"temporary").unwrap();
        let mut files = Vec::new();
        collect(&dir, false, 0, &mut files).unwrap();
        assert_eq!(files.len(), 1, "the temporary file is skipped");
        let r = check(&files[0], false, None, &dir, 0);
        assert!(r.error.is_some());
        assert!(!r.ok());
        // A digest of the same model does not depend on the run.
        let mut s = cella_engine::Session::new();
        s.new_workbook();
        s.execute("file.new", serde_json::json!({"sample": "sales"})).unwrap();
        let wb = (*s.doc().unwrap().wb).clone();
        assert_eq!(digest(&wb), digest(&wb));
    }
}
