//! Data-only XLSB import, implemented from Microsoft's public MS-XLSB specification:
//! <https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-xlsb/acc8aa92-1f02-4167-99f5-84f9f676b95a>.
//! Basic formulas (PtgRef/PtgInt/PtgMul products) are decoded back to text; any other
//! formula keeps its cached result and is reported. Styles and other workbook features
//! are not run or imported.

use std::sync::Arc;

use cella_core::{CellError, CellRef, DateSystem, MAX_COLS, MAX_ROWS, RangeRef, Value};
use cella_formula::{Anchor, BinOp, Expr, RefKind, Reference, ShapeTable, SheetSel, UnOp};
use cella_model::{Cell, Formula, Sheet, Visibility, Workbook};
use quick_xml::NsReader;
use quick_xml::XmlVersion;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;

use crate::package::{Package, Rel, normalize, resolve, split_dir};
use crate::{IoError, ReadReport};

const MAIN: &str = "application/vnd.ms-excel.main";
const BINARY_MAIN: &str = "application/vnd.ms-excel.sheet.binary.macroEnabled.main";
const WORKSHEET: &str = "application/vnd.ms-excel.worksheet";
const STRINGS: &str = "application/vnd.ms-excel.sharedStrings";
const CT_NS: &[u8] = b"http://schemas.openxmlformats.org/package/2006/content-types";
const REL_NS: &[u8] = b"http://schemas.openxmlformats.org/package/2006/relationships";
const REL_TYPE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const STRICT_REL_TYPE: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships/";
const MS_REL_TYPE: &str = "http://schemas.microsoft.com/office/2006/relationships/";
const MAX_META: u64 = 1024 * 1024;
const MAX_TEXT: usize = 64 * 1024 * 1024;
const MAX_CELLS: usize = 1_000_000;
const MAX_STRINGS: usize = 1_000_000;
const MAX_SHEETS: usize = 1024;
const MAX_RECORDS: usize = 5_000_000;

fn invalid(msg: impl Into<String>) -> IoError {
    IoError::Format(format!("XLSB: {}", msg.into()))
}

#[derive(Default)]
struct Budget {
    cells: usize,
    text: usize,
}
impl Budget {
    fn text(&mut self, len: usize) -> Result<(), IoError> {
        self.text = self.text.saturating_add(len);
        if self.text > MAX_TEXT {
            return Err(IoError::TooLarge("XLSB decoded text exceeds 64 MiB".into()));
        }
        Ok(())
    }
    fn cell(&mut self) -> Result<(), IoError> {
        self.cells += 1;
        if self.cells > MAX_CELLS {
            return Err(IoError::TooLarge("XLSB exceeds 1 million imported cells".into()));
        }
        Ok(())
    }
}

/// Imports worksheet scalar values and saved formula results; basic PtgRef/PtgInt/PtgMul
/// formulas are decoded back to live formulas. Number formats are omitted; dates remain
/// serial numbers with the workbook's original date system. Inspect warnings.
pub fn read_xlsb(bytes: &[u8]) -> Result<(Workbook, ReadReport), IoError> {
    let mut package = Package::open(bytes)?;
    let types = content_types(&mut package)?;
    let roots = relationships(&mut package, "")?;
    let roots: Vec<_> = roots.iter().filter(|r| r.kind == "officeDocument").collect();
    if roots.len() != 1 {
        return Err(invalid("expected one workbook relationship"));
    }
    let root = roots.first().ok_or_else(|| invalid("missing workbook relationship"))?;
    if root.external {
        return Err(invalid("external workbook relationship"));
    }
    check_type(&types, &root.target, MAIN)?;
    let book = required(&mut package, &root.target)?;
    let mut wb = Workbook::new();
    wb.sheets.clear();
    let mut report = ReadReport::default();
    // No "macro"/"VBA" wording here: hosts treat any such warning as the dedicated
    // macro notice, which would hide the unsupported-formula warning below.
    report.warn("XLSB data-only import: only cell data is imported; formatting, charts and embedded code are not retained, and dates, currency and percentages may display as numbers. Save a new .xlsx file; XLSB saving is not supported.");
    let sheets = workbook(&book, &mut wb, &mut report)?;
    let rels = relationships(&mut package, &root.target)?;
    let mut budget = Budget::default();
    let sst_rels: Vec<_> = rels.iter().filter(|r| r.kind == "sharedStrings").collect();
    if sst_rels.len() > 1 {
        return Err(invalid("multiple shared-string relationships"));
    }
    let strings = if let Some(rel) = sst_rels.first() {
        if rel.external {
            return Err(invalid("external shared-string relationship"));
        }
        check_type(&types, &rel.target, STRINGS)?;
        shared_strings(&required(&mut package, &rel.target)?, &mut budget, &mut report)?
    } else {
        vec![]
    };
    let mut unsupported_formula = false;
    for info in sheets {
        let Some(id) = info.rel else {
            if info.visibility != Visibility::VeryHidden {
                return Err(invalid("worksheet relationship is null"));
            }
            report.warn("XLSB module sheets were skipped.");
            continue;
        };
        let rel = rels.iter().find(|r| r.id == id).ok_or_else(|| invalid("worksheet relationship is missing"))?;
        if rel.external {
            return Err(invalid("external sheet relationship"));
        }
        if rel.kind != "worksheet" {
            if !matches!(rel.kind.as_str(), "chartsheet" | "dialogsheet" | "xlMacrosheet" | "xlIntlMacrosheet") {
                return Err(invalid("unknown sheet relationship type"));
            }
            report.warn("XLSB non-worksheet sheets were skipped.");
            continue;
        }
        check_type(&types, &rel.target, WORKSHEET)?;
        wb.check_sheet_name(&info.name, None).map_err(invalid)?;
        let mut sheet = worksheet(&required(&mut package, &rel.target)?, &info.name, &strings, &mut budget, &mut report, &mut unsupported_formula)?;
        sheet.visibility = info.visibility;
        wb.sheets.push(Arc::new(sheet));
    }
    if unsupported_formula {
        // Hosts surface only the first warning (with a count), so a kept-as-cache
        // formula must be the first thing the user reads, ahead of the general
        // data-only note. One fixed string, never per-cell text.
        let msg = "Some XLSB formulas use unsupported tokens: their cached values are kept and they will not recalculate.";
        report.warn(msg);
        if let Some(at) = report.warnings.iter().position(|w| w == msg) {
            let msg = report.warnings.remove(at);
            report.warnings.insert(0, msg);
        }
    }
    if wb.sheets.is_empty() {
        return Err(invalid("no supported worksheets"));
    }
    wb.active_sheet = wb.sheets.iter().position(|s| s.visibility == Visibility::Visible).unwrap_or(0);
    Ok((wb, report))
}

