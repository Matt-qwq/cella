//! Opening and saving files: XLSX, legacy XLS import, XLSB and ODS data import, CSV/TSV, JSON (debug), HTML export.

use std::fmt::Write as _;

use cella_core::{CellRef, RangeRef};
use cella_model::{Sheet, Workbook};

use crate::{EngineError, Result};

/// File formats Cella reads or writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Xlsx,
    /// Excel 97-2003 workbook (import only).
    Xls,
    Xlsb,
    Ods,
    Csv,
    Tsv,
    Json,
    Html,
    /// A sheet as a typed, columnar file (export only).
    Parquet,
}

impl FileKind {
    pub fn from_path(path: &str) -> Option<FileKind> {
        let ext = std::path::Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "xlsx" | "xlsm" | "xltx" | "xltm" => FileKind::Xlsx,
            "xls" | "xlt" => FileKind::Xls,
            "xlsb" => FileKind::Xlsb,
            "ods" => FileKind::Ods,
            "csv" => FileKind::Csv,
            "tsv" | "tab" | "txt" => FileKind::Tsv,
            "json" | "scjson" => FileKind::Json,
            "html" | "htm" => FileKind::Html,
            "parquet" | "pq" => FileKind::Parquet,
            _ => return None,
        })
    }
}

/// The error for an encrypted workbook opened without a password contains this. The interface
/// asks for the password when it sees it; programmatic callers pass `password` instead.
pub const PASSWORD_REQUIRED: &str = "is password-protected. Enter its password to open it.";
/// The error for a wrong password contains this.
pub const WRONG_PASSWORD: &str = "The password is incorrect.";
/// The first open warning of a workbook decrypted with its password.
pub const DECRYPTED_NOTICE: &str = "This workbook was password-protected. Cella saves it back with the same password.";
/// The open warning of a workbook whose parts unpack past the usual size limits carries this: it
/// belongs in the info bar, not in a message box — the workbook opened as asked and the line only
/// explains what it took.
pub const ROOMED_FOR_SIZE: &str = "It was opened with room for that";

/// Parses a file's bytes into a workbook. `name` picks the format by extension when the bytes
/// don't say. An encrypted workbook needs [`open_bytes_with_password`].
pub fn open_bytes(name: &str, bytes: &[u8]) -> Result<(Workbook, Vec<String>)> {
    open_bytes_with_password(name, bytes, None)
}

/// [`open_bytes`], first decrypting a password-protected workbook with `password`. Errors never
/// quote the password.
pub fn open_bytes_with_password(name: &str, bytes: &[u8], password: Option<&str>) -> Result<(Workbook, Vec<String>)> {
    open_bytes_with(name, bytes, password, false)
}

/// [`open_bytes_with_password`], and with `csv_as_text` a CSV/TSV/TXT file keeps every field as
/// the text it holds, with no number, date or boolean conversion (identifiers such as GTINs, SKUs
/// and ZIP codes survive). It does not apply to other formats.
pub fn open_bytes_with(name: &str, bytes: &[u8], password: Option<&str>, csv_as_text: bool) -> Result<(Workbook, Vec<String>)> {
    open_bytes_room(name, bytes, password, csv_as_text, false)
}

/// [`open_bytes_with`], and with `force` the workbook is given the room its own parts declare even
/// when that is past the process limits: `file.open {force}` reaches this for a file the person
/// holding it asked to open (see [`room_for`]). An encrypted workbook is decrypted first, so its
/// room is measured on the plain bytes.
pub fn open_bytes_room(name: &str, bytes: &[u8], password: Option<&str>, csv_as_text: bool, force: bool) -> Result<(Workbook, Vec<String>)> {
    if cella_xlsx::sniff(bytes) != cella_xlsx::Format::Encrypted {
        let (mut wb, warnings) = open_plain(name, bytes, csv_as_text, room_of(bytes, force))?;
        fit_imported_rows(&mut wb);
        return Ok((wb, warnings));
    }
    // A scheme no password opens is said straight away, rather than after asking for one.
    let decrypt_error = |e: cella_xlsx::DecryptError| EngineError::Other(decrypt_message(name, e));
    let Some(password) = password else {
        cella_xlsx::check_encryption(bytes).map_err(decrypt_error)?;
        return Err(EngineError::Other(format!("'{name}' {PASSWORD_REQUIRED}")));
    };
    let plain = cella_xlsx::decrypt(bytes, password).map_err(decrypt_error)?;
    if cella_xlsx::sniff(&plain) == cella_xlsx::Format::Encrypted {
        return Err(EngineError::Other(format!("We can't open '{name}': the encrypted file is damaged (it holds another encrypted file).")));
    }
    let (mut wb, mut warnings) = open_plain(name, &plain, csv_as_text, room_of(&plain, force))?;
    fit_imported_rows(&mut wb);
    warnings.insert(0, DECRYPTED_NOTICE.into());
    Ok((wb, warnings))
}

/// Excel auto-fits rows to their tallest font when opening a file: rows without a user-set
/// height grow to fit their content. Rows the file made taller keep their height — our
/// line-height estimate can differ from Excel's, and shrinking files that already look
/// right would be a visible regression. Custom-height rows are left alone entirely.
fn fit_imported_rows(wb: &mut Workbook) {
    // Only a wrapped or larger-than-default font can make a row taller than the sheet's default:
    // without one, every row takes the fast path below, which leaves it as the file had it. A
    // 31.7M-cell report has no such style and this walk used to cost a second of every open.
    let grows = (0..wb.styles.len() as u32).any(|i| {
        let st = wb.styles.get(cella_model::StyleId(i));
        st.font.size > cella_model::DEFAULT_FONT_SIZE || st.align.wrap
    });
    if !grows {
        return;
    }
    for si in 0..wb.sheets.len() {
        let Some(sh) = wb.sheet(si) else { continue };
        let mut rows: Vec<u32> = sh.cells.iter().map(|(c, _)| c.row).collect();
        rows.sort_unstable();
        rows.dedup();
        for row in rows {
            let before = wb.sheet(si).and_then(|sh| sh.rows.get(&row)).and_then(|i| i.size);
            crate::cmd::auto_row_height(wb, si, row);
            let Some(before) = before else { continue };
            let after = wb.sheet(si).and_then(|sh| sh.rows.get(&row)).and_then(|i| i.size);
            if after.is_none_or(|a| before > a + 0.5)
                && let Some(sh) = wb.sheet_mut(si)
            {
                sh.rows.entry(row).or_default().size = Some(before);
            }
        }
    }
}

/// What to tell the user when an encrypted workbook can't be decrypted. Never quotes the password.
fn decrypt_message(name: &str, e: cella_xlsx::DecryptError) -> String {
    match e {
        cella_xlsx::DecryptError::WrongPassword => format!("{WRONG_PASSWORD} Check that Caps Lock is off and try again."),
        cella_xlsx::DecryptError::Unsupported(scheme) => {
            format!("'{name}' uses {scheme} encryption, which Cella can't open yet. Remove the password in Excel and try again.")
        }
        cella_xlsx::DecryptError::Corrupted => format!(
            "We can't open '{name}': the password is right, but the encrypted data has changed since the file was saved (its integrity check failed). Copy the file again from where it came from."
        ),
        cella_xlsx::DecryptError::Malformed(detail) => format!("We can't open '{name}': the encrypted file is damaged ({detail})."),
    }
}

/// The size above which an open spills completed bands to a page file: 200 MiB, unless
/// `CELLA_PAGE_MB` asks for another limit. `0` turns paging off (a folder a sync client watches,
/// or a disk with no room for the spill), and the value is clamped to the 2 GiB the reader accepts,
/// so a typo cannot turn paging off for a huge workbook.
const PAGE_DEFAULT_BYTES: u64 = 200 * 1024 * 1024;

const PAGE_MAX_MB: u64 = 2048;

/// Whether a package of `size` bytes is read with completed bands spilled to a page file.
fn should_page(size: u64) -> bool {
    #[cfg(test)]
    if let Some(forced) = paging_override() {
        return forced;
    }
    let limit = page_limit_bytes();
    limit > 0 && size > limit
}

/// `CELLA_PAGE_MB` in bytes, or [`PAGE_DEFAULT_BYTES`]. Read once: the knob is a diagnostic and
/// a test hook, not something every open should re-parse.
fn page_limit_bytes() -> u64 {
    static LIMIT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *LIMIT.get_or_init(|| match std::env::var("CELLA_PAGE_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(mb) => mb.min(PAGE_MAX_MB).saturating_mul(1024 * 1024),
        None => PAGE_DEFAULT_BYTES,
    })
}

