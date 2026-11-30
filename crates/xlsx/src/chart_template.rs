//! Chart templates (`.crtx`): the package Excel applies to another chart.
//!
//! A template is a package of its own, not a workbook: its main part is the chart part, which the
//! root relationships name as the officeDocument, and the chart's own style and colour parts may
//! sit beside it. Excel's templates also carry a thumbnail and a theme override; both are optional,
//! and Cella writes neither — a package of the chart part and, when the chart was read with them,
//! its style and colour parts. Reading goes through the relationships, so any part layout Excel
//! writes is found.

use std::io::{Cursor, Write as _};

use cella_model::{Chart, Workbook};

use crate::IoError;
use crate::package::Package;
use crate::read::find_rel;

/// Where a template's chart part sits in the package Cella writes.
const CHART_PART: &str = "chart/chart.xml";
const NS_RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const NS_CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";

/// A `.crtx` for `chart` (a chart of sheet `si`): the chart part, plus the style and colour parts
/// the chart was read with, so the template keeps the look it was saved from.
pub fn write_chart_template(wb: &Workbook, si: usize, chart: &Chart) -> Result<Vec<u8>, IoError> {
    let part = crate::chart::write_chart(wb, si, chart, "template.xlsx");
    let has_style = part.style.is_some();
    let has_colors = part.colors.is_some();
    let mut files: Vec<(String, Vec<u8>)> = vec![(CHART_PART.to_string(), part.xml.into_bytes())];
    let mut overrides = String::new();
    let mut rels = String::new();
    if let Some(style) = part.style {
        files.push(("chart/charts/style1.xml".into(), style.into_bytes()));
        overrides.push_str("<Override PartName=\"/chart/charts/style1.xml\" ContentType=\"application/vnd.ms-office.chartstyle+xml\"/>");
        rels.push_str(
            "<Relationship Id=\"rId1\" Type=\"http://schemas.microsoft.com/office/2011/relationships/chartStyle\" Target=\"charts/style1.xml\"/>",
        );
    }
    if let Some(colors) = part.colors {
        files.push(("chart/charts/colors1.xml".into(), colors.into_bytes()));
        overrides.push_str("<Override PartName=\"/chart/charts/colors1.xml\" ContentType=\"application/vnd.ms-office.chartcolorstyle+xml\"/>");
        let id = if has_style { "rId2" } else { "rId1" };
        rels.push_str(&format!(
            "<Relationship Id=\"{id}\" Type=\"http://schemas.microsoft.com/office/2011/relationships/chartColorStyle\" Target=\"charts/colors1.xml\"/>"
        ));
    }
    let types = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"{NS_CT}\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/{CHART_PART}\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>{overrides}</Types>"
    );
    let root_rels = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"{NS_RELS}\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"{CHART_PART}\"/></Relationships>"
    );
    let mut entries: Vec<(String, Vec<u8>)> =
        vec![("[Content_Types].xml".into(), types.into_bytes()), ("_rels/.rels".into(), root_rels.into_bytes())];
    // A chart with no style parts has no relationships part either.
    if has_style || has_colors {
        let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"{NS_RELS}\">{rels}</Relationships>");
        entries.push(("chart/_rels/chart.xml.rels".into(), xml.into_bytes()));
    }
    entries.extend(files);
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    // Stored, not deflated: a template is a few kilobytes and the plain writer works where the
    // deflate thread pool does not (wasm).
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in entries {
        zip.start_file(name.as_str(), opts).map_err(|e| IoError::Zip(e.to_string()))?;
        zip.write_all(&data).map_err(|e| IoError::Zip(e.to_string()))?;
    }
    let out = zip.finish().map_err(|e| IoError::Zip(e.to_string()))?;
    Ok(out.into_inner())
}

/// The chart a `.crtx` package carries, or `None` when the package's main part is not a chart Cella
/// models (a 3-D or surface template, a broken package).
pub fn read_chart_template(bytes: &[u8]) -> Option<Chart> {
    let mut pkg = Package::open(bytes).ok()?;
    // The main part is whatever the root relationships name; Excel writes chart/chart.xml.
    let named = pkg.rels("").ok().and_then(|rels| find_rel(&rels, "officeDocument").map(|r| r.target.clone()));
    let part = named.as_deref().unwrap_or(CHART_PART);
    let part = part.strip_prefix('/').unwrap_or(part);
    let el = pkg.read_xml(part).ok()??;
    crate::chart::read_chart(&el).or_else(|| crate::chartex::read_chartex(&el))
}