pub(crate) fn is_xlsb(bytes: &[u8]) -> bool {
    let inspect = || -> Result<bool, IoError> {
        let mut package = Package::open(bytes)?;
        let types = content_types(&mut package)?;
        let roots = relationships(&mut package, "")?;
        let mut books = roots.iter().filter(|r| r.kind == "officeDocument");
        let Some(root) = books.next() else { return Ok(false) };
        Ok(books.next().is_none() && !root.external && check_type(&types, &root.target, MAIN).is_ok())
    };
    inspect().unwrap_or(false)
}

fn required(package: &mut Package<'_>, path: &str) -> Result<Vec<u8>, IoError> {
    package.read(path)?.ok_or_else(|| invalid(format!("missing part {path}")))
}

struct Entry {
    name: String,
    attrs: Vec<(String, String)>,
}
impl Entry {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// The two package metadata parts are flat, namespace-qualified XML documents. Keep only
/// direct child entries, and reject truncated XML instead of guessing a partial relationship.
fn metadata(bytes: &[u8], ns: &[u8], root_name: &[u8]) -> Result<Vec<Entry>, IoError> {
    let mut reader = NsReader::from_reader(bytes);
    let mut depth = 0usize;
    let mut seen = false;
    let mut entries = vec![];
    loop {
        let event = reader.read_event().map_err(|e| IoError::Xml(e.to_string()))?;
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                let (namespace, local) = reader.resolver_mut().resolve_element(e.name());
                let valid_ns = matches!(namespace, ResolveResult::Bound(n) if n.as_ref() == ns);
                if depth == 0 {
                    if seen || !valid_ns || local.as_ref() != root_name {
                        return Err(invalid("invalid package metadata root"));
                    }
                    seen = true;
                } else if depth == 1 && valid_ns {
                    let mut attrs = vec![];
                    for a in e.attributes() {
                        let a = a.map_err(|e| IoError::Xml(e.to_string()))?;
                        if !a.key.as_ref().contains(&b':') {
                            attrs.push((
                                String::from_utf8_lossy(a.key.as_ref()).into_owned(),
                                a.normalized_value(XmlVersion::Explicit1_0).map_err(|e| IoError::Xml(e.to_string()))?.into_owned(),
                            ));
                        }
                    }
                    entries.push(Entry { name: String::from_utf8_lossy(local.as_ref()).into_owned(), attrs });
                }
                if matches!(event, Event::Start(_)) {
                    depth += 1;
                    if depth > crate::xml::MAX_DEPTH {
                        return Err(invalid("package metadata is nested too deeply"));
                    }
                }
            }
            Event::End(_) => depth = depth.checked_sub(1).ok_or_else(|| invalid("unexpected metadata end"))?,
            Event::Text(t) if depth == 0 && !t.xml_content(XmlVersion::Explicit1_0).map_err(|e| IoError::Xml(e.to_string()))?.trim().is_empty() => {
                return Err(invalid("text outside package metadata"));
            }
            Event::DocType(_) => return Err(invalid("DOCTYPE in package metadata is unsupported")),
            Event::Eof => break,
            _ => {}
        }
    }
    if !seen || depth != 0 {
        return Err(invalid("incomplete package metadata"));
    }
    Ok(entries)
}