#[cfg(test)]
thread_local! {
    /// Whether this thread's opens page, overriding the size test. The environment is process-global
    /// and unsafe to mutate in edition 2024, so a test that pages a small fixture pins the decision
    /// here instead.
    static PAGE_OVERRIDE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn paging_override() -> Option<bool> {
    PAGE_OVERRIDE.try_with(|c| c.get()).ok().flatten()
}

/// Forces paging for opens on this thread while it is alive. Tests only: production reads the size
/// and `CELLA_PAGE_MB`.
#[cfg(test)]
pub(crate) struct ForcedPaging(Option<bool>);

#[cfg(test)]
impl ForcedPaging {
    /// Paging on, whatever the file's size.
    pub(crate) fn on() -> Self {
        ForcedPaging(PAGE_OVERRIDE.try_with(|c| c.replace(Some(true))).unwrap_or(None))
    }
}

#[cfg(test)]
impl Drop for ForcedPaging {
    fn drop(&mut self) {
        let previous = self.0;
        let _ = PAGE_OVERRIDE.try_with(|c| c.set(previous));
    }
}

/// Where a spill beside a document may go and what it may be called: the document's folder and its
/// stem. A bare relative file name has no parent, and its folder is the current directory, which is
/// where the file is. The model skips a UNC folder (network I/O) and applies `CELLA_SPILL`; the
/// fallback directory is left to the system temp directory.
fn spill_place(path: &str) -> (Option<std::path::PathBuf>, Option<String>) {
    let path = std::path::Path::new(path);
    let dir = match path.parent() {
        Some(parent) if parent.as_os_str().is_empty() => Some(std::path::PathBuf::from(".")),
        Some(parent) => Some(parent.to_path_buf()),
        None => None,
    };
    let name = path.file_stem().and_then(|stem| stem.to_str()).map(str::to_owned);
    (dir, name)
}

/// The worksheet functions this engine can calculate: the reader unwraps Google Sheets' export
/// wrapper around a formula only when it can evaluate every function the formula holds (#2871).
fn known_functions() -> cella_xlsx::KnownFunctions {
    cella_xlsx::KnownFunctions::new(&cella_calc::is_known_function)
}

/// Opens a workbook straight from a file, when its parts can be decompressed on demand instead of
/// the whole file arriving as one buffer. `Ok(None)` means this file has to be read whole: an
/// encrypted workbook (the decryption wants every byte), an old binary, ODS or XLSB package (their
/// readers take bytes) or anything that is not a package at all.
///
/// A package large enough to page is read with completed bands spilled beside the document (see
/// [`should_page`] and [`spill_place`]); a workbook opened from bytes has no folder, so its pages
/// go to the temp directory.
pub fn open_from_path(name: &str, path: &str, password: Option<&str>, force: bool) -> Result<Option<(Workbook, Vec<String>)>> {
    open_from_path_progress(name, path, password, force, None)
}

/// [`open_from_path`] counting the rows it parses off `progress`, for the card over the sheet.
pub fn open_from_path_progress(
    name: &str,
    path: &str,
    password: Option<&str>,
    force: bool,
    progress: Option<&cella_xlsx::progress::Progress>,
) -> Result<Option<(Workbook, Vec<String>)>> {
    // A JSON workbook is read into memory whole, so one over the read cap is refused from its size
    // rather than after the read (a malicious 8 GB `.json` must not cost 8 GB of memory first).
    if password.is_none() && matches!(FileKind::from_path(name), Some(FileKind::Json)) {
        let max = crate::json_format::Limits::default().max_bytes;
        // A size the file system will not give is not a refusal: the read itself caps it.
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if size > max {
            return Err(crate::json_format::too_large(size, max));
        }
        return Ok(None);
    }
    if password.is_some() || !matches!(FileKind::from_path(name), Some(FileKind::Xlsx)) {
        return Ok(None);
    }
    script_sandbox_check(path)?;
    let mut file = std::fs::File::open(path).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    let mut head = [0u8; 4];
    let read = std::io::Read::read(&mut file, &mut head).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    if !head[..read].starts_with(b"PK") {
        return Ok(None);
    }
    let size = file.metadata().map_err(|e| EngineError::Other(format!("{path}: {e}")))?.len();
    if size > 2 * 1024 * 1024 * 1024 {
        return Err(EngineError::Other("files larger than 2 GB aren't supported".into()));
    }
    let (spill_dir, spill_name) = spill_place(path);
    // A file the person asked for gets the room its own directory declares, with a tenth of slack:
    // a 300 MB archival report unpacks to gigabytes, and refusing it would be refusing real work.
    let declared = if force { cella_xlsx::declared_sizes_file(std::path::Path::new(path)) } else { None };
    let room = declared.as_ref().map(|(largest, total)| room_for(largest.as_ref().map_or(0, |(_, size)| *size), *total));
    let limits = room.unwrap_or((cella_xlsx::max_part(), cella_xlsx::max_total()));
    let options = cella_xlsx::ReadOptions {
        paging: should_page(size),
        spill_dir,
        spill_name,
        spill_temp: None,
        known_function: known_functions(),
        max_part: Some(limits.0),
        max_total: Some(limits.1),
    };
    let read = match progress {
        Some(p) => cella_xlsx::read_xlsx_file_with_progress(std::path::Path::new(path), options, p),
        None => cella_xlsx::read_xlsx_file_with(std::path::Path::new(path), options),
    };
    let (mut wb, report) = match read {
        Ok(read) => read,
        // A size complaint is the answer, not a reason to load the file to hear it again.
        Err(cella_xlsx::IoError::TooLarge(detail)) => {
            return Err(EngineError::Other(too_large_message(name, &detail, limits)));
        }
        // Some other package named `.xlsx` — an OpenDocument or XLSB file, say: let the reader that
        // knows those formats have the bytes.
        Err(_) => return Ok(None),
    };
    fit_imported_rows(&mut wb);
    let mut warnings = report.warnings;
    if let (Some((largest, total)), Some(room)) = (declared.as_ref(), room)
        && room_grew(room)
    {
        warnings.push(room_warning(largest.as_ref(), *total));
    }
    Ok(Some((wb, warnings)))
}

/// Parses bytes that aren't encrypted.
fn open_plain(name: &str, bytes: &[u8], csv_as_text: bool, room: Option<(u64, u64)>) -> Result<(Workbook, Vec<String>)> {
    let kind = FileKind::from_path(name);
    let sniffed = cella_xlsx::sniff(bytes);
    if sniffed == cella_xlsx::Format::Xls {
        let (wb, report) = cella_xlsx::read_xls(bytes).map_err(|e| EngineError::Other(format!("We can't open '{name}': {e}")))?;
        return Ok((wb, report.warnings));
    }
    if sniffed == cella_xlsx::Format::LegacyBinary {
        return Err(EngineError::Other(format!(
            "'{name}' is a legacy binary file but not an Excel workbook (no workbook stream). Cella can't open it."
        )));
    }
    // Content wins over the extension: an ODS or XLSB package is imported as what it is,
    // whatever it is called; the extension only decides when the bytes don't say.
    let import = match sniffed {
        cella_xlsx::Format::Ods => Some(FileKind::Ods),
        cella_xlsx::Format::Xlsb => Some(FileKind::Xlsb),
        // An XLSX package is never read as ODS/XLSB just because of its name.
        cella_xlsx::Format::Xlsx => None,
        _ => kind.filter(|k| matches!(k, FileKind::Ods | FileKind::Xlsb)),
    };
    if let Some(import) = import {
        let read = if import == FileKind::Ods { cella_xlsx::read_ods } else { cella_xlsx::read_xlsb };
        let (wb, report) = read(bytes).map_err(|e| EngineError::Other(format!("We can't import '{name}': {e}")))?;
        return Ok((wb, report.warnings));
    }
    // Text named `.xlsx` is read as text.
    if sniffed == cella_xlsx::Format::Xlsx || (kind == Some(FileKind::Xlsx) && sniffed != cella_xlsx::Format::Csv) {
        // Above this a workbook's cells would dominate memory; the reader spills completed bands
        // and the model keeps only the pages. The 100M-cell export is 551 MB. A workbook opened
        // from bytes has no folder, so the temp directory is all a spill can use.
        let paging = should_page(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        let limits = room.unwrap_or((cella_xlsx::max_part(), cella_xlsx::max_total()));
        let options = cella_xlsx::ReadOptions {
            paging,
            known_function: known_functions(),
            max_part: Some(limits.0),
            max_total: Some(limits.1),
            ..Default::default()
        };
        let (wb, report) = cella_xlsx::read_xlsx_with(bytes, options).map_err(|e| match e {
            cella_xlsx::IoError::TooLarge(detail) => EngineError::Other(too_large_message(name, &detail, limits)),
            e => EngineError::Other(format!("We can't open '{name}': {e}")),
        })?;
        let mut warnings = report.warnings;
        if room.is_some_and(room_grew)
            && let Some(line) = room_warning_of(bytes)
        {
            warnings.push(line);
        }
        return Ok((wb, warnings));
    }
    match kind {
        Some(FileKind::Json) => {
            // The envelope (version, kept fields) is `crate::json_format`'s business; what follows
            // is the model clean-up every open of a JSON workbook needs.
            let (mut wb, mut warnings) = crate::json_format::read(bytes)?;
            wb.styles.rebuild_index();
            if wb.sheets.is_empty() {
                // A file with no sheets is a broken workbook, but its unknown fields are still the
                // only copy of whatever a newer build wrote there.
                let mut fresh = Workbook::new();
                fresh.json_kept = std::mem::take(&mut wb.json_kept);
                fresh.json_envelope = std::mem::take(&mut wb.json_envelope);
                wb = fresh;
            }
            // The file's band placement and cell count are derived state: rebuild them from the
            // cells themselves, dropping what is outside the sheet grid (#1008).
            let dropped: usize = wb.sheets.iter_mut().map(|sh| std::sync::Arc::make_mut(sh).cells.rebuild()).sum();
            if dropped > 0 {
                warnings.push(format!("{name}: {dropped} cells outside the 1,048,576 × 16,384 grid were dropped"));
            }
            Ok((wb, warnings))
        }
        Some(FileKind::Tsv) => {
            let opts = cella_xlsx::CsvOptions { delimiter: b'\t', parse_values: !csv_as_text, ..Default::default() };
            let mut wb = cella_xlsx::read_csv(bytes, &opts).map_err(|e| EngineError::Other(e.to_string()))?;
            // Tab is what makes it a .tsv/.txt; saved as .csv it gets the CSV default.
            wb.csv_delimiter = None;
            rename_first_sheet(&mut wb, name);
            Ok((wb, vec![]))
        }
        _ => {
            let opts = cella_xlsx::CsvOptions { delimiter: 0, parse_values: !csv_as_text, ..Default::default() };
            let mut wb = cella_xlsx::read_csv(bytes, &opts).map_err(|e| EngineError::Other(e.to_string()))?;
            rename_first_sheet(&mut wb, name);
            Ok((wb, vec![]))
        }
    }
}

/// What to tell the user when a package's parts unpack to more than the reader accepts: the part and
/// its size (the reader's own message names them), the two limits, why they are there, and what gets
/// the data in. The limits guard against damaged or malicious files, not against real work — a
/// report of a million records can outgrow them — so the message says both what to do instead and
/// how to raise them, and never presents the size as a refusal to hear.
fn too_large_message(name: &str, detail: &str, limits: (u64, u64)) -> String {
    if !detail.contains("unpack") {
        // A limit inside the format itself (an .xls record count, an ODS attribute): nothing raises it.
        return format!("We can't open '{name}': {detail}.");
    }
    let (part_limit, total_limit) = (limits.0 >> 20, limits.1 >> 20);
    format!(
        "We can't open '{name}': {detail}. Cella allows {part_limit} MB in one part and {total_limit} MB in \
         all, a guard against damaged or malicious files, and a report of a million records can outgrow \
         it. To open this workbook, save a copy holding fewer rows (each part is checked on its own), or \
         save the sheet as CSV, which keeps only its values. An interface opens a workbook this size \
         when the person who picked it says so; CELLA_MAX_PART_MB and CELLA_MAX_TOTAL_MB raise the \
         limits for every open."
    )
}

/// The room a workbook that unpacks past the process limits is given when the person holding it
/// asked to open it: its own declared sizes plus a tenth, and a ceiling — a package claiming a
/// bomb's 10 GB is still refused rather than believed.
fn room_for(largest_part: u64, total: u64) -> (u64, u64) {
    const CEILING: u64 = 8 * 1024 * 1024 * 1024;
    let grow = |size: u64| size.saturating_add(size / 10).saturating_add(16 * 1024 * 1024).min(CEILING);
    // Never less than the process limits: a file that fits is read exactly as it would be unasked.
    let defaults = (cella_xlsx::max_part(), cella_xlsx::max_total());
    let total = grow(total).min(CEILING).max(defaults.1);
    let part = grow(largest_part).min(CEILING).max(defaults.0).min(total);
    (part, total)
}

/// Whether the room given to a file went past the process limits — the only case worth telling the
/// reader about, because it is the only case the open would otherwise have refused.
fn room_grew(room: (u64, u64)) -> bool {
    room != (cella_xlsx::max_part(), cella_xlsx::max_total())
}

/// [`room_for`] for bytes already in memory; `None` unless `force`.
fn room_of(bytes: &[u8], force: bool) -> Option<(u64, u64)> {
    if !force {
        return None;
    }
    let (largest, total) = cella_xlsx::declared_sizes(bytes)?;
    Some(room_for(largest.as_ref().map_or(0, |(_, size)| *size), total))
}

/// [`room_warning`] for a package already in memory.
fn room_warning_of(bytes: &[u8]) -> Option<String> {
    let (largest, total) = cella_xlsx::declared_sizes(bytes)?;
    Some(room_warning(largest.as_ref(), total))
}

/// What the interface says after a workbook the usual limits would refuse was opened anyway: what
/// it declares, what it was compared against, and that the room is why it opened.
fn room_warning(largest: Option<&(String, u64)>, total: u64) -> String {
    let part = match largest {
        Some((name, size)) => format!(" (its largest part {name} to {} MB)", size >> 20),
        None => String::new(),
    };
    format!(
        "This workbook's parts unpack to {} MB{part}, more than Cella's usual {} MB in one part and {} MB in all. {ROOMED_FOR_SIZE}, which takes about as much memory as it unpacks to.",
        total >> 20,
        cella_xlsx::max_part() >> 20,
        cella_xlsx::max_total() >> 20
    )
}

/// A CSV opens as a sheet named after the file (like Excel).
fn rename_first_sheet(wb: &mut Workbook, path: &str) {
    let stem = std::path::Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or("Sheet1");
    let clean: String = stem.chars().filter(|c| !matches!(c, ':' | '\\' | '/' | '?' | '*' | '[' | ']')).take(31).collect();
    let clean = clean.trim_matches('\'').to_string();
    // "History" is reserved (see `Workbook::check_sheet_name`): keep the default name instead.
    if !clean.is_empty()
        && !clean.eq_ignore_ascii_case("History")
        && let Some(sh) = wb.sheet_mut(0)
    {
        sh.name = clean;
    }
}

/// Encodes a workbook in the format chosen by `path`'s extension.
pub fn save_bytes(wb: &Workbook, path: &str) -> Result<Vec<u8>> {
    save_bytes_with_password(wb, path, None)
}

/// The encryption scheme a password-protected save writes. Re-exported so callers of the file
/// commands and of this module name the same type, and so `Default` (Agile) is one definition.
pub use cella_xlsx::EncryptionScheme;

/// [`save_bytes`] with an optional password: an `.xlsx` is wrapped in the default encryption
/// scheme (Agile), so the protection the file had is not silently dropped. A format that can't
/// hold a password refuses one instead of writing the file unprotected.
pub fn save_bytes_with_password(wb: &Workbook, path: &str, password: Option<&str>) -> Result<Vec<u8>> {
    save_bytes_with(wb, path, password, EncryptionScheme::default())
}

/// [`save_bytes_with_password`] with the scheme asked for (`agile` — the default — or
/// `standard`).
pub fn save_bytes_with(wb: &Workbook, path: &str, password: Option<&str>, scheme: EncryptionScheme) -> Result<Vec<u8>> {
    // An unknown or missing extension is refused rather than written as an XLSX under that name:
    // a typo like `.cvs` would otherwise produce a file no other app recognises.
    let Some(kind) = FileKind::from_path(path) else {
        let name = std::path::Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path);
        return Err(EngineError::Other(format!("{name}: unknown file format. Save as .xlsx, .csv, .tsv, .json or .html.")));
    };
    save_bytes_as_with(wb, path, kind, password, scheme)
}

/// Encodes a workbook as `kind`, whatever `path`'s extension says.
pub fn save_bytes_as(wb: &Workbook, path: &str, kind: FileKind) -> Result<Vec<u8>> {
    save_bytes_as_with_password(wb, path, kind, None)
}

/// [`save_bytes_as`] with an optional password, which only an `.xlsx` package can hold.
pub fn save_bytes_as_with_password(wb: &Workbook, path: &str, kind: FileKind, password: Option<&str>) -> Result<Vec<u8>> {
    save_bytes_as_with(wb, path, kind, password, EncryptionScheme::default())
}

/// [`save_bytes_as_with_password`] with the encryption scheme asked for.
pub fn save_bytes_as_with(wb: &Workbook, path: &str, kind: FileKind, password: Option<&str>, scheme: EncryptionScheme) -> Result<Vec<u8>> {
    let bytes = encode(wb, path, kind)?;
    let Some(password) = password.filter(|p| !p.is_empty()) else { return Ok(bytes) };
    if kind != FileKind::Xlsx {
        return Err(EngineError::Other(
            "Only .xlsx workbooks can be password-protected. Save as .xlsx to keep the password, or save without one.".into(),
        ));
    }
    cella_xlsx::encrypt_workbook_as(&bytes, password, scheme).map_err(|e| EngineError::Other(format!("We can't password-protect this workbook: {e}")))
}

/// [`save_bytes_as_with`] with a progress counter: the `.xlsx` writer counts its rows off it, so a
/// save card can fill a track. Every other format is written whole and reports nothing.
pub fn save_bytes_as_with_progress(
    wb: &Workbook,
    path: &str,
    kind: FileKind,
    password: Option<&str>,
    scheme: EncryptionScheme,
    progress: Option<&cella_xlsx::progress::Progress>,
) -> Result<Vec<u8>> {
    let bytes = match (kind, progress) {
        (FileKind::Xlsx, Some(p)) => {
            let book = std::path::Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or_default();
            cella_xlsx::write_xlsx_with_progress(wb, cella_xlsx::XlsxKind::from_path(path), Some(book), p)
                .map_err(|e| EngineError::Other(e.to_string()))?
        }
        _ => encode(wb, path, kind)?,
    };
    let Some(password) = password.filter(|p| !p.is_empty()) else { return Ok(bytes) };
    if kind != FileKind::Xlsx {
        return Err(EngineError::Other(
            "Only .xlsx workbooks can be password-protected. Save as .xlsx to keep the password, or save without one.".into(),
        ));
    }
    cella_xlsx::encrypt_workbook_as(&bytes, password, scheme).map_err(|e| EngineError::Other(format!("We can't password-protect this workbook: {e}")))
}

fn encode(wb: &Workbook, path: &str, kind: FileKind) -> Result<Vec<u8>> {
    let sheet = wb.active_sheet;
    match kind {
        // The extension picks the package kind; only the macro-enabled kinds (.xlsm, .xltm) carry
        // the VBA project, so any other name saves without it, as Excel does.
        FileKind::Xlsx => {
            let book = std::path::Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or_default();
            cella_xlsx::write_xlsx_named(wb, cella_xlsx::XlsxKind::from_path(path), book).map_err(|e| EngineError::Other(e.to_string()))
        }
        FileKind::Xls => {
            Err(EngineError::Other("Excel 97-2003 (.xls) is supported for import only. Save as .xlsx or another supported export format.".into()))
        }
        FileKind::Xlsb => Err(EngineError::Other("XLSB is supported for data import only. Save as .xlsx or another supported export format.".into())),
        FileKind::Ods => Err(EngineError::Other("ODS is supported for data import only. Save as .xlsx or another supported export format.".into())),
        // A workbook read from CSV keeps the separator it was read with (a `;` file stays `;`).
        FileKind::Csv => wb.sheet(sheet).map(|sh| csv(wb, sh, wb.csv_delimiter.unwrap_or(b','))).transpose().map(Option::unwrap_or_default),
        FileKind::Tsv => wb.sheet(sheet).map(|sh| csv(wb, sh, b'\t')).transpose().map(Option::unwrap_or_default),
        FileKind::Json => crate::json_format::write(wb),
        FileKind::Html => to_html(wb, sheet).map(String::into_bytes),
        FileKind::Parquet => match wb.sheet(sheet) {
            Some(sh) => cella_parquet::export_sheet(sh, cella_parquet::Options::default())
                .map(|(bytes, _)| bytes)
                .map_err(|e| EngineError::Other(e.to_string())),
            None => Ok(Vec::new()),
        },
    }
}

/// [`save_bytes`] for the file at `path`: relative paths to linked workbooks are rewritten for
/// its folder, so they still name the same files.
pub fn save_file_bytes(wb: &Workbook, path: &str) -> Result<Vec<u8>> {
    match source_dir(path).and_then(|f| cella_xlsx::rebase_links(wb, &f)) {
        Some(rebased) => save_bytes(&rebased, path),
        None => save_bytes(wb, path),
    }
}

/// The folder of the file at `path`, which relative paths to linked workbooks are relative to.
pub fn source_dir(path: &str) -> Option<std::path::PathBuf> {
    std::path::absolute(path).ok()?.parent().map(std::path::Path::to_path_buf)
}

/// The file at `path` as `CELL("filename")` reports it: absolute, so the folder is the one the
/// user sees. A workbook that arrived as bytes has no path and keeps only its name.
pub fn source_path(path: &str) -> Option<std::path::PathBuf> {
    std::path::absolute(path).ok()
}

/// Save As CSV/Text writes "the text and values as they are displayed in cells" with "all
/// characters in each cell" (Microsoft Support, *Excel formatting and features that are not
/// transferred to other file formats*): number formats applied, never column-width `#####`.
fn csv(wb: &Workbook, sh: &Sheet, delimiter: u8) -> Result<Vec<u8>> {
    cella_xlsx::write_csv(sh, delimiter, |c| {
        // General's grid-width formatting rounds large identifiers to scientific notation.
        // Delimited files have no column width, so preserve the whole numeric value instead.
        if wb.styles.get(sh.style_id(c)).num_fmt.as_str().eq_ignore_ascii_case("General")
            && let cella_core::Value::Number(number) = sh.value(c)
            && number.is_finite()
        {
            number.to_string()
        } else {
            crate::display::value_text(wb, sh, c)
        }
    })
    .map_err(|e| EngineError::Other(e.to_string()))
}

pub(crate) fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn html_cell_css(wb: &Workbook, sh: &Sheet, c: CellRef, dir: CellDir) -> String {
    let st = wb.styles.get(sh.style_id(c));
    let mut css = String::new();
    if st.font.bold {
        css.push_str("font-weight:bold;");
    }
    if st.font.italic {
        css.push_str("font-style:italic;");
    }
    if let Some(h) = st.font.color.hex(&wb.theme) {
        let _ = write!(css, "color:{h};");
    }
    if st.fill.pattern != cella_model::PatternType::None
        && let Some(h) = st.fill.fg.hex(&wb.theme)
    {
        let _ = write!(css, "background:{h};");
    }
    let v = sh.value(c);
    let align = match st.align.h {
        cella_model::HAlign::Center => Some("center"),
        cella_model::HAlign::Right => Some("right"),
        cella_model::HAlign::Left => Some("left"),
        _ if v.is_number() => Some(if sh.right_to_left { "left" } else { "right" }),
        _ if dir == CellDir::Auto => None,
        _ => Some("left"),
    };
    if let Some(align) = align {
        let _ = write!(css, "text-align:{align};");
    }
    css
}

/// How a cell marks its direction in HTML. Text on a right-to-left sheet, or text with
/// right-to-left letters, follows its first strong character (`dir="auto"`), so General
/// alignment puts Arabic and Hebrew on the right. Numbers on a right-to-left sheet stay left to
/// right so `-5` doesn't read `5-`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CellDir {
    Inherit,
    Auto,
    Ltr,
}

