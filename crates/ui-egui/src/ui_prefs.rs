//! Round-4 interface preferences: which optional status-bar items show, how wide each task pane
//! is, and where each confirmed dialog was last placed.
//!
//! The file saved as `ui.json` is read leniently at the value level: a missing key, a wrong type
//! or an out-of-range entry falls back for that item only and never resets the other UI
//! preferences. Missing geometry stays absent rather than writing defaults into the file.

use std::collections::BTreeMap;

use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value as Json;

const PANE_WIDTH_MIN: f32 = 220.0;
const PANE_WIDTH_MAX: f32 = 520.0;
const TASK_PANE_DEFAULT_WIDTH: f32 = 300.0;
const PIVOT_PANE_DEFAULT_WIDTH: f32 = 280.0;
const DIALOG_POSITION_LIMIT: f32 = 16_384.0;
const MAX_DIALOG_POSITIONS: usize = 64;

/// One optional group or statistic in the status bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusItem {
    Sum,
    Average,
    Count,
    NumericalCount,
    Min,
    Max,
    ViewSwitch,
    Zoom,
    Accessibility,
}

/// Which optional status-bar items are shown. Blocking statuses (mode, busy, errors, circular
/// references, and similar) are deliberately not represented here and cannot be hidden.
/// How the status-bar figures group their digits (WPS, probed 2026-12-30): the three
/// choices are mutually exclusive menu radios, and `Plain` is the unchecked state.
/// `Thousand` is the default because it is what a General cell already showed before the
/// choice existed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StatusNumberFormat {
    Plain,
    ChineseUnits,
    Thousand,
    TenThousand,
}

impl StatusNumberFormat {
    fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "plain" => Self::Plain,
            "chineseUnits" => Self::ChineseUnits,
            "thousand" => Self::Thousand,
            "tenThousand" => Self::TenThousand,
            _ => return None,
        })
    }
}

/// Which optional status-bar items are shown, and in which number format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusBarItems {
    pub sum: bool,
    pub average: bool,
    pub count: bool,
    pub numerical_count: bool,
    pub min: bool,
    pub max: bool,
    pub view_switch: bool,
    pub zoom: bool,
    pub accessibility: bool,
    pub number_format: StatusNumberFormat,
}

impl Default for StatusBarItems {
    fn default() -> Self {
        StatusBarItems {
            sum: true,
            average: true,
            count: true,
            numerical_count: false,
            min: false,
            max: false,
            view_switch: true,
            zoom: true,
            accessibility: true,
            number_format: StatusNumberFormat::Thousand,
        }
    }
}

impl<'de> Deserialize<'de> for StatusBarItems {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Json::deserialize(deserializer)?;
        let defaults = Self::default();
        let Some(map) = value.as_object() else {
            return Ok(defaults);
        };
        let read = |key: &str, default: bool| map.get(key).and_then(Json::as_bool).unwrap_or(default);
        Ok(StatusBarItems {
            sum: read("sum", defaults.sum),
            average: read("average", defaults.average),
            count: read("count", defaults.count),
            numerical_count: read("numericalCount", defaults.numerical_count),
            min: read("min", defaults.min),
            max: read("max", defaults.max),
            view_switch: read("viewSwitch", defaults.view_switch),
            zoom: read("zoom", defaults.zoom),
            accessibility: read("accessibility", defaults.accessibility),
            number_format: map.get("numberFormat").and_then(Json::as_str).and_then(StatusNumberFormat::from_key).unwrap_or(defaults.number_format),
        })
    }
}

/// The task-pane families that keep a width of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PaneKind {
    Comments,
    Watch,
    Selection,
    FormatChart,
    Queries,
    PivotFields,
}

impl PaneKind {
    fn key(self) -> &'static str {
        match self {
            PaneKind::Comments => "comments",
            PaneKind::Watch => "watch",
            PaneKind::Selection => "selection",
            PaneKind::FormatChart => "formatChart",
            PaneKind::Queries => "queries",
            PaneKind::PivotFields => "pivotFields",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        match key {
            "comments" => Some(PaneKind::Comments),
            "watch" => Some(PaneKind::Watch),
            "selection" => Some(PaneKind::Selection),
            "formatChart" => Some(PaneKind::FormatChart),
            "queries" => Some(PaneKind::Queries),
            "pivotFields" => Some(PaneKind::PivotFields),
            _ => None,
        }
    }

    pub(crate) fn default_width(self) -> f32 {
        match self {
            PaneKind::PivotFields => PIVOT_PANE_DEFAULT_WIDTH,
            _ => TASK_PANE_DEFAULT_WIDTH,
        }
    }
}

/// Explicit pane widths only; an absent family uses its built-in default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaneWidths(BTreeMap<PaneKind, f32>);

impl PaneWidths {
    pub(crate) fn get(&self, kind: PaneKind) -> Option<f32> {
        self.0.get(&kind).copied()
    }

    pub(crate) fn insert(&mut self, kind: PaneKind, width: f32) {
        self.0.insert(kind, width);
    }