fn content_types(package: &mut Package<'_>) -> Result<Vec<Entry>, IoError> {
    let data = package.read_limited("[Content_Types].xml", MAX_META)?.ok_or_else(|| invalid("missing content types"))?;
    metadata(&data, CT_NS, b"Types")
}

fn check_type(types: &[Entry], path: &str, expected: &str) -> Result<(), IoError> {
    let found = types.iter().find(|e| e.name == "Override" && e.attr("PartName").is_some_and(|p| normalize(p) == normalize(path))).or_else(|| {
        types.iter().find(|e| {
            e.name == "Default" && e.attr("Extension").is_some_and(|ext| path.rsplit('.').next().is_some_and(|p| p.eq_ignore_ascii_case(ext)))
        })
    });
    let actual = found.and_then(|e| e.attr("ContentType"));
    if actual != Some(expected) && !(expected == MAIN && actual == Some(BINARY_MAIN)) {
        return Err(invalid(format!("wrong or missing content type for {path}")));
    }
    Ok(())
}

fn relationships(package: &mut Package<'_>, path: &str) -> Result<Vec<Rel>, IoError> {
    let (dir, file) = split_dir(path);
    let relpath = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
    let data = package.read_limited(&relpath, MAX_META)?.ok_or_else(|| invalid(format!("missing relationships for {path}")))?;
    let mut out: Vec<Rel> = vec![];
    for e in metadata(&data, REL_NS, b"Relationships")? {
        if e.name != "Relationship" {
            continue;
        }
        let id = e.attr("Id").filter(|s| !s.is_empty()).ok_or_else(|| invalid("relationship has no ID"))?;
        if out.iter().any(|r| r.id == id) {
            return Err(invalid("duplicate relationship ID"));
        }
        let ty = e.attr("Type").ok_or_else(|| invalid("relationship has no type"))?;
        let kind = ty
            .strip_prefix(REL_TYPE)
            .or_else(|| ty.strip_prefix(STRICT_REL_TYPE))
            .or_else(|| ty.strip_prefix(MS_REL_TYPE))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("unsupported:{ty}"));
        let target = e.attr("Target").ok_or_else(|| invalid("relationship has no target"))?;
        let external = e.attr("TargetMode") == Some("External");
        out.push(Rel { id: id.into(), kind, target: if external { target.into() } else { resolve(dir, target) }, external });
    }
    Ok(out)
}

struct Bytes<'a> {
    rest: &'a [u8],
}
impl<'a> Bytes<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], IoError> {
        let out = self.rest.get(..n).ok_or_else(|| invalid("truncated record or string"))?;
        self.rest = self.rest.get(n..).ok_or_else(|| invalid("truncated record"))?;
        Ok(out)
    }
    fn u8(&mut self) -> Result<u8, IoError> {
        self.take(1)?.first().copied().ok_or_else(|| invalid("truncated byte"))
    }
    fn u16(&mut self) -> Result<u16, IoError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().map_err(|_| invalid("truncated u16"))?))
    }
    fn u32(&mut self) -> Result<u32, IoError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| invalid("truncated u32"))?))
    }
    fn f64(&mut self) -> Result<f64, IoError> {
        let n = f64::from_le_bytes(self.take(8)?.try_into().map_err(|_| invalid("truncated number"))?);
        if !n.is_finite() {
            return Err(invalid("nonfinite numeric value"));
        }
        Ok(n)
    }
    fn string(&mut self, max: u32, nullable: bool) -> Result<Option<String>, IoError> {
        let count = self.u32()?;
        if nullable && count == u32::MAX {
            return Ok(None);
        }
        if count > max {
            return Err(IoError::TooLarge("XLSB string length exceeds its limit".into()));
        }
        let size = (count as usize).checked_mul(2).ok_or_else(|| invalid("string length overflow"))?;
        let bytes = self.take(size)?;
        let mut text = String::new();
        for ch in char::decode_utf16(bytes.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes)) {
            text.push(ch.map_err(|_| invalid("invalid UTF-16 string"))?);
        }
        Ok(Some(text))
    }
    fn text(&mut self, max: u32) -> Result<String, IoError> {
        self.string(max, false)?.ok_or_else(|| invalid("null string"))
    }
    fn finish(self) -> Result<(), IoError> {
        if !self.rest.is_empty() {
            return Err(invalid("unexpected bytes after record payload"));
        }
        Ok(())
    }
}