impl CellDir {
    fn of(sh: &Sheet, c: CellRef, text: &str) -> CellDir {
        if sh.value(c).is_number() {
            if sh.right_to_left { CellDir::Ltr } else { CellDir::Inherit }
        } else if sh.right_to_left || text.chars().any(is_right_to_left_letter) {
            CellDir::Auto
        } else {
            CellDir::Inherit
        }
    }

    fn attr(self) -> &'static str {
        match self {
            CellDir::Inherit => "",
            CellDir::Auto => " dir=\"auto\"",
            CellDir::Ltr => " dir=\"ltr\"",
        }
    }
}

/// Hebrew, Arabic, Syriac, Thaana, N'Ko and their presentation forms.
fn is_right_to_left_letter(c: char) -> bool {
    matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
}

fn table_dir(sh: &Sheet) -> &'static str {
    if sh.right_to_left { " dir=\"rtl\"" } else { "" }
}

const CLIPBOARD_HTML_MAX_BYTES: usize = 4 * 1024 * 1024;
const CLIPBOARD_HTML_MAX_CELLS: u64 = 10_000;

/// An HTML fragment for the same range as `plain_text`, previously produced by
/// `display::range_text`. Large copies keep plain text only; never return a partial table.
pub(crate) fn range_html(wb: &Workbook, sheet: usize, r: RangeRef, plain_text: &str) -> Option<String> {
    let r = crate::display::clipboard_range(r);
    if r.count() > CLIPBOARD_HTML_MAX_CELLS || plain_text.len() > CLIPBOARD_HTML_MAX_BYTES {
        return None;
    }
    let sh = wb.sheet(sheet)?;
    let mut out = ClipboardHtml(String::new());
    write!(out, "<table{} style=\"border-collapse:collapse;font-family:Calibri,Carlito,Arial,sans-serif;font-size:11pt\">", table_dir(sh)).ok()?;
    for row in r.start.row..=r.end.row {
        if sh.is_row_hidden(row) {
            continue;
        }
        out.write_str("<tr>").ok()?;
        for col in r.start.col..=r.end.col {
            let c = CellRef::new(row, col);
            let span = if let Some(merged) = sh.merges.iter().find(|m| m.contains(c)).and_then(|m| m.intersection(&r)) {
                let first_row = (merged.start.row..=merged.end.row).find(|&row| !sh.is_row_hidden(row))?;
                if c != CellRef::new(first_row, merged.start.col) {
                    continue;
                }
                let rows = (first_row..=merged.end.row).filter(|&row| !sh.is_row_hidden(row)).count();
                format!(" rowspan=\"{rows}\" colspan=\"{}\"", merged.width())
            } else {
                String::new()
            };
            // Use the visible selected cell, even when the merge's original anchor
            // is outside the range or hidden. This matches the plain-text copy.
            let text = crate::display::cell_text(wb, sh, c);
            let dir = CellDir::of(sh, c, &text);
            let css = html_cell_css(wb, sh, c, dir);
            write!(out, "<td style=\"border:1px solid #d4d4d4;padding:2px 4px;white-space:pre-wrap;{css}\"{}{span}>", dir.attr()).ok()?;
            let mut chars = text.chars().peekable();
            while let Some(ch) = chars.next() {
                match ch {
                    '&' => out.write_str("&amp;"),
                    '<' => out.write_str("&lt;"),
                    '>' => out.write_str("&gt;"),
                    '"' => out.write_str("&quot;"),
                    '\r' => {
                        if chars.peek() == Some(&'\n') {
                            chars.next();
                        }
                        out.write_str("<br>")
                    }
                    '\n' => out.write_str("<br>"),
                    _ => out.write_char(ch),
                }
                .ok()?;
            }
            out.write_str("</td>").ok()?;
        }
        out.write_str("</tr>").ok()?;
    }
    out.write_str("</table>").ok()?;
    Some(out.0)
}