    pub(crate) fn remove(&mut self, kind: PaneKind) {
        self.0.remove(&kind);
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

pub(crate) fn valid_pane_width(width: f32) -> bool {
    width.is_finite() && (PANE_WIDTH_MIN..=PANE_WIDTH_MAX).contains(&width)
}

/// The display range a pane may take at this available width: half the available width, capped
/// at 520, with 220 as the floor only when that half can afford it.
pub(crate) fn pane_width_limits(available_width: f32) -> (f32, f32) {
    let half = if available_width.is_finite() { (available_width * 0.5).max(0.0) } else { PANE_WIDTH_MAX };
    let max = half.min(PANE_WIDTH_MAX);
    (PANE_WIDTH_MIN.min(max), max)
}

pub(crate) fn visible_pane_width(width: f32, available_width: f32) -> f32 {
    let (min, max) = pane_width_limits(available_width);
    width.clamp(min, max)
}

impl Serialize for PaneWidths {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (kind, width) in &self.0 {
            map.serialize_entry(kind.key(), width)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for PaneWidths {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Json::deserialize(deserializer)?;
        let mut out = PaneWidths::default();
        let Some(map) = value.as_object() else {
            return Ok(out);
        };
        for (key, raw) in map {
            let Some(kind) = PaneKind::from_key(key) else { continue };
            let Some(width) = raw.as_f64().map(|v| v as f32) else { continue };
            if valid_pane_width(width) {
                out.0.insert(kind, width);
            }
        }
        Ok(out)
    }
}

/// Stable dialog families whose last position is remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DialogKind {
    Find,
    GoTo,
    FormatCells,
    Sort,
    SaveCopy,
}

impl DialogKind {
    pub const fn key(self) -> &'static str {
        match self {
            DialogKind::Find => "find",
            DialogKind::GoTo => "goTo",
            DialogKind::FormatCells => "formatCells",
            DialogKind::Sort => "sort",
            DialogKind::SaveCopy => "saveCopy",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "find" => Some(DialogKind::Find),
            "goTo" => Some(DialogKind::GoTo),
            "formatCells" => Some(DialogKind::FormatCells),
            "sort" => Some(DialogKind::Sort),
            "saveCopy" => Some(DialogKind::SaveCopy),
            _ => None,
        }
    }
}

/// A dialog's outer top-left corner in logical points, relative to the viewport content origin.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct LogicalPoint {
    pub x: f32,
    pub y: f32,
}

/// Stored dialog offsets only; an absent dialog keeps its existing default placement.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DialogPositions(BTreeMap<DialogKind, LogicalPoint>);

impl DialogPositions {
    pub(crate) fn get(&self, kind: DialogKind) -> Option<LogicalPoint> {
        self.0.get(&kind).copied()
    }

    pub(crate) fn insert(&mut self, kind: DialogKind, point: LogicalPoint) {
        self.0.insert(kind, point);
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

fn valid_dialog_offset(x: f32, y: f32) -> bool {
    x.is_finite() && y.is_finite() && x.abs() <= DIALOG_POSITION_LIMIT && y.abs() <= DIALOG_POSITION_LIMIT
}

pub(crate) fn relative_dialog_point(content_origin: egui::Pos2, top_left: egui::Pos2) -> Option<LogicalPoint> {
    let x = top_left.x - content_origin.x;
    let y = top_left.y - content_origin.y;
    valid_dialog_offset(x, y).then_some(LogicalPoint { x, y })
}

/// Restores the stored offset from the viewport content origin, then clamps the whole dialog
/// inside `safe`. `safe` already carries the caller's margins and title-bar clearance: it is only
/// the clamping box, never added to the stored offset.
pub(crate) fn visible_dialog_top_left(point: LogicalPoint, content_origin: egui::Pos2, safe: egui::Rect, dialog_size: egui::Vec2) -> egui::Pos2 {
    let origin_x = if content_origin.x.is_finite() { content_origin.x } else { 0.0 };
    let origin_y = if content_origin.y.is_finite() { content_origin.y } else { 0.0 };
    let left = if safe.min.x.is_finite() { safe.min.x } else { origin_x };
    let right = if safe.max.x.is_finite() { safe.max.x } else { left }.max(left);
    let top = if safe.min.y.is_finite() { safe.min.y } else { origin_y };
    let bottom = if safe.max.y.is_finite() { safe.max.y } else { top }.max(top);
    let width = if dialog_size.x.is_finite() { dialog_size.x.max(0.0) } else { 0.0 };
    let height = if dialog_size.y.is_finite() { dialog_size.y.max(0.0) } else { 0.0 };
    let raw_x = if point.x.is_finite() { origin_x + point.x } else { left };
    let raw_y = if point.y.is_finite() { origin_y + point.y } else { top };
    egui::pos2(raw_x.clamp(left, (right - width).max(left)), raw_y.clamp(top, (bottom - height).max(top)))
}

impl Serialize for DialogPositions {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (kind, point) in &self.0 {
            map.serialize_entry(kind.key(), point)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for DialogPositions {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Json::deserialize(deserializer)?;
        let mut out = DialogPositions::default();
        let Some(map) = value.as_object() else {
            return Ok(out);
        };
        for (key, raw) in map {
            let Some(kind) = DialogKind::from_key(key) else { continue };
            let Some(at) = raw.as_object() else { continue };
            let Some(x) = at.get("x").and_then(Json::as_f64).map(|v| v as f32) else { continue };
            let Some(y) = at.get("y").and_then(Json::as_f64).map(|v| v as f32) else { continue };
            if !valid_dialog_offset(x, y) {
                continue;
            }
            if out.0.len() >= MAX_DIALOG_POSITIONS {
                break;
            }
            out.0.insert(kind, LogicalPoint { x, y });
        }
        Ok(out)
    }
}