struct Records<'a> {
    bytes: Bytes<'a>,
    count: usize,
    blocks: Vec<u16>,
}
impl<'a> Records<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes: Bytes::new(bytes), count: 0, blocks: vec![] }
    }
    fn next(&mut self, report: &mut ReadReport) -> Result<Option<(u16, &'a [u8])>, IoError> {
        while !self.bytes.rest.is_empty() {
            self.count += 1;
            if self.count > MAX_RECORDS {
                return Err(IoError::TooLarge("XLSB part contains too many records".into()));
            }
            let first = self.bytes.u8()?;
            let id = if first & 0x80 == 0 {
                first as u16
            } else {
                let id = u16::from(first & 0x7f) | (u16::from(self.bytes.u8()? & 0x7f) << 7);
                if id < 128 {
                    return Err(invalid("invalid two-byte record type"));
                }
                id
            };
            let mut size = 0usize;
            for shift in [0, 7, 14, 21] {
                let b = self.bytes.u8()?;
                size |= usize::from(b & 0x7f) << shift;
                // The high bit of the fourth length byte is ignored by MS-XLSB.
                if b & 0x80 == 0 || shift == 21 {
                    break;
                }
            }
            let payload = self.bytes.take(size)?;
            match id {
                35 | 37 => {
                    let mut b = Bytes::new(payload);
                    if id == 35 {
                        b.take(4)?;
                    } else {
                        let count = b.u16()?;
                        if count == 0 {
                            return Err(invalid("empty alternate-content version list"));
                        }
                        b.take(usize::from(count) * 4)?;
                    }
                    b.finish()?;
                    if self.blocks.len() >= 64 {
                        return Err(invalid("extension blocks nested too deeply"));
                    }
                    self.blocks.push(id + 1);
                    report.warn("Unsupported XLSB future-record and alternate-content blocks were skipped.");
                }
                36 | 38 => {
                    if self.blocks.pop() != Some(id) || !payload.is_empty() {
                        return Err(invalid("mismatched extension block end"));
                    }
                }
                _ if !self.blocks.is_empty() => {}
                _ => return Ok(Some((id, payload))),
            }
        }
        if !self.blocks.is_empty() {
            return Err(invalid("unterminated extension block"));
        }
        Ok(None)
    }
    fn first(&mut self, id: u16, report: &mut ReadReport) -> Result<(), IoError> {
        if self.next(report)? != Some((id, &[])) {
            return Err(invalid("missing part begin record"));
        }
        Ok(())
    }
    fn end(&mut self, payload: &[u8], report: &mut ReadReport) -> Result<(), IoError> {
        if !payload.is_empty() || self.next(report)?.is_some() {
            return Err(invalid("records after part end"));
        }
        Ok(())
    }
}

struct SheetInfo {
    name: String,
    rel: Option<String>,
    visibility: Visibility,
}
fn workbook(bytes: &[u8], wb: &mut Workbook, report: &mut ReadReport) -> Result<Vec<SheetInfo>, IoError> {
    let mut records = Records::new(bytes);
    records.first(131, report)?;
    let mut sheets = vec![];
    let mut bundle = false;
    let mut bundle_seen = false;
    while let Some((id, payload)) = records.next(report)? {
        let mut b = Bytes::new(payload);
        match id {
            132 => {
                if bundle || !bundle_seen {
                    return Err(invalid("incomplete worksheet list"));
                }
                records.end(payload, report)?;
                return Ok(sheets);
            }
            143 => {
                if bundle_seen {
                    return Err(invalid("duplicate worksheet list"));
                }
                bundle_seen = true;
                bundle = true;
                b.finish()?;
            }
            144 => {
                if !bundle {
                    return Err(invalid("unexpected worksheet list end"));
                }
                bundle = false;
                b.finish()?;
            }
            153 => {
                wb.date_system = if b.u32()? & 1 != 0 { DateSystem::D1904 } else { DateSystem::D1900 };
                b.u32()?;
                b.text(31)?;
                b.finish()?;
            }
            156 => {
                if !bundle {
                    return Err(invalid("worksheet outside the worksheet list"));
                }
                if sheets.len() >= MAX_SHEETS {
                    return Err(IoError::TooLarge("XLSB exceeds 1024 sheets".into()));
                }
                let visibility = match b.u32()? {
                    0 => Visibility::Visible,
                    1 => Visibility::Hidden,
                    2 => Visibility::VeryHidden,
                    _ => return Err(invalid("invalid sheet visibility")),
                };
                let sheet_id = b.u32()?;
                if !(1..=65535).contains(&sheet_id) {
                    return Err(invalid("invalid worksheet ID"));
                }
                let rel = b.string(255, true)?;
                let name = b.text(31)?;
                b.finish()?;
                sheets.push(SheetInfo { name, rel, visibility });
            }
            _ => {}
        }
    }
    Err(invalid("missing workbook end record"))
}

fn rich_string(b: &mut Bytes<'_>) -> Result<String, IoError> {
    let flags = b.u8()?;
    let text = b.text(32767)?;
    if flags & 1 != 0 {
        let count = b.u32()?;
        if count > 32767 {
            return Err(invalid("too many rich-text runs"));
        }
        b.take(count as usize * 4)?;
    }
    if flags & 2 != 0 {
        b.text(32767)?;
        let count = b.u32()?;
        if count > 32767 {
            return Err(invalid("too many phonetic runs"));
        }
        // [MS-XLSB] 2.5.103 PhRun: ichFirst, ichMom, cchMom, ifnt (u16 each)
        // then phType/alcH/unused1 (16 bits) = 10 bytes. A RichStr is always
        // the last field of its record (BrtSSTItem, BrtCellRichSt) and
        // phonetic data is not imported, so tolerate writers that pad runs:
        // require the documented size, then drop whatever follows.
        b.take(count as usize * 10)?;
        b.rest = &[];
    }
    Ok(text)
}