/// Enforce the budget while escaping, before HTML expansion can allocate a large string.
struct ClipboardHtml(String);

impl std::fmt::Write for ClipboardHtml {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        if s.len() > CLIPBOARD_HTML_MAX_BYTES.saturating_sub(self.0.len()) {
            return Err(std::fmt::Error);
        }
        self.0.push_str(s);
        Ok(())
    }
}

/// Most rows Save as Web Page writes. A sheet whose used range is taller fails instead of losing cells.
const HTML_EXPORT_MAX_ROWS: u32 = 100_001;

/// A sheet as a standalone HTML table (Save as Web Page). A sheet with pictures gets the sheet's
/// own column widths and row heights so each picture and chart (inline SVG) can sit at its anchor.
pub fn to_html(wb: &Workbook, sheet: usize) -> Result<String> {
    let Some(sh) = wb.sheet(sheet) else { return Ok(String::new()) };
    let fixed = !(sh.images.is_empty() && sh.charts.is_empty());
    let used = sh.used_range();
    let mut out = String::new();
    let _ = write!(
        out,
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title><style>table{{border-collapse:collapse;font-family:Calibri,Carlito,Arial,sans-serif;font-size:11pt{}}}td{{border:1px solid #d4d4d4;padding:{};white-space:nowrap{}}}</style></head><body>",
        esc(&sh.name),
        if fixed { ";table-layout:fixed" } else { "" },
        if fixed { "0 4px" } else { "2px 4px" },
        if fixed { ";overflow:hidden;line-height:1" } else { "" }
    );
    if fixed {
        out.push_str("<div style=\"position:relative\">");
    }
    let _ = write!(out, "<table{}", table_dir(sh));
    if let (true, Some(r)) = (fixed, used) {
        let width: f32 = (r.start.col..=r.end.col).map(|c| sh.col_width(c)).sum();
        let _ = write!(out, " style=\"width:{width}px\"");
    }
    out.push('>');
    if let Some(r) = used {
        if r.height() > HTML_EXPORT_MAX_ROWS {
            return Err(EngineError::Other(format!(
                "the sheet is too tall for a web page ({} rows, at most {HTML_EXPORT_MAX_ROWS}). Save as .xlsx or CSV instead.",
                r.height()
            )));
        }
        if fixed {
            out.push_str("<colgroup>");
            for col in (r.start.col..=r.end.col).filter(|&c| !sh.is_col_hidden(c)) {
                let _ = write!(out, "<col style=\"width:{}px\">", sh.col_width(col));
            }
            out.push_str("</colgroup>");
        }
        for row in r.start.row..=r.end.row {
            if sh.is_row_hidden(row) {
                continue;
            }
            if fixed {
                let _ = write!(out, "<tr style=\"height:{}px\">", sh.row_height(row));
            } else {
                out.push_str("<tr>");
            }
            for col in r.start.col..=r.end.col {
                let c = CellRef::new(row, col);
                if sh.merges.iter().any(|m| m.contains(c) && m.start != c) || (fixed && sh.is_col_hidden(col)) {
                    continue;
                }
                let text = crate::display::cell_text(wb, sh, c);
                let dir = CellDir::of(sh, c, &text);
                let css = html_cell_css(wb, sh, c, dir);
                let span = sh
                    .merges
                    .iter()
                    .find(|m| m.start == c)
                    .map(|m| {
                        if fixed {
                            let rows = (m.start.row..=m.end.row).filter(|&y| !sh.is_row_hidden(y)).count();
                            let cols = (m.start.col..=m.end.col).filter(|&x| !sh.is_col_hidden(x)).count();
                            format!(" rowspan=\"{rows}\" colspan=\"{cols}\"")
                        } else {
                            format!(" rowspan=\"{}\" colspan=\"{}\"", m.height(), m.width())
                        }
                    })
                    .unwrap_or_default();
                let _ = write!(out, "<td style=\"{css}\"{}{span}>{}</td>", dir.attr(), esc(&text));
            }
            out.push_str("</tr>");
        }
    }
    out.push_str("</table>");
    if fixed {
        // Sheet units are CSS pixels; the table starts at the used range, not at A1.
        let (left, top) = used.map_or((0.0, 0.0), |r| (sh.col_left(r.start.col), sh.row_top(r.start.row)));
        let place = |a: &cella_model::Anchor| {
            format!(
                "position:absolute;left:{}px;top:{}px;width:{}px;height:{}px",
                sh.col_left(a.cell.col) - left + f64::from(a.dx),
                sh.row_top(a.cell.row) - top + f64::from(a.dy),
                a.width.max(0.0),
                a.height.max(0.0)
            )
        };
        for im in &sh.images {
            let _ = write!(
                out,
                "<img src=\"data:{};base64,{}\" alt=\"{}\" style=\"{}\">",
                esc(&im.mime),
                base64_encode(&im.data),
                esc(&im.alt),
                place(&im.anchor)
            );
        }
        for ch in &sh.charts {
            if let Some(svg) = crate::chart_svg::chart_svg(wb, sheet, ch, &place(&ch.anchor)) {
                out.push_str(&svg);
            }
        }
        out.push_str("</div>");
    }
    out.push_str("</body></html>");
    Ok(out)
}

thread_local! {
    /// How many [`ScriptSandbox`]es are alive on this thread.
    static SCRIPT_SANDBOX: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// While one is alive, [`read_file`] and [`write_file`] on this thread refuse every path: a
/// stored script's steps run inside one (#2178), so no command reaches the file system from a
/// script whatever its parameters are called. Dropping it (also on unwind) lifts the refusal.
pub(crate) struct ScriptSandbox(());

impl ScriptSandbox {
    pub(crate) fn enter() -> Self {
        let _ = SCRIPT_SANDBOX.try_with(|c| c.set(c.get().saturating_add(1)));
        ScriptSandbox(())
    }
}

impl Drop for ScriptSandbox {
    fn drop(&mut self) {
        let _ = SCRIPT_SANDBOX.try_with(|c| c.set(c.get().saturating_sub(1)));
    }
}

/// Refuses file access while a [`ScriptSandbox`] is alive (and, failing closed, while the
/// thread is being torn down).
fn script_sandbox_check(path: &str) -> Result<()> {
    if SCRIPT_SANDBOX.try_with(|c| c.get() > 0).unwrap_or(true) {
        return Err(EngineError::Other(format!("{path}: scripts can't read or write files")));
    }
    Ok(())
}

/// The files in \`dir\` whose name matches \`filter\` (\`*.csv\`), sorted by name, as full paths.
///
/// The folder connector's listing half: a wildcard is matched against the file *name* only (no
/// recursion, so a query cannot walk a directory tree by accident), \`?\` matches one character, and
/// a name that is compared case-insensitively because Windows, macOS and Linux disagree about it
/// and a folder of \`Jan.CSV\` files is not a reason to import nothing.
pub fn list_files(dir: &str, filter: &str) -> Result<Vec<String>> {
    script_sandbox_check(dir)?;
    let entries = std::fs::read_dir(dir).map_err(|e| EngineError::Other(format!("{dir}: {e}")))?;
    let mut out: Vec<String> = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        if !name_matches(name, filter) {
            continue;
        }
        out.push(path.to_string_lossy().to_string());
        if out.len() > 10_000 {
            return Err(EngineError::Other(format!("{dir} holds more than 10,000 files; narrow the filter")));
        }
    }
    out.sort();
    Ok(out)
}

/// Whether a file name matches a wildcard: \`*\` is any run of characters, \`?\` one character,
/// everything else literal, compared case-insensitively.
fn name_matches(name: &str, filter: &str) -> bool {
    let filter = if filter.trim().is_empty() { "*" } else { filter.trim() };
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let f: Vec<char> = filter.to_lowercase().chars().collect();
    // Iterative wildcard match: \`star\` remembers the last \`*\` and where it started, so a hostile
    // filter cannot backtrack exponentially.
    let (mut ni, mut fi, mut star, mut mark) = (0usize, 0usize, None, 0usize);
    while ni < n.len() {
        if fi < f.len() && (f[fi] == '?' || f[fi] == n[ni]) {
            ni += 1;
            fi += 1;
        } else if fi < f.len() && f[fi] == '*' {
            star = Some(fi);
            mark = ni;
            fi += 1;
        } else if let Some(s) = star {
            fi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while fi < f.len() && f[fi] == '*' {
        fi += 1;
    }
    fi == f.len()
}

pub fn read_file(path: &str) -> Result<Vec<u8>> {
    script_sandbox_check(path)?;
    let meta = std::fs::metadata(path).map_err(|e| EngineError::Other(format!("{path}: {e}")))?;
    if meta.len() > 2 * 1024 * 1024 * 1024 {
        return Err(EngineError::Other("files larger than 2 GB aren't supported".into()));
    }
    std::fs::read(path).map_err(|e| EngineError::Other(format!("{path}: {e}")))
}

pub fn write_file(path: &str, bytes: &[u8]) -> Result<()> {
    script_sandbox_check(path)?;
    // Write to a temporary file, then rename: a crash never leaves a half-written workbook.
    let tmp = format!("{path}.sctmp");
    std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path)).map_err(|e| {
        // A write or rename that fails (full disk, the workbook locked by another app) leaves
        // no temporary file beside the user's workbook.
        let _ = std::fs::remove_file(&tmp);
        EngineError::Other(format!("{path}: {e}"))
    })
}

const B64: [u8; 64] = *b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The sextet a byte stands for, or [`SKIP_B64`] / [`BAD_B64`] for a byte that carries none.
///
/// Decoding a payload read one byte and then scanned the whole alphabet for it. A table answers
/// the same question in one load, and its padding and whitespace entries mean the loop has no
/// separate branch for them: 150 ms of scanning for 100 MB of base64 became 52 ms, and every
/// payload that arrives over the control channel (`file.open`, `insert.picture`) pays that.
const SKIP_B64: u8 = 0xFE;
const BAD_B64: u8 = 0xFF;
const B64_SEXTETS: [u8; 256] = {
    let mut table = [BAD_B64; 256];
    let mut i = 0;
    while i < 64 {
        table[B64[i] as usize] = i as u8;
        i += 1;
    }
    // Padding and ASCII whitespace may sit anywhere in the payload and are passed over: a
    // payload pasted out of a document carries a line break every 76 bytes.
    let skipped = b"= \t\n\x0c\r";
    let mut j = 0;
    while j < skipped.len() {
        table[skipped[j] as usize] = SKIP_B64;
        j += 1;
    }
    table
};

pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk.first().copied().unwrap_or(0), chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// One base64 digit of a payload being decoded: `out` gains whatever whole bytes it completes.
/// Padding and ASCII whitespace carry nothing and are passed over; any other byte outside the
/// alphabet is not base64 at all and rejects the payload.
fn decode_digit(c: u8, out: &mut Vec<u8>, buf: &mut u32, bits: &mut u32) -> Option<()> {
    // A `u8` index into a 256-entry table: in range by construction.
    let v = B64_SEXTETS[c as usize];
    if v >= 64 {
        return (v == SKIP_B64).then_some(());
    }
    // At most six bits are pending between two digits, so the window never holds more than twelve
    // and shifting it left by six cannot overflow a u32.
    *buf = (*buf << 6) | u32::from(v);
    *bits += 6;
    if *bits >= 8 {
        *bits -= 8;
        out.push((*buf >> *bits) as u8);
        *buf &= (1 << *bits) - 1;
    }
    Some(())
}

pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.split_once(',').filter(|(h, _)| h.starts_with("data:")).map(|(_, b)| b).unwrap_or(s);
    let src = s.as_bytes();
    // Four digits carry three bytes; padding and whitespace only ever make the payload shorter.
    let mut out = Vec::with_capacity(src.len() / 4 * 3);
    let mut buf = 0u32;
    let mut bits = 0u32;
    let mut i = 0usize;
    // A group of four digits that are all base64, with no bit pending from a group before it, is
    // three bytes: the whole payload but its tail, decoded a group at a time instead of a byte at a
    // time. Anything else — padding, whitespace, a byte that is not base64 — goes digit by digit, so
    // that a wrapped or padded payload reads the same as a compact one.
    while let Some(end) = i.checked_add(4)
        && let Some(quad) = src.get(i..end)
    {
        let mut sextets = [0u8; 4];
        let mut whole = true;
        for (slot, &c) in sextets.iter_mut().zip(quad) {
            *slot = B64_SEXTETS[c as usize];
            whole &= *slot < 64;
        }
        if whole && bits == 0 {
            let n = (u32::from(sextets[0]) << 18) | (u32::from(sextets[1]) << 12) | (u32::from(sextets[2]) << 6) | u32::from(sextets[3]);
            out.extend_from_slice(&[(n >> 16) as u8, (n >> 8) as u8, n as u8]);
        } else {
            for &c in quad {
                decode_digit(c, &mut out, &mut buf, &mut bits)?;
            }
        }
        i = end;
    }
    // The tail: a partial group, or padding at the end of the payload.
    for &c in src.get(i..).unwrap_or(&[]) {
        decode_digit(c, &mut out, &mut buf, &mut bits)?;
    }
    Some(out)
}

/// Pixel size of a PNG or JPEG from its header.
pub fn image_size(data: &[u8]) -> Option<(u32, u32)> {
    if data.starts_with(&[0x89, b'P', b'N', b'G']) {
        let w = u32::from_be_bytes(data.get(16..20)?.try_into().ok()?);
        let h = u32::from_be_bytes(data.get(20..24)?.try_into().ok()?);
        return Some((w, h));
    }
    if data.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2;
        while i + 9 < data.len() {
            if *data.get(i)? != 0xFF {
                i += 1;
                continue;
            }
            let marker = *data.get(i + 1)?;
            let len = u16::from_be_bytes([*data.get(i + 2)?, *data.get(i + 3)?]) as usize;
            if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
                let h = u16::from_be_bytes([*data.get(i + 5)?, *data.get(i + 6)?]) as u32;
                let w = u16::from_be_bytes([*data.get(i + 7)?, *data.get(i + 8)?]) as u32;
                return Some((w, h));
            }
            i += 2 + len;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(rtl: bool, cells: &[(&str, cella_core::Value, cella_model::HAlign)]) -> Workbook {
        let mut wb = Workbook::new();
        let ids: Vec<_> = cells.iter().map(|(_, _, h)| wb.styles.derive(cella_model::StyleId::DEFAULT, |st| st.align.h = *h)).collect();
        let sh = wb.sheet_mut(0).unwrap();
        sh.right_to_left = rtl;
        for ((at, value, _), id) in cells.iter().zip(ids) {
            let c = CellRef::parse(at).unwrap();
            sh.set_value(c, value.clone());
            sh.set_style(c, id);
        }
        wb
    }

    fn copied(wb: &Workbook, range: &str) -> String {
        let r = RangeRef::parse(range).unwrap();
        range_html(wb, 0, r, &crate::display::range_text(wb, 0, r)).unwrap()
    }

    /// The decoder answers for every length of group, from an empty payload to whole ones.
    #[test]
    fn base64_decodes_what_it_encodes() {
        let data: Vec<u8> = (0..=255u8).cycle().take(1024).collect();
        for len in [0, 1, 2, 3, 4, 5, 6, 767, 768, 1024] {
            let bytes = &data[..len];
            assert_eq!(base64_decode(&base64_encode(bytes)).as_deref(), Some(bytes), "len {len}");
        }
    }

    /// Padding and whitespace are passed over wherever they sit, and a payload that ends mid-group
    /// keeps the bytes it does carry — a line-wrapped payload out of a document is the everyday case.
    #[test]
    fn base64_skips_padding_and_whitespace_anywhere() {
        assert_eq!(base64_decode("AQID\nBAUG").as_deref(), Some(&[1, 2, 3, 4, 5, 6][..]));
        assert_eq!(base64_decode(" AQ== I\tD ").as_deref(), Some(&[1, 2, 3][..]));
        assert_eq!(base64_decode("AQ==").as_deref(), Some(&[1][..]));
        assert_eq!(base64_decode("AQIDB").as_deref(), Some(&[1, 2, 3][..]));
        assert_eq!(base64_decode("").as_deref(), Some(&[][..]));
    }

    /// Whitespace never changes the bytes a payload decodes to, wherever it sits — including
    /// inside a group of four, which leaves the decoder mid-group for the groups after it.
    #[test]
    fn base64_whitespace_never_changes_the_bytes() {
        let bytes: Vec<u8> = (0..=255u8).cycle().take(64).collect();
        let clean = base64_encode(&bytes);
        for at in 0..clean.len() {
            let mut wrapped = clean.clone();
            wrapped.insert(at, ' ');
            assert_eq!(base64_decode(&wrapped).as_deref(), Some(&bytes[..]), "a space at {at}");
        }
        // The line breaks a payload pasted out of a document carries every 76 bytes.
        let wrapped: String = clean.as_bytes().chunks(8).map(|c| format!("{}\r\n", std::str::from_utf8(c).unwrap())).collect();
        assert_eq!(base64_decode(&wrapped).as_deref(), Some(&bytes[..]));
    }

    /// A data URI carries its payload after the comma, as `insert.picture` and `file.open` receive it.
    #[test]
    fn base64_decodes_a_data_uri() {
        assert_eq!(base64_decode("data:image/png;base64,AQID").as_deref(), Some(&[1, 2, 3][..]));
        assert_eq!(base64_decode("data:text/plain,AQID").as_deref(), Some(&[1, 2, 3][..]));
    }

    /// Anything outside the alphabet is rejected rather than skipped, wherever it is.
    #[test]
    fn base64_rejects_a_byte_outside_the_alphabet() {
        for bad in ["AQJ!", "AQ ID%", "AQID.B", "AQID\u{e9}", "-_", "AQID+AQ-J"] {
            assert_eq!(base64_decode(bad), None, "{bad} should not decode");
        }
    }

    #[test]
    fn html_export_embeds_images_as_data_uris() {
        let mut wb = Workbook::new();
        wb.sheet_mut(0).unwrap().images.push(cella_model::Image {
            id: 1,
            anchor: cella_model::Anchor { cell: CellRef::new(0, 0), dx: 0.0, dy: 0.0, width: 72.0, height: 36.0, mode: Default::default() },
            data: vec![1, 2, 3].into(),
            mime: "image/png".into(),
            alt: "a \"logo\"".into(),
        });
        let html = to_html(&wb, 0).unwrap();
        assert!(
            html.contains("<img src=\"data:image/png;base64,AQID\" alt=\"a &quot;logo&quot;\" style=\"position:absolute;left:0px;top:0px;width:72px;height:36px\"></div></body>"),
            "{html}"
        );
        assert!(html.contains("<div style=\"position:relative\"><table"), "{html}");
        assert!(!to_html(&Workbook::new(), 0).unwrap().contains("<img"), "no images, no <img>");
    }

    #[test]
    fn html_export_places_images_at_their_anchor_using_sheet_geometry() {
        let mut wb = Workbook::new();
        let sh = wb.sheet_mut(0).unwrap();
        sh.cols.insert(1, cella_model::LineInfo { size: Some(100.0), ..Default::default() });
        sh.rows.insert(1, cella_model::LineInfo { size: Some(30.0), ..Default::default() });
        sh.images.push(cella_model::Image {
            id: 1,
            anchor: cella_model::Anchor { cell: CellRef::new(3, 2), dx: 5.0, dy: 7.0, width: 10.0, height: 20.0, mode: Default::default() },
            data: vec![1].into(),
            mime: "image/png".into(),
            alt: String::new(),
        });
        sh.set_value(CellRef::new(1, 1), cella_core::Value::Number(1.0));
        let html = to_html(&wb, 0).unwrap();
        // The table starts at B2; the picture is at C4: one 100 px column and two rows (30 + 20) further on.
        assert!(html.contains("<col style=\"width:100px\">"), "{html}");
        assert!(html.contains("<tr style=\"height:30px\">"), "{html}");
        assert!(html.contains("left:105px;top:57px;width:10px;height:20px"), "{html}");
    }

    fn book_with_picture(anchor: &str, cell_at: (u32, u32)) -> Workbook {
        let mut wb = Workbook::new();
        let sh = wb.sheet_mut(0).unwrap();
        sh.set_value(CellRef::new(cell_at.0, cell_at.1), cella_core::Value::Number(1.0));
        sh.images.push(cella_model::Image {
            id: 1,
            anchor: cella_model::Anchor {
                cell: CellRef::parse(anchor).unwrap(),
                dx: 0.0,
                dy: 0.0,
                width: 10.0,
                height: 10.0,
                mode: Default::default(),
            },
            data: vec![1].into(),
            mime: "image/png".into(),
            alt: String::new(),
        });
        wb
    }

    #[test]
    fn html_export_places_images_past_hidden_columns_and_rows() {
        let mut wb = book_with_picture("C3", (0, 0));
        let sh = wb.sheet_mut(0).unwrap();
        sh.set_value(CellRef::new(2, 2), cella_core::Value::Number(2.0));
        sh.cols.insert(1, cella_model::LineInfo { hidden: true, ..Default::default() });
        sh.rows.insert(1, cella_model::LineInfo { hidden: true, ..Default::default() });
        let html = to_html(&wb, 0).unwrap();
        // Column B and row 2 take no room: C3 is one default column and row from A1.
        assert_eq!(html.matches("<col ").count(), 2, "{html}");
        assert_eq!(html.matches("<tr ").count(), 2, "{html}");
        assert!(html.contains("left:64px;top:20px"), "{html}");
    }

    #[test]
    fn html_export_places_images_above_and_left_of_the_table() {
        let html = to_html(&book_with_picture("A1", (2, 2)), 0).unwrap();
        // The table starts at C3, so a picture at A1 sits before it instead of failing.
        assert!(html.contains("left:-128px;top:-40px"), "{html}");
    }

    #[test]
    fn html_export_marks_right_to_left_sheets() {
        use cella_core::Value;
        use cella_model::HAlign;
        let wb = book(true, &[("A1", Value::text("Hello!"), HAlign::General), ("B1", Value::Number(-5.0), HAlign::General)]);
        let html = to_html(&wb, 0).unwrap();
        assert!(html.contains("<body><table dir=\"rtl\">"), "{html}");
        assert!(html.contains("<td style=\"\" dir=\"auto\">Hello!</td>"), "Latin text keeps its own direction: {html}");
        assert!(
            html.contains("<td style=\"text-align:left;\" dir=\"ltr\">-5</td>"),
            "numbers mirror to the left and keep their sign in front: {html}"
        );
        let clip = copied(&wb, "A1:B1");
        assert!(clip.starts_with("<table dir=\"rtl\" style="), "{clip}");
        assert_eq!(clip.matches("dir=\"auto\"").count(), 1, "{clip}");
        assert!(clip.contains("text-align:left;\" dir=\"ltr\">-5</td>"), "{clip}");

        let ltr = book(false, &[("A1", Value::text("Hello!"), HAlign::General)]);
        assert!(to_html(&ltr, 0).unwrap().contains("<body><table><tr>"));
        assert!(copied(&ltr, "A1").starts_with("<table style="));
    }

    #[test]
    fn html_export_lets_arabic_general_text_align_by_direction() {
        use cella_core::Value;
        use cella_model::HAlign;
        let wb = book(
            false,
            &[
                ("A1", Value::text("مرحبا!"), HAlign::General),
                ("B1", Value::text("שלום"), HAlign::Left),
                ("C1", Value::text("مرحبا"), HAlign::Center),
                ("D1", Value::text("Hello"), HAlign::General),
            ],
        );
        let html = to_html(&wb, 0).unwrap();
        assert!(html.contains("<td style=\"\" dir=\"auto\">مرحبا!</td>"), "General Arabic text aligns by its direction: {html}");
        assert!(html.contains("<td style=\"text-align:left;\" dir=\"auto\">שלום</td>"), "explicit alignment stays: {html}");
        assert!(html.contains("<td style=\"text-align:center;\" dir=\"auto\">مرحبا</td>"), "{html}");
        assert!(html.contains("<td style=\"text-align:left;\">Hello</td>"), "{html}");
        assert!(html.contains("<body><table><tr>"), "a left-to-right sheet has no table direction: {html}");

        let clip = copied(&wb, "A1:D1");
        let cells: Vec<&str> = clip.split("<td ").skip(1).collect();
        assert_eq!(cells.len(), 4, "{clip}");
        assert!(cells[0].contains("dir=\"auto\"") && !cells[0].contains("text-align"), "{clip}");
        assert!(cells[1].contains("text-align:left;") && cells[1].contains("dir=\"auto\""), "{clip}");
        assert!(cells[3].contains("text-align:left;") && !cells[3].contains("dir="), "{clip}");
    }

    #[test]
    fn html_export_of_latin_ltr_sheet_is_unchanged() {
        use cella_core::Value;
        use cella_model::HAlign;
        let mut wb = book(
            false,
            &[
                ("A1", Value::text("Name"), HAlign::General),
                ("B1", Value::text("Qty"), HAlign::Center),
                ("A2", Value::text("Apples & <pears>"), HAlign::General),
                ("B2", Value::Number(3.0), HAlign::General),
                ("A3", Value::text("Total"), HAlign::Right),
            ],
        );
        wb.sheet_mut(0).unwrap().merges.push(RangeRef::parse("A3:B3").unwrap());
        assert_eq!(
            to_html(&wb, 0).unwrap(),
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>Sheet1</title><style>table{border-collapse:collapse;font-family:Calibri,Carlito,Arial,sans-serif;font-size:11pt}td{border:1px solid #d4d4d4;padding:2px 4px;white-space:nowrap}</style></head><body><table>\
             <tr><td style=\"text-align:left;\">Name</td><td style=\"text-align:center;\">Qty</td></tr>\
             <tr><td style=\"text-align:left;\">Apples &amp; &lt;pears&gt;</td><td style=\"text-align:right;\">3</td></tr>\
             <tr><td style=\"text-align:right;\" rowspan=\"1\" colspan=\"2\">Total</td></tr>\
             </table></body></html>"
        );
        let cell = "border:1px solid #d4d4d4;padding:2px 4px;white-space:pre-wrap;";
        assert_eq!(
            copied(&wb, "A1:B2"),
            format!(
                "<table style=\"border-collapse:collapse;font-family:Calibri,Carlito,Arial,sans-serif;font-size:11pt\">\
                 <tr><td style=\"{cell}text-align:left;\">Name</td><td style=\"{cell}text-align:center;\">Qty</td></tr>\
                 <tr><td style=\"{cell}text-align:left;\">Apples &amp; &lt;pears&gt;</td><td style=\"{cell}text-align:right;\">3</td></tr></table>"
            )
        );
    }

    #[test]
    fn html_export_fails_instead_of_dropping_cells_past_the_row_limit() {
        let mut wb = Workbook::new();
        let sh = wb.sheet_mut(0).unwrap();
        sh.set_value(CellRef::new(0, 0), cella_core::Value::text("near"));
        sh.set_value(CellRef::new(149_999, 0), cella_core::Value::text("far"));
        assert!(save_bytes(&wb, "book.html").is_err());
        let sh = wb.sheet_mut(0).unwrap();
        sh.remove_cell(CellRef::new(149_999, 0));
        sh.set_value(CellRef::new(100_000, 0), cella_core::Value::text("far"));
        let html = String::from_utf8(save_bytes(&wb, "book.html").unwrap()).unwrap();
        assert!(html.contains(">near</td>") && html.contains(">far</td>"));
    }

    #[test]
    fn macros_are_saved_only_into_xlsm() {
        let mut wb = Workbook::new();
        wb.vba_project = Some(b"vba".to_vec().into());
        let has_macros = |path: &str| {
            let bytes = save_bytes(&wb, path).unwrap();
            cella_xlsx::read_xlsx(&bytes).unwrap().0.vba_project.is_some()
        };
        assert!(has_macros("book.xlsm"));
        assert!(has_macros("BOOK.XLSM"));
        assert!(!has_macros("book.xlsx"), "an .xlsx never carries a VBA project");
        assert!(has_macros("book.xltm"), "a macro-enabled template keeps the VBA project");
        assert!(!has_macros("book.xltx"), "a macro-free template never carries a VBA project");
        assert!(wb.vba_project.is_some(), "the open workbook keeps its macros");
    }

    #[test]
    fn csv_named_history_does_not_get_the_reserved_sheet_name() {
        for file in ["History.csv", "hIsToRy.csv", "history.tsv"] {
            let (wb, _) = open_bytes(file, b"1\n").unwrap();
            let name = wb.sheets[0].name.clone();
            assert!(wb.check_sheet_name(&name, Some(0)).is_ok(), "{file} opened as {name:?}");
        }
        let (wb, _) = open_bytes("Sales.csv", b"1\n").unwrap();
        assert_eq!(wb.sheets[0].name, "Sales");
    }

    /// A save that can't be put in place (here a folder already has the workbook's name, as
    /// with a file another app holds locked) fails without leaving `<name>.sctmp` behind.

    #[test]
    fn failed_save_leaves_no_temporary_file() {
        let dir = std::env::temp_dir().join(format!("cella-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let blocked = dir.join("Book1.xlsx");
        std::fs::create_dir(&blocked).unwrap();
        assert!(write_file(blocked.to_str().unwrap(), b"workbook").is_err());
        assert!(!dir.join("Book1.xlsx.sctmp").exists(), "the temporary file is removed");
        // An ordinary save still works and leaves only the workbook.
        let ok = dir.join("Book2.xlsx");
        write_file(ok.to_str().unwrap(), b"workbook").unwrap();
        assert_eq!(std::fs::read(&ok).unwrap(), b"workbook");
        assert!(!dir.join("Book2.xlsx.sctmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P5-B helper: a uniquely named directory created atomically with `create_dir` (which
    /// fails if the path exists), so the caller owns exactly the directory it created and may
    /// clean only that one. Retries with a fresh suffix; never deletes a pre-existing path.
    fn p5b_unique_dir(tag: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{SystemTime, UNIX_EPOCH};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        for _ in 0..100 {
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("cella-{tag}-{}-{nanos}-{seq}", std::process::id()));
            match std::fs::create_dir(&dir) {
                Ok(()) => return dir,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot create unique test dir {}: {e}", dir.display()),
            }
        }
        panic!("could not create a unique test dir for {tag} after 100 tries");
    }

    /// P5-B: a save whose temporary file is blocked (here `<name>.sctmp` already exists as a
    /// directory) fails without touching the workbook, and the blocking directory is never
    /// removed — production must not delete a path it did not create as a file.
    #[test]
    fn failed_save_with_blocked_tmp_preserves_original_and_the_blocking_dir() {
        let dir = p5b_unique_dir("save-blocked");
        let target = dir.join("Book.xlsx");
        let original = b"original-workbook-bytes";
        std::fs::write(&target, original).unwrap();
        let blocked_tmp = dir.join("Book.xlsx.sctmp");
        std::fs::create_dir(&blocked_tmp).unwrap();
        assert!(write_file(target.to_str().unwrap(), b"replacement-bytes").is_err());
        assert_eq!(std::fs::read(&target).unwrap(), original, "the original file is untouched");
        assert!(blocked_tmp.is_dir(), "the blocking directory must survive the failed save");
        let _ = std::fs::remove_dir_all(&dir); // `dir` is the one p5b_unique_dir created for this test
    }

    /// P5-B: with the containing directory read-only, the temporary file cannot be created and
    /// the save fails leaving the original byte-identical and no temporary file behind. The
    /// permission is probed first: where it is not enforced (e.g. running as root) the case is
    /// reported as not covered instead of asserting on an environment the test cannot control.
    #[cfg(unix)]
    #[test]
    fn failed_save_in_readonly_dir_preserves_original() {
        use std::os::unix::fs::PermissionsExt;
        let dir = p5b_unique_dir("save-rodir");
        let target = dir.join("Book.xlsx");
        let original = b"original-workbook-bytes";
        std::fs::write(&target, original).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let probe = dir.join(".probe-write-check");
        let enforced = std::fs::write(&probe, b"x").is_err();
        let _ = std::fs::remove_file(&probe);
        if !enforced {
            eprintln!("read-only directory not enforced here; this case is not covered");
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755));
            let _ = std::fs::remove_dir_all(&dir); // the directory p5b_unique_dir created above
            return;
        }
        let result = write_file(target.to_str().unwrap(), b"replacement-bytes");
        assert!(result.is_err(), "a save into a read-only directory must fail");
        assert_eq!(std::fs::read(&target).unwrap(), original, "the original file is untouched");
        assert!(!dir.join("Book.xlsx.sctmp").exists(), "no temporary file is left behind");
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755));
        let _ = std::fs::remove_dir_all(&dir); // the directory p5b_unique_dir created above
    }

    /// P5-B: saving over a read-only file in a writable directory may legitimately succeed
    /// (the rename replaces it) or fail; either way the file is never left partial, and no
    /// temporary file remains. Recorded as an invariant, not a presupposed outcome.
    #[cfg(unix)]
    #[test]
    fn save_over_readonly_file_never_leaves_partial_content() {
        use std::os::unix::fs::PermissionsExt;
        let dir = p5b_unique_dir("save-rofile");
        let target = dir.join("Book.xlsx");
        let original = b"original-workbook-bytes";
        std::fs::write(&target, original).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o444)).unwrap();
        let result = write_file(target.to_str().unwrap(), b"replacement-content-longer");
        let now = std::fs::read(&target).unwrap();
        match result {
            Ok(()) => assert_eq!(now, b"replacement-content-longer", "a replaced file holds the new bytes whole"),
            Err(_) => assert_eq!(now, original, "a refused save keeps the original whole"),
        }
        assert!(!dir.join("Book.xlsx.sctmp").exists(), "no temporary file is left behind");
        let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644));
        let _ = std::fs::remove_dir_all(&dir); // the directory p5b_unique_dir created above
    }

    /// While a script runs (#2178), file reads and writes are refused whatever command or
    /// parameter asked for them; nesting and dropping the sandbox restore access.

    #[test]
    fn script_sandbox_refuses_file_access_until_dropped() {
        let dir = std::env::temp_dir().join(format!("cella-sandbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let existing = dir.join("in.csv");
        std::fs::write(&existing, b"a,b\n").unwrap();
        let (existing, out) = (existing.to_string_lossy().to_string(), dir.join("out.xlsx").to_string_lossy().to_string());
        {
            let _outer = ScriptSandbox::enter();
            {
                let _inner = ScriptSandbox::enter();
                assert!(read_file(&existing).is_err());
            }
            assert!(read_file(&existing).is_err(), "the outer sandbox still holds");
            assert!(write_file(&out, b"leak").is_err());
            assert!(!std::path::Path::new(&out).exists());
        }
        assert_eq!(read_file(&existing).unwrap(), b"a,b\n");
        write_file(&out, b"ok").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A minimal compound (CFB/OLE2) file — FAT in sector 0, directory in sector 1 — holding a
    /// root entry and the given stream names.
    fn cfb(streams: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8; 512 * 3];
        let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
        put(0, &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
        put(30, &9u16.to_le_bytes());
        put(44, &1u32.to_le_bytes());
        put(48, &1u32.to_le_bytes());
        put(68, &0xFFFF_FFFEu32.to_le_bytes());
        for i in 1..109 {
            put(76 + i * 4, &0xFFFF_FFFFu32.to_le_bytes());
        }
        put(512, &0xFFFF_FFFDu32.to_le_bytes());
        put(516, &0xFFFF_FFFEu32.to_le_bytes());
        for (k, name) in std::iter::once("Root Entry").chain(streams.iter().copied()).enumerate() {
            let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            put(1024 + k * 128, &units);
            put(1024 + k * 128 + 64, &(units.len() as u16 + 2).to_le_bytes());
        }
        b
    }

    /// Cut-list rows as a CAD/CAM program exports them: `;`-separated, CRLF, part codes in the last
    /// two columns, a part name containing a comma.
    const CUT_LIST: &str = "1;511;184;P3_L1_led;2162PE;16;1MM_2162PE;1MM_2162PE;;;1244121406FB;\r\n\
                            1;562.5;510;Komoda, lijevo;2162PE;19;1MM_2162PE;;;;12441214071A;124412140710\r\n";

    #[test]
    fn csv_save_keeps_the_separator_it_was_opened_with() {
        let (wb, _) = open_bytes("cut list.csv", CUT_LIST.as_bytes()).unwrap();
        assert_eq!(wb.csv_delimiter, Some(b';'));
        assert_eq!(String::from_utf8(save_bytes(&wb, "cut list.csv").unwrap()).unwrap(), CUT_LIST);
        // Save As another .csv name keeps it too; a comma file stays a comma file (quoting only
        // fields that contain the separator in use).
        assert_eq!(String::from_utf8(save_bytes(&wb, "copy.CSV").unwrap()).unwrap(), CUT_LIST);
        let commas = "\"Komoda, lijevo\",b\r\n1,x;y\r\n";
        let (wb, _) = open_bytes("plain.csv", commas.as_bytes()).unwrap();
        assert_eq!(String::from_utf8(save_bytes(&wb, "plain.csv").unwrap()).unwrap(), commas);
        // A tab-separated file named .csv round-trips with tabs.
        let tabs = "a\tb\r\n1\t2\r\n";
        let (wb, _) = open_bytes("tabs.csv", tabs.as_bytes()).unwrap();
        assert_eq!(String::from_utf8(save_bytes(&wb, "tabs.csv").unwrap()).unwrap(), tabs);
    }

    #[test]
    fn csv_save_of_a_workbook_not_read_from_csv_uses_commas() {
        let mut wb = Workbook::new();
        if let Some(sh) = wb.sheet_mut(0) {
            sh.set_value(CellRef::new(0, 0), cella_core::Value::text("a"));
            sh.set_value(CellRef::new(0, 1), cella_core::Value::Number(1.0));
        }
        assert_eq!(save_bytes(&wb, "new.csv").unwrap(), b"a,1\r\n");
        // Through .xlsx the CSV origin is gone, as in Excel.
        let (from_csv, _) = open_bytes("cut list.csv", CUT_LIST.as_bytes()).unwrap();
        let (reopened, _) = open_bytes("book.xlsx", &save_bytes(&from_csv, "book.xlsx").unwrap()).unwrap();
        assert_eq!(reopened.csv_delimiter, None);
        assert!(String::from_utf8(save_bytes(&reopened, "again.csv").unwrap()).unwrap().starts_with("1,511,184,"));
        // A .tsv/.txt saved as .csv gets commas; as .tsv it keeps tabs.
        let (tsv, _) = open_bytes("list.txt", b"a\tb\r\n").unwrap();
        assert_eq!(save_bytes(&tsv, "list.csv").unwrap(), b"a,b\r\n");
        assert_eq!(save_bytes(&tsv, "list.tsv").unwrap(), b"a\tb\r\n");
    }

    #[test]
    fn encrypted_workbook_is_reported_not_misread() {
        let file = cella_xlsx::testing::encrypt_workbook(b"package", "pw");
        let msg = open_bytes("secret.xlsx", &file).unwrap_err().to_string();
        assert!(msg.contains(PASSWORD_REQUIRED), "got: {msg}");
        assert!(!msg.contains("zip"), "must not surface the zip error: {msg}");
        // A compound file naming the streams but unreadable is damage: no password is asked for,
        // and none helps.
        let file = cfb(&["EncryptionInfo", "EncryptedPackage"]);
        for password in [None, Some("pw")] {
            let msg = open_bytes_with_password("secret.xlsx", &file, password).unwrap_err().to_string();
            assert!(msg.contains("damaged") && !msg.contains(PASSWORD_REQUIRED), "got: {msg}");
        }
    }

    #[test]
    fn a_corrupted_encrypted_package_is_corruption_not_a_wrong_password() {
        let mut wb = Workbook::new();
        wb.sheet_mut(0).unwrap().set_value(CellRef::new(0, 0), cella_core::Value::Number(42.0));
        let package = save_bytes(&wb, "book.xlsx").unwrap();
        let file = cella_xlsx::encrypt_workbook(&package, "right-pw").unwrap();
        let broken = cella_xlsx::testing::corrupt_encrypted_package(&file).unwrap();
        assert_eq!(cella_xlsx::decrypt(&broken, "right-pw"), Err(cella_xlsx::DecryptError::Corrupted));
        // The right password, a damaged payload: the message must say the data changed, not blame
        // the password, and it must never quote the password it was given.
        let msg = open_bytes_with_password("book.xlsx", &broken, Some("right-pw")).unwrap_err().to_string();
        assert!(msg.contains("integrity check"), "got: {msg}");
        assert!(!msg.contains(WRONG_PASSWORD), "got: {msg}");
        assert!(!msg.contains("right-pw"), "the password is never quoted: {msg}");
    }

    #[test]
    fn encryption_no_password_opens_is_reported_without_asking_for_one() {
        let info: &[u8] = &[3, 0, 2, 0, 4, 0, 0, 0]; // Standard header flags: RC4, not AES
        let file = cella_xlsx::testing::compound_file(&[("EncryptionInfo", info), ("EncryptedPackage", &[0; 8])]);
        let msg = open_bytes("rc4.xlsx", &file).unwrap_err().to_string();
        assert!(msg.contains("RC4") && !msg.contains(PASSWORD_REQUIRED), "got: {msg}");
        let irm = cella_xlsx::testing::compound_file(&[("EncryptedPackage", &[0; 8])]);
        let msg = open_bytes("irm.xlsx", &irm).unwrap_err().to_string();
        assert!(msg.contains("rights-management") && !msg.contains("damaged"), "got: {msg}");
    }

    #[test]
    fn other_compound_files_are_not_called_encrypted() {
        let err = open_bytes("old.doc", &cfb(&["WordDocument", "\u{5}SummaryInformation"])).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("not an Excel workbook"), "got: {msg}");
        assert!(!msg.contains("password"), "got: {msg}");
    }

    /// Save As CSV/TSV writes cells as displayed: number formats applied, formula results,
    /// whole values in narrow columns (never `#####`), quoting unchanged.
    #[test]
    fn csv_writes_displayed_text() {
        use cella_core::{CellError, Value};
        use cella_model::{Cell, Formula, LineInfo, NumFmt, StyleId};
        let mut wb = Workbook::new();
        let mut styled = |code: &str| wb.styles.derive(StyleId::DEFAULT, |s| s.num_fmt = NumFmt::new(code));
        let (date, money, pct, frac, text, fixed, thousands) =
            (styled("yyyy-mm-dd"), styled("$#,##0.00"), styled("0.0%"), styled("# ?/?"), styled("@"), styled("0.00"), styled("#,##0"));
        let sh = wb.sheet_mut(0).unwrap();
        let cells = [
            ("A1", Cell { value: Value::Number(46023.0), formula: None, style: date }),
            ("B1", Cell { value: Value::Number(1234.5), formula: None, style: money }),
            ("C1", Cell { value: Value::Number(0.125), formula: None, style: pct }),
            ("D1", Cell { value: Value::Number(1.5), formula: None, style: frac }),
            ("E1", Cell { value: Value::text("007"), formula: None, style: text }),
            ("F1", Cell { value: Value::Error(CellError::NA), formula: None, style: money }),
            ("G1", Cell { value: Value::Bool(true), formula: None, style: StyleId::DEFAULT }),
            ("A2", Cell { value: Value::Number(46024.0), style: date, ..Cell::formula(Formula::new("A1+1")) }),
            ("B2", Cell { value: Value::Number(12345678.9), formula: None, style: fixed }),
            ("C2", Cell { value: Value::Number(-0.25), formula: None, style: StyleId::DEFAULT }),
            ("D2", Cell { value: Value::Number(1234567.0), formula: None, style: thousands }),
        ];
        for (a, c) in cells {
            sh.set_cell(CellRef::parse(a).unwrap(), c);
        }
        // Column B is far too narrow for its numbers: the grid shows #####, the file must not.
        sh.cols.insert(1, LineInfo { size: Some(1.0), ..Default::default() });
        sh.show_formulas = true;
        let csv = String::from_utf8(save_bytes(&wb, "out.csv").unwrap()).unwrap();
        assert_eq!(csv, "2026-01-01,\"$1,234.50\",12.5%,1 1/2,007,#N/A,TRUE\r\n2026-01-02,12345678.90,-0.25,\"1,234,567\",,,\r\n");
        let tsv = String::from_utf8(save_bytes(&wb, "out.tsv").unwrap()).unwrap();
        assert!(tsv.starts_with("2026-01-01\t$1,234.50\t12.5%\t"), "{tsv}");
    }

    #[test]
    fn delimited_exports_preserve_general_precision_and_explicit_number_formats() {
        use cella_core::Value;
        use cella_model::{Cell, NumFmt, StyleId};
        let mut workbook = Workbook::new();
        let scientific = workbook.styles.derive(StyleId::DEFAULT, |style| style.num_fmt = NumFmt::new("0.00E+00"));
        let sheet = workbook.sheet_mut(0).unwrap();
        sheet.set_cell(CellRef::new(0, 0), Cell { value: Value::Number(124412140710.0), ..Default::default() });
        sheet.set_cell(CellRef::new(0, 1), Cell { value: Value::Number(1.23456789012345), ..Default::default() });
        sheet.set_cell(CellRef::new(0, 2), Cell { value: Value::Number(124412140710.0), style: scientific, ..Default::default() });
        for (path, separator) in [("data.csv", ","), ("data.tsv", "\t")] {
            let output = String::from_utf8(save_bytes(&workbook, path).unwrap()).unwrap();
            assert_eq!(output, format!("124412140710{separator}1.23456789012345{separator}1.24E+11\r\n"));
        }
    }

    #[test]
    fn template_extension_saves_template_content_type() {
        let bytes = save_bytes(&Workbook::new(), "Budget.xltx").unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut types = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("[Content_Types].xml").unwrap(), &mut types).unwrap();
        assert!(
            types.contains(
                r#"PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml""#
            ),
            "{types}"
        );
    }

    /// Where `part`'s entry starts in the central directory of `package`.
    fn central_entry(package: &[u8], part: &str) -> usize {
        let mut at = 0;
        while let Some(i) = package.get(at..).and_then(|rest| rest.windows(4).position(|w| w == b"PK\x01\x02")) {
            let entry = at + i;
            let len = u16::from_le_bytes([package[entry + 28], package[entry + 29]]) as usize;
            if &package[entry + 46..entry + 46 + len] == part.as_bytes() {
                return entry;
            }
            at = entry + 46;
        }
        panic!("{part} is not in the package");
    }

    /// `package` with `part` declaring `size` unpacked bytes: the reader refuses the part on the
    /// declared size, so no real 512 MB part has to be built.
    fn declaring(mut package: Vec<u8>, part: &str, size: u32) -> Vec<u8> {
        let at = central_entry(&package, part);
        package[at + 24..at + 28].copy_from_slice(&size.to_le_bytes());
        package
    }

    #[test]
    fn a_part_over_the_size_limit_says_how_to_get_the_data_in() {
        let mut wb = Workbook::new();
        wb.sheet_mut(0).unwrap().set_value(CellRef::new(0, 0), cella_core::Value::text("big"));
        let package = save_bytes(&wb, "big.xlsx").unwrap();
        // The limits belong to the process (a trusted file raises them with CELLA_MAX_PART_MB), so
        // the sizes below follow the limits in force instead of hard-coding them.
        let (part_limit, total_limit) = (cella_xlsx::max_part(), cella_xlsx::max_total());
        let (part_mb, total_mb) = (part_limit >> 20, total_limit >> 20);
        let declared_mb = part_mb + 28;
        let over_text = format!("{declared_mb} MB");
        let (Ok(declared), Ok(just_over)) = (u32::try_from(part_limit + 28 * 1024 * 1024), u32::try_from(part_limit + 1)) else { return };
        let msg = open_bytes("big.xlsx", &declaring(package.clone(), "xl/worksheets/sheet1.xml", declared)).unwrap_err().to_string();
        // The part, its real size, both limits, and what gets the data in: no dead end and no byte counts.
        assert!(msg.starts_with("We can't open 'big.xlsx': "), "{msg}");
        assert!(msg.contains("xl/worksheets/sheet1.xml") && msg.contains(&over_text), "{msg}");
        assert!(msg.contains(&format!("{part_mb} MB")) && msg.contains(&format!("{total_mb} MB")), "{msg}");
        assert!(msg.contains("CSV") && msg.contains("CELLA_MAX_PART_MB") && msg.contains("CELLA_MAX_TOTAL_MB"), "{msg}");
        assert!(!msg.contains("bytes"), "{msg}");
        // The shared strings are one part for every sheet: the message names that part, so the
        // reader's answer says where the size is rather than blaming the workbook as a whole.
        let msg = open_bytes("big.xlsx", &declaring(package.clone(), "xl/sharedStrings.xml", declared)).unwrap_err().to_string();
        assert!(msg.contains("xl/sharedStrings.xml") && msg.contains(&over_text), "{msg}");
        // Just over the limit never reads as a size equal to it.
        let msg = open_bytes("big.xlsx", &declaring(package, "xl/worksheets/sheet1.xml", just_over)).unwrap_err().to_string();
        assert!(msg.contains(&format!("more than {part_mb} MB")), "{msg}");
        // A package that fails for another reason keeps its own error, oversized part or not.
        let mut broken = declaring(save_bytes(&wb, "big.xlsx").unwrap(), "xl/worksheets/sheet1.xml", declared);
        let at = central_entry(&broken, "xl/workbook.xml");
        broken[at + 46 + "xl/workbook.xml".len() - 1] = b'x';
        let msg = open_bytes("big.xlsx", &broken).unwrap_err().to_string();
        assert!(msg.starts_with("We can't open 'big.xlsx': ") && !msg.contains("unpacks"), "{msg}");
    }

    /// The double-click route: a file on disk, opened by path. Every part is decompressed on demand
    /// there, so it is the route the 112.8 MB archival workbook took when the guard refused it.
    #[test]
    fn a_file_whose_part_is_over_the_limit_says_the_same() {
        let mut wb = Workbook::new();
        wb.sheet_mut(0).unwrap().set_value(CellRef::new(0, 0), cella_core::Value::text("big"));
        let package = save_bytes(&wb, "big.xlsx").unwrap();
        let cap = cella_xlsx::max_part();
        let Ok(just_over) = u32::try_from(cap + 1) else { return };
        let path = std::env::temp_dir().join(format!("cella-size-guard-{}.xlsx", std::process::id()));
        std::fs::write(&path, declaring(package, "xl/sharedStrings.xml", just_over)).unwrap();
        let opened = open_from_path("big.xlsx", path.to_str().unwrap(), None, false);
        let _ = std::fs::remove_file(&path);
        let Err(e) = opened else { panic!("a part over the limit must be refused") };
        let msg = e.to_string();
        assert!(msg.contains("xl/sharedStrings.xml"), "{msg}");
        assert!(msg.contains(&format!("more than {} MB", cap >> 20)), "{msg}");
        assert!(msg.contains("CELLA_MAX_PART_MB") && msg.contains("CSV"), "{msg}");
    }

    /// The limits are the ones real work needs: the 2026-11-25 archival workbook (112.8 MB on disk)
    /// unpacks to 1.32 GB in all, its shared strings alone to 619 MB. Both used to be over the
    /// 512 MB / 1 GB caps, so the file was refused outright; the reader takes it now.
    #[test]
    fn the_limits_admit_the_archival_report_that_was_refused() {
        let (part, total) = (619 * 1024 * 1024, 1320 * 1024 * 1024);
        assert!(part < cella_xlsx::max_part(), "a 619 MB shared-strings part must fit");
        assert!(total < cella_xlsx::max_total(), "1.32 GB of parts must fit");
        // And the guard still refuses the bomb it is there for.
        assert!(cella_xlsx::max_total() < 10 * 1024 * 1024 * 1024, "10 GB must stay out");
    }

    /// `file.open {force}`: the person who picked the file says yes, so the workbook gets the room
    /// its own directory declares. Without it the same bytes are refused, which is what an agent
    /// that did not ask for them gets.
    #[test]
    fn force_opens_a_workbook_whose_parts_are_past_the_limits() {
        let mut wb = Workbook::new();
        wb.sheet_mut(0).unwrap().set_value(CellRef::new(0, 0), cella_core::Value::text("archival"));
        let package = save_bytes(&wb, "archive.xlsx").unwrap();
        let cap = cella_xlsx::max_part();
        let Ok(over) = u32::try_from(cap + 1) else { return };
        let bytes = declaring(package, "xl/worksheets/sheet1.xml", over);
        assert!(open_bytes("archive.xlsx", &bytes).is_err(), "the guard refuses it unasked");
        let (opened, warnings) = open_bytes_room("archive.xlsx", &bytes, None, false, true).expect("opened with room");
        assert_eq!(opened.sheet(0).map(|s| s.value(CellRef::new(0, 0))), Some(cella_core::Value::text("archival")));
        let note = warnings.join(" ");
        assert!(note.contains(ROOMED_FOR_SIZE) && note.contains("xl/worksheets/sheet1.xml"), "{note}");
    }

    /// The room is the file's own size plus a tenth, and it stops at a ceiling so a package claiming
    /// a bomb's size is refused rather than believed.
    #[test]
    fn the_room_grows_with_the_file_and_stops_at_the_ceiling() {
        // A 300 MB report — the archives hold these — unpacks to about 3.5 GB, which has to fit.
        let (part, total) = room_for(620 * 1024 * 1024, 1400 * 1024 * 1024);
        assert!(part > 620 * 1024 * 1024 && total > 1400 * 1024 * 1024, "{part} {total}");
        assert!(total >= part, "a part is never bigger than the whole package");
        // Never below the process limits: a file that fits opens exactly as it does unasked, and
        // the info bar has nothing to say about it.
        let (part, total) = room_for(64 * 1024 * 1024, 100 * 1024 * 1024);
        assert_eq!((part, total), (cella_xlsx::max_part(), cella_xlsx::max_total()));
        assert!(!room_grew((part, total)), "a file that fits is not news");
        let (part, total) = room_for(20 * 1024 * 1024 * 1024, 40 * 1024 * 1024 * 1024);
        assert_eq!((part, total), (8 * 1024 * 1024 * 1024, 8 * 1024 * 1024 * 1024), "the ceiling holds");
    }

    /// The command carries the parameter: an agent's open keeps the limits, a person's open
    /// (the interface passes `force`) gets the room, and the answer says what it took.
    #[test]
    fn the_open_command_passes_force_through() {
        let mut wb = Workbook::new();
        wb.sheet_mut(0).unwrap().set_value(CellRef::new(0, 0), cella_core::Value::Number(7.0));
        let package = save_bytes(&wb, "archive.xlsx").unwrap();
        let cap = cella_xlsx::max_part();
        let Ok(over) = u32::try_from(cap + 1) else { return };
        let bytes = declaring(package, "xl/worksheets/sheet1.xml", over);
        let path = std::env::temp_dir().join(format!("cella-force-open-{}.xlsx", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        let at = path.to_string_lossy().to_string();
        let mut s = crate::Session::new();
        assert!(s.execute("file.open", serde_json::json!({"path": at})).is_err(), "the limits hold for an agent");
        let opened = s.execute("file.open", serde_json::json!({"path": at, "force": true}));
        let _ = std::fs::remove_file(&path);
        let r = opened.expect("the file opened with room");
        let warnings: Vec<&str> =
            r.get("warnings").and_then(|w| w.as_array()).map(|a| a.iter().filter_map(|w| w.as_str()).collect()).unwrap_or_default();
        assert!(warnings.iter().any(|w| w.contains(ROOMED_FOR_SIZE)), "{warnings:?}");
    }

    #[test]
    fn content_wins_over_a_mismatched_extension() {
        let mut wb = Workbook::new();
        wb.sheet_mut(0).unwrap().set_value(CellRef::new(0, 0), cella_core::Value::Number(7.0));
        let package = save_bytes(&wb, "book.xlsx").unwrap();
        for name in ["book.xlsx", "book.ods", "book.xlsb", "book.csv"] {
            let (opened, _) = open_bytes(name, &package).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(opened.sheet(0).unwrap().value(CellRef::new(0, 0)), cella_core::Value::Number(7.0), "{name}");
        }
        for name in ["data.xlsx", "data.csv"] {
            let (opened, _) = open_bytes(name, b"a,b\n1,2\n").unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(opened.sheet(0).unwrap().value(CellRef::new(0, 1)), cella_core::Value::text("b"), "{name}");
        }
    }
}