fn shared_strings(bytes: &[u8], budget: &mut Budget, report: &mut ReadReport) -> Result<Vec<Arc<str>>, IoError> {
    let mut records = Records::new(bytes);
    let Some((159, payload)) = records.next(report)? else {
        return Err(invalid("missing shared-string begin record"));
    };
    let mut header = Bytes::new(payload);
    let total = header.u32()?;
    let unique = header.u32()?;
    header.finish()?;
    if unique > total || unique as usize > MAX_STRINGS {
        return Err(IoError::TooLarge("invalid or oversized shared-string count".into()));
    }
    let mut strings = vec![];
    while let Some((id, payload)) = records.next(report)? {
        match id {
            160 => {
                records.end(payload, report)?;
                if strings.len() != unique as usize {
                    return Err(invalid("shared-string count does not match records"));
                }
                return Ok(strings);
            }
            19 => {
                if strings.len() >= unique as usize {
                    return Err(invalid("too many shared-string items"));
                }
                let mut b = Bytes::new(payload);
                let text = rich_string(&mut b)?;
                b.finish()?;
                budget.text(text.len())?;
                strings.push(Arc::from(text));
            }
            _ => return Err(invalid("unexpected shared-string record")),
        }
    }
    Err(invalid("missing shared-string end record"))
}

fn error(code: u8) -> Result<CellError, IoError> {
    Ok(match code {
        0x00 => CellError::Null,
        0x07 => CellError::Div0,
        0x0f => CellError::Value,
        0x17 => CellError::Ref,
        0x1d => CellError::Name,
        0x24 => CellError::Num,
        0x2a => CellError::NA,
        0x2b => CellError::GettingData,
        _ => return Err(invalid("unknown cell error code")),
    })
}
fn boolean(b: &mut Bytes<'_>) -> Result<bool, IoError> {
    match b.u8()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(invalid("invalid boolean value")),
    }
}
/// Tree depth decoded here at most: a tree-depth budget, not the parser's depth
/// limit. Operator chains do not count toward that limit (the parser folds
/// left-associated operators iteratively; its binding cap is text length), but the
/// decoded tree is walked recursively downstream — shape canonicalisation,
/// printing, `Box` drop — so past this depth a chain keeps its cached value instead.
const MAX_TREE_DEPTH: u32 = 256;

/// What a formula record decoded to: no formula (a plain cell), a formula tree, or a
/// legal formula outside the decoded subset whose cached value the caller keeps.
enum FormulaText {
    None,
    Decoded(Expr),
    Unsupported,
}

/// Every first byte MS-XLSB allows a Ptg to start with (2.5.98.16). A byte outside
/// this table is corrupt input; a byte inside it but outside the decoded subset
/// (PtgPow, PtgArea, PtgExp, PtgFunc, ...) is legal and falls back to the cache.
fn known_ptg(byte: u8) -> bool {
    matches!(byte, 0x01 | 0x03..=0x17 | 0x18 | 0x19 | 0x1C..=0x2D | 0x39..=0x3D | 0x40..=0x4D | 0x59..=0x5D | 0x60..=0x6D | 0x79..=0x7D)
}

/// The precedence of a binary child, for placing only the Paren nodes the printed
/// text needs to reparse to this tree: the printer adds no parentheses of its own,
/// so a right-nested or lower-binding child must arrive already wrapped.
/// One end of a reference from a row and its ColRelShort field (2.5.26).
fn anchor_from(row: u32, field: u16) -> Result<Anchor, IoError> {
    Anchor::at(CellRef::new(row, u32::from(field & 0x3FFF)), field & 0x8000 == 0, field & 0x4000 == 0)
        .ok_or_else(|| invalid("formula reference is out of bounds"))
}

/// The five aggregates decoded here, by Ftab id (2.5.98.10). Every other function
/// is unsupported, however it is spelled: the name is never guessed from an id
/// outside this table.
fn aggregate_name(iftab: u16) -> Option<&'static str> {
    match iftab {
        0 => Some("COUNT"),
        4 => Some("SUM"),
        5 => Some("AVERAGE"),
        6 => Some("MIN"),
        7 => Some("MAX"),
        _ => None,
    }
}

fn binary_precedence(e: &Expr) -> Option<u8> {
    match e {
        Expr::Binary(op, _, _) => Some(op.precedence()),
        _ => None,
    }
}

fn paren_wrap(e: Expr, wrap: bool) -> Expr {
    if wrap { Expr::Paren(Box::new(e)) } else { e }
}

/// Decodes PtgRef/PtgInt/PtgNum with the four arithmetic operators, unary +-,
/// PtgParen, and one-area aggregate calls (PtgArea with PtgAttrSum/PtgFunc/
/// PtgFuncVar for SUM/AVERAGE/MIN/MAX/COUNT) from an rgce into the exact RPN tree:
/// right-nesting (`A*(B*C)`, `A-(B-C)`) is preserved, never re-associated, by wrapping only the child the
/// precedence rules require (a lower-binding left child, a same-or-lower right
/// child, or a binary child of a unary operator). Each stack entry carries its
/// tree depth (0 for a plain operand); past MAX_TREE_DEPTH the cache is kept.
/// Building the tree is linear in the token count -- no text is concatenated.
fn decode_rgce(rgce: &[u8]) -> Result<FormulaText, IoError> {
    let mut b = Bytes::new(rgce);
    // Each entry: the tree, its depth, and whether it is a bare area (only an
    // aggregate call may consume one; anything else falls back to the cache).
    let mut stack: Vec<(Expr, u32, bool)> = vec![];
    while !b.rest.is_empty() {
        let token = b.u8()?;
        match token {
            // PtgRef (2.5.98.68) in any PtgDataType spelling (0x24/0x44/0x64), then an
            // RgceLoc: a u32 row and a ColRelShort column (2.5.98.91, 2.5.26) -- the
            // column in the low 14 bits, fColRel at bit 14, fRwRel at bit 15. Not
            // BIFF8, whose row here is two bytes.
            0x24 | 0x44 | 0x64 => {
                let row = b.u32()?;
                if row >= MAX_ROWS {
                    return Err(invalid("formula reference row is out of bounds"));
                }
                let field = b.u16()?;
                let anchor = anchor_from(row, field)?;
                stack.push((Expr::Ref(Reference { sheet: SheetSel::Current, kind: RefKind::Cell(anchor) }), 0, false));
            }
            // PtgInt (2.5.98.49): the token byte plus a u16. PtgNum (2.5.98.63): plus
            // an f64, rejected by Bytes::f64 when nonfinite.
            0x1E => stack.push((Expr::Number(f64::from(b.u16()?)), 0, false)),
            0x1F => stack.push((Expr::Number(b.f64()?), 0, false)),
            // PtgAdd/PtgSub/PtgMul/PtgDiv (2.5.98.17, .75, .59, .37).
            0x03..=0x06 => {
                let op = match token {
                    0x03 => BinOp::Add,
                    0x04 => BinOp::Sub,
                    0x05 => BinOp::Mul,
                    _ => BinOp::Div,
                };
                let (right, right_depth, right_is_area) = stack.pop().ok_or_else(|| invalid("formula binary operator is missing an operand"))?;
                let (left, left_depth, left_is_area) = stack.pop().ok_or_else(|| invalid("formula binary operator is missing an operand"))?;
                if left_is_area || right_is_area {
                    return Ok(FormulaText::Unsupported);
                }
                let wrap_left = matches!(binary_precedence(&left), Some(p) if p < op.precedence());
                let wrap_right = matches!(binary_precedence(&right), Some(p) if p <= op.precedence());
                let depth = (left_depth + u32::from(wrap_left)).max(right_depth + u32::from(wrap_right)) + 1;
                if depth > MAX_TREE_DEPTH {
                    return Ok(FormulaText::Unsupported);
                }
                let node = Expr::Binary(op, Box::new(paren_wrap(left, wrap_left)), Box::new(paren_wrap(right, wrap_right)));
                stack.push((node, depth, false));
            }
            // PtgUPlus/PtgUMinus (2.5.98.79, .77).
            0x12 | 0x13 => {
                let (child, child_depth, child_is_area) = stack.pop().ok_or_else(|| invalid("formula unary operator is missing an operand"))?;
                if child_is_area {
                    return Ok(FormulaText::Unsupported);
                }
                let wrap = binary_precedence(&child).is_some();
                let depth = child_depth + u32::from(wrap) + 1;
                if depth > MAX_TREE_DEPTH {
                    return Ok(FormulaText::Unsupported);
                }
                let op = if token == 0x12 { UnOp::Plus } else { UnOp::Neg };
                stack.push((Expr::Unary(op, Box::new(paren_wrap(child, wrap))), depth, false));
            }
            // PtgParen (2.5.98.64): a display parenthesis becomes a Paren node.
            0x15 => {
                let (child, child_depth, child_is_area) = stack.pop().ok_or_else(|| invalid("formula parenthesis is missing an operand"))?;
                if child_is_area {
                    return Ok(FormulaText::Unsupported);
                }
                let depth = child_depth + 1;
                if depth > MAX_TREE_DEPTH {
                    return Ok(FormulaText::Unsupported);
                }
                stack.push((Expr::Paren(Box::new(child)), depth, false));
            }
            // PtgArea (2.5.98.18) in any PtgDataType spelling, then an RgceArea
            // (2.5.98.89): rowFirst, rowLast, columnFirst, columnLast -- the same
            // relative-as-coordinates rule as PtgRef, per corner.
            0x25 | 0x45 | 0x65 => {
                let row_first = b.u32()?;
                let row_last = b.u32()?;
                let col_first = b.u16()?;
                let col_last = b.u16()?;
                if row_first >= MAX_ROWS || row_last >= MAX_ROWS || row_first > row_last || (col_first & 0x3FFF) > (col_last & 0x3FFF) {
                    return Err(invalid("formula area is out of bounds"));
                }
                let first = anchor_from(row_first, col_first)?;
                let last = anchor_from(row_last, col_last)?;
                stack.push((Expr::Ref(Reference { sheet: SheetSel::Current, kind: RefKind::Range(first, last) }), 0, true));
            }
            // PtgFunc (2.5.98.45): a fixed-parameter call. Only the five aggregates
            // over one same-sheet area decode; every other function falls back.
            0x21 | 0x41 | 0x61 => {
                let Some(name) = aggregate_name(b.u16()?) else {
                    return Ok(FormulaText::Unsupported);
                };
                let (arg, arg_depth, is_area) = stack.pop().ok_or_else(|| invalid("formula function is missing its argument"))?;
                if !is_area {
                    return Ok(FormulaText::Unsupported);
                }
                let depth = arg_depth + 1;
                if depth > MAX_TREE_DEPTH {
                    return Ok(FormulaText::Unsupported);
                }
                stack.push((Expr::Call(name.to_string(), vec![arg]), depth, false));
            }
            // PtgFuncVar (2.5.98.46): how Excel spells the variable-parameter
            // aggregates. Only the one-area spelling decodes; a Cetab tab word
            // (bit 15 set) or any other argument count falls back.
            0x22 | 0x42 | 0x62 => {
                let argc = b.u8()?;
                let tab = b.u16()?;
                if argc != 1 || tab & 0x8000 != 0 {
                    return Ok(FormulaText::Unsupported);
                }
                let Some(name) = aggregate_name(tab & 0x7FFF) else {
                    return Ok(FormulaText::Unsupported);
                };
                let (arg, arg_depth, is_area) = stack.pop().ok_or_else(|| invalid("formula function is missing its argument"))?;
                if !is_area {
                    return Ok(FormulaText::Unsupported);
                }
                let depth = arg_depth + 1;
                if depth > MAX_TREE_DEPTH {
                    return Ok(FormulaText::Unsupported);
                }
                stack.push((Expr::Call(name.to_string(), vec![arg]), depth, false));
            }
            // PtgAttrSum (2.5.98.33): token pair 0x19/0x10 plus two unused bytes;
            // Excel's own spelling of SUM over the expression below it.
            0x19 => {
                if b.u8()? != 0x10 {
                    return Ok(FormulaText::Unsupported);
                }
                b.take(2)?;
                let (arg, arg_depth, is_area) = stack.pop().ok_or_else(|| invalid("formula function is missing its argument"))?;
                if !is_area {
                    return Ok(FormulaText::Unsupported);
                }
                let depth = arg_depth + 1;
                if depth > MAX_TREE_DEPTH {
                    return Ok(FormulaText::Unsupported);
                }
                stack.push((Expr::Call("SUM".to_string(), vec![arg]), depth, false));
            }
            byte if known_ptg(byte) => return Ok(FormulaText::Unsupported),
            _ => return Err(invalid("unknown formula token")),
        }
    }
    let mut operands = stack.into_iter();
    match (operands.next(), operands.next()) {
        (Some((expr, _, false)), None) => Ok(FormulaText::Decoded(expr)),
        (Some((_, _, true)), None) => Ok(FormulaText::Unsupported),
        _ => Err(invalid("formula does not reduce to one operand")),
    }
}

/// Reads a CellParsedFormula (2.5.98.4): flags, cce, rgce, cb, rgcb. Framing errors
/// (lengths running past the record) reject the file; the token stream decides
/// between a decoded formula and a kept cache.
fn formula_text(b: &mut Bytes<'_>, budget: &mut Budget) -> Result<FormulaText, IoError> {
    b.take(2)?;
    let cce = b.u32()?;
    if !(1..=16384).contains(&cce) {
        return Err(invalid("invalid formula token length"));
    }
    let rgce = b.take(cce as usize)?;
    let extra = b.u32()?;
    b.take(extra as usize)?;
    let decoded = decode_rgce(rgce)?;
    // The decoded tokens never need rgcb: extra bytes after them are structurally
    // invalid, not data to skip. Unsupported formulas may still carry a legal rgcb.
    if extra != 0 && matches!(decoded, FormulaText::Decoded(_)) {
        return Err(invalid("decoded formula carries unexpected extra data"));
    }
    if let FormulaText::Decoded(expr) = &decoded {
        // The printed text must stay within the parser's own length limit (8192
        // characters, ASCII here) or a reopen could not parse it back; a longer
        // tree keeps its cached value instead. The print also meters the text
        // budget below.
        let text = cella_formula::print(expr);
        if text.len() > cella_formula::MAX_FORMULA_LEN {
            return Ok(FormulaText::Unsupported);
        }
        // The printed text must also parse back to itself. Tree depth alone cannot
        // see the parser's counter: 256 negations or parentheses decode here but
        // reparse past its limit, and storing them would surface as an unparseable
        // formula on reopen instead of the cached value.
        match cella_formula::parse(&text) {
            Ok(reparsed) if cella_formula::print(&reparsed) == text => {}
            _ => return Ok(FormulaText::Unsupported),
        }
        budget.text(text.len())?;
    }
    Ok(decoded)
}
fn value(id: u16, b: &mut Bytes<'_>, strings: &[Arc<str>], budget: &mut Budget) -> Result<(Value, FormulaText), IoError> {
    let value = match id {
        1 => Value::Empty,
        2 => {
            let rk = b.u32()?;
            let n = if rk & 2 != 0 { ((rk as i32) >> 2) as f64 } else { f64::from_bits(u64::from(rk & !3) << 32) };
            let n = if rk & 1 != 0 { n / 100.0 } else { n };
            if !n.is_finite() {
                return Err(invalid("nonfinite RK number"));
            }
            Value::Number(n)
        }
        3 | 11 => Value::Error(error(b.u8()?)?),
        4 | 10 => Value::Bool(boolean(b)?),
        5 | 9 => Value::Number(b.f64()?),
        6 | 8 | 62 => {
            let s = if id == 62 { rich_string(b)? } else { b.text(32767)? };
            budget.text(s.len())?;
            Value::Text(Arc::from(s))
        }
        7 => Value::Text(strings.get(b.u32()? as usize).cloned().ok_or_else(|| invalid("shared-string index is out of bounds"))?),
        _ => return Err(invalid("unsupported cell record")),
    };
    let formula = if (8..=11).contains(&id) { formula_text(b, budget)? } else { FormulaText::None };
    Ok((value, formula))
}

fn worksheet(
    bytes: &[u8],
    name: &str,
    strings: &[Arc<str>],
    budget: &mut Budget,
    report: &mut ReadReport,
    unsupported_formula: &mut bool,
) -> Result<Sheet, IoError> {
    let mut records = Records::new(bytes);
    records.first(129, report)?;
    let mut sheet = Sheet::new(name);
    let mut shapes = ShapeTable::default();
    let mut data = false;
    let mut data_seen = false;
    let mut row = None;
    let mut col = None;
    while let Some((id, payload)) = records.next(report)? {
        let mut b = Bytes::new(payload);
        match id {
            130 => {
                if data || !data_seen {
                    return Err(invalid("incomplete worksheet data"));
                }
                records.end(payload, report)?;
                return Ok(sheet);
            }
            145 => {
                if data_seen {
                    return Err(invalid("duplicate worksheet data"));
                }
                data_seen = true;
                data = true;
                b.finish()?;
            }
            146 => {
                if !data {
                    return Err(invalid("unexpected worksheet data end"));
                }
                data = false;
                b.finish()?;
            }
            0 => {
                if !data {
                    return Err(invalid("row outside worksheet data"));
                }
                let r = b.u32()?;
                if r >= MAX_ROWS || row.is_some_and(|previous| r <= previous) {
                    return Err(invalid("row is out of bounds or unordered"));
                }
                b.take(9)?;
                let spans = b.u32()?;
                if spans > 16 {
                    return Err(invalid("too many row spans"));
                }
                b.take(spans as usize * 8)?;
                b.finish()?;
                row = Some(r);
                col = None;
            }
            1..=11 | 62 => {
                if !data {
                    return Err(invalid("cell outside worksheet data"));
                }
                let r = row.ok_or_else(|| invalid("cell before row header"))?;
                let c = b.u32()?;
                if c >= MAX_COLS || col.is_some_and(|previous| c <= previous) {
                    return Err(invalid("column is out of bounds or unordered"));
                }
                b.u32()?; // Style index and phonetic flag; formatting is not imported.
                let (value, formula) = value(id, &mut b, strings, budget)?;
                b.finish()?;
                let formula = match formula {
                    FormulaText::Decoded(expr) => Some(Arc::new(Formula::from_expr_at(expr, CellRef::new(r, c), &mut shapes, false))),
                    FormulaText::Unsupported => {
                        *unsupported_formula = true;
                        None
                    }
                    FormulaText::None => None,
                };
                if !value.is_empty() || formula.is_some() {
                    budget.cell()?;
                    let mut cell = Cell::value(value);
                    cell.formula = formula;
                    sheet.cells.set(CellRef::new(r, c), cell);
                }
                col = Some(c);
            }
            176 => {
                if data {
                    return Err(invalid("merge inside worksheet data"));
                }
                let r0 = b.u32()?;
                let r1 = b.u32()?;
                let c0 = b.u32()?;
                let c1 = b.u32()?;
                b.finish()?;
                if r0 > r1 || c0 > c1 || r1 >= MAX_ROWS || c1 >= MAX_COLS {
                    report.warn("Invalid XLSB merged ranges were skipped.");
                    continue;
                }
                if sheet.merges.len() >= 100_000 {
                    return Err(IoError::TooLarge("XLSB exceeds 100000 merges".into()));
                }
                sheet.merges.push(RangeRef::new(CellRef::new(r0, c0), CellRef::new(r1, c1)));
            }
            _ => {}
        }
    }
    Err(invalid("missing worksheet end record"))
}
