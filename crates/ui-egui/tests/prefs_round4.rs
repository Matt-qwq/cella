//! Round 4 persisted UI preferences: JSON contract tests plus reset and display-clamp checks.
//! Missing, malformed and untrusted values fall back without dropping valid siblings or existing
//! preferences; display clamping never rewrites stored values; the three resets stay independent.

use cella_ui_egui::{DialogKind, LogicalPoint, PaneKind, StatusItem, UiState};
use serde_json::{Map, Value, json};

fn load(value: Value) -> UiState {
    serde_json::from_value(value).expect("a ui.json preference document must load")
}

fn save(ui: &UiState) -> Value {
    serde_json::to_value(ui).expect("UiState must serialize")
}

fn group<'a>(saved: &'a Value, name: &str) -> &'a Map<String, Value> {
    saved.get(name).and_then(Value::as_object).unwrap_or_else(|| panic!("missing `{name}` object in {saved}"))
}

fn number(map: &Map<String, Value>, key: &str) -> f64 {
    map.get(key).and_then(Value::as_f64).unwrap_or_else(|| panic!("`{key}` must be a finite number in {map:?}"))
}

fn assert_numbers(map: &Map<String, Value>, expected: &[(&str, f64)]) {
    assert_eq!(map.len(), expected.len(), "unexpected entries in {map:?}");
    for (key, want) in expected {
        let got = number(map, key);
        assert!((got - want).abs() < 1e-6, "`{key}` is {got}, expected {want}");
    }
}

fn point(map: &Map<String, Value>, kind: &str) -> (f64, f64) {
    let at = map.get(kind).and_then(Value::as_object).unwrap_or_else(|| panic!("missing `{kind}` position in {map:?}"));
    (number(at, "x"), number(at, "y"))
}

fn status_defaults() -> Value {
    json!({
        "sum": true,
        "average": true,
        "count": true,
        "numericalCount": false,
        "min": false,
        "max": false,
        "viewSwitch": true,
        "zoom": true,
        "accessibility": true,
        "numberFormat": "thousand"
    })
}

fn old_preferences() -> Value {
    json!({
        "dark": true,
        "systemTheme": true,
        "highContrast": true,
        "ribbonTab": "Data",
        "ribbonCollapsed": true,
        "formulaBarExpanded": true,
        "statusBar": false,
        "autocomplete": false,
        "autosave": true,
        "reduceMotion": true,
        "softText": true,
        "textWeight": 75.0,
        "subpixelText": false,
        "lcdStrength": 0.5,
        "recent": ["/tmp/round4-synthetic.xlsx"],
        "language": "zh",
        "interfaceScale": 150
    })
}

#[test]
fn default_preferences_publish_all_three_groups_and_create_no_geometry() {
    let saved = save(&UiState::default());
    assert_eq!(group(&saved, "statusBarItems"), status_defaults().as_object().expect("object"));
    assert!(group(&saved, "paneWidths").is_empty(), "defaults must not store pane widths: {saved}");
    assert!(group(&saved, "dialogPositions").is_empty(), "defaults must not store dialog positions: {saved}");
}

#[test]
fn status_bar_items_round_trip_all_preferences() {
    let items = json!({
        "sum": false,
        "average": false,
        "count": false,
        "numericalCount": true,
        "min": true,
        "max": true,
        "viewSwitch": false,
        "zoom": false,
        "accessibility": false,
        "numberFormat": "chineseUnits"
    });
    let saved = save(&load(json!({"dark": true, "statusBarItems": items})));
    assert_eq!(group(&saved, "statusBarItems"), items.as_object().expect("object"));
    assert_eq!(saved["dark"], json!(true), "old preferences survive the new group");
}

#[test]
fn pane_widths_round_trip_every_family_independently() {
    let saved = save(&load(json!({
        "paneWidths": {
            "comments": 420.5,
            "watch": 220.0,
            "selection": 520.0,
            "formatChart": 333.25,
            "queries": 301.5,
            "pivotFields": 280.0
        }
    })));
    assert_numbers(
        group(&saved, "paneWidths"),
        &[("comments", 420.5), ("watch", 220.0), ("selection", 520.0), ("formatChart", 333.25), ("queries", 301.5), ("pivotFields", 280.0)],
    );
}

#[test]
fn dialog_positions_round_trip_confirmed_dialog_types() {
    let saved = save(&load(json!({
        "dialogPositions": {
            "find": {"x": 420.25, "y": 180.5},
            "goTo": {"x": 10.0, "y": 20.0},
            "formatCells": {"x": 300.0, "y": 160.0},
            "sort": {"x": 120.5, "y": 90.75},
            "saveCopy": {"x": 250.0, "y": 140.0}
        }
    })));
    let positions = group(&saved, "dialogPositions");
    assert_eq!(positions.len(), 5, "unexpected dialog entries: {positions:?}");
    assert_eq!(point(positions, "find"), (420.25, 180.5));
    assert_eq!(point(positions, "goTo"), (10.0, 20.0));
    assert_eq!(point(positions, "formatCells"), (300.0, 160.0));
    assert_eq!(point(positions, "sort"), (120.5, 90.75));
    assert_eq!(point(positions, "saveCopy"), (250.0, 140.0));
}

#[test]
fn missing_or_malformed_new_groups_keep_all_old_preferences_and_defaults() {
    let old = old_preferences();
    let mut bad_groups = old.clone();
    bad_groups["statusBarItems"] = json!("not an object");
    bad_groups["paneWidths"] = json!([300.0]);
    bad_groups["dialogPositions"] = json!(7);
    for (label, input) in [("old file", old), ("malformed groups", bad_groups)] {
        let saved = save(&load(input.clone()));
        for (key, want) in input.as_object().expect("object") {
            if matches!(key.as_str(), "statusBarItems" | "paneWidths" | "dialogPositions") {
                continue;
            }
            assert_eq!(saved.get(key), Some(want), "{label}: old preference `{key}` changed: {saved}");
        }
        assert_eq!(group(&saved, "statusBarItems"), status_defaults().as_object().expect("object"), "{label}");
        assert!(group(&saved, "paneWidths").is_empty(), "{label}: no geometry may be invented: {saved}");
        assert!(group(&saved, "dialogPositions").is_empty(), "{label}: no geometry may be invented: {saved}");
    }
}

#[test]
fn a_bad_subfield_does_not_drop_its_siblings_or_other_groups() {
    let saved = save(&load(json!({
        "dark": true,
        "language": "zh",
        "statusBarItems": {
            "sum": false,
            "average": "true",
            "count": null,
            "zoom": false,
            "mysteryItem": false
        },
        "paneWidths": {
            "comments": 420.0,
            "watch": 999.0,
            "selection": "300",
            "formatChart": 520.0,
            "queries": 219.99,
            "mysteryPane": 300.0
        },
        "dialogPositions": {
            "find": {"x": 100.0, "y": 80.0},
            "sort": {"x": 1e30, "y": 10.0},
            "goTo": {"x": 10.0},
            "formatCells": {"x": "left", "y": 20.0},
            "notADialog": {"x": 1.0, "y": 2.0}
        }
    })));
    let mut expected_items = status_defaults();
    expected_items["sum"] = json!(false);
    expected_items["zoom"] = json!(false);
    let items = group(&saved, "statusBarItems");
    assert_eq!(items, expected_items.as_object().expect("object"), "bad booleans must fall back alone");
    assert!(!items.contains_key("mysteryItem"), "unknown item was stored: {items:?}");
    assert_eq!(saved["dark"], json!(true), "old preference was lost");
    assert_eq!(saved["language"], json!("zh"), "old preference was lost");
    assert_numbers(group(&saved, "paneWidths"), &[("comments", 420.0), ("formatChart", 520.0)]);
    let positions = group(&saved, "dialogPositions");
    assert_eq!(positions.len(), 1, "only `find` is valid here: {positions:?}");
    assert_eq!(point(positions, "find"), (100.0, 80.0));
}

#[test]
fn out_of_range_geometry_entries_are_dropped_not_clamped() {
    let saved = save(&load(json!({
        "paneWidths": {
            "comments": 220.0,
            "watch": 520.0,
            "selection": 219.5,
            "formatChart": 520.5,
            "queries": null,
            "pivotFields": "280"
        },
        "dialogPositions": {
            "find": {"x": -16384.0, "y": 16384.0},
            "goTo": {"x": 16384.5, "y": 0.0},
            "sort": {"x": -16384.5, "y": 0.0},
            "formatCells": {"x": 10.0, "y": null}
        }
    })));
    assert_numbers(group(&saved, "paneWidths"), &[("comments", 220.0), ("watch", 520.0)]);
    let positions = group(&saved, "dialogPositions");
    assert_eq!(positions.len(), 1, "out-of-range positions must be dropped: {positions:?}");
    assert_eq!(point(positions, "find"), (-16384.0, 16384.0));
}

#[test]
fn untrusted_keys_are_ignored_and_valid_entries_survive() {
    let saved = save(&load(json!({
        "paneWidths": {
            "comments": 320.0,
            "Comments": 400.0,
            "comments\n": 400.0,
            "../comments": 400.0,
            "pivot_fields": 400.0
        },
        "dialogPositions": {
            "find": {"x": 10.0, "y": 20.0},
            "Find": {"x": 3.0, "y": 4.0},
            "format_cells": {"x": 3.0, "y": 4.0},
            "../../find": {"x": 3.0, "y": 4.0},
            "find ": {"x": 3.0, "y": 4.0}
        },
        "statusBarItems": {
            "sum": false,
            "Sum": true,
            "sum ": true,
            "bogus": false
        }
    })));
    assert_numbers(group(&saved, "paneWidths"), &[("comments", 320.0)]);
    let positions = group(&saved, "dialogPositions");
    assert_eq!(positions.len(), 1, "only the confirmed stable key `find` may stay: {positions:?}");
    assert_eq!(point(positions, "find"), (10.0, 20.0));
    let mut expected_items = status_defaults();
    expected_items["sum"] = json!(false);
    let items = group(&saved, "statusBarItems");
    assert_eq!(items, expected_items.as_object().expect("object"), "unknown keys must not alter items");
    assert_eq!(items.len(), 10, "serialized status items stay the fixed ten-key object: {items:?}");
}

#[test]
fn loading_a_saved_status_bar_false_does_not_rewrite_it() {
    let saved = save(&load(json!({"dark": true, "statusBar": false, "statusBarItems": {"sum": false}})));
    assert_eq!(saved["statusBar"], json!(false), "only an explicit reset changes the old visibility flag");
    assert_eq!(saved["dark"], json!(true));
    let items = group(&saved, "statusBarItems");
    assert_eq!(items["sum"], json!(false));
    assert_eq!(items["average"], json!(true), "missing items keep their defaults");
}

#[test]
fn reset_status_bar_items_restores_the_whole_bar_and_nothing_else() {
    let mut ui = load(json!({
        "dark": true,
        "language": "zh",
        "statusBar": false,
        "statusBarItems": {
            "sum": false,
            "viewSwitch": false,
            "zoom": false,
            "accessibility": false
        },
        "paneWidths": {"comments": 420.0},
        "dialogPositions": {"find": {"x": 100.0, "y": 80.0}}
    }));
    assert!(!ui.status_item(StatusItem::Sum));
    assert_eq!(ui.status_stats(), [false, true, true, false, false, false]);
    ui.set_status_item(StatusItem::Accessibility, false);
    assert!(!ui.status_item(StatusItem::Accessibility));

    ui.reset_status_bar_items();
    let saved = save(&ui);
    assert_eq!(saved["statusBar"], json!(true));
    assert_eq!(group(&saved, "statusBarItems"), status_defaults().as_object().expect("object"));
    assert!(ui.status_item(StatusItem::Sum));
    assert!(ui.status_item(StatusItem::Accessibility));
    assert_eq!(ui.status_stats(), [true, true, true, false, false, false]);
    assert_numbers(group(&saved, "paneWidths"), &[("comments", 420.0)]);
    assert_eq!(point(group(&saved, "dialogPositions"), "find"), (100.0, 80.0));
    assert_eq!(saved["dark"], json!(true));
    assert_eq!(saved["language"], json!("zh"));
}

#[test]
fn reset_pane_widths_clears_only_pane_widths() {
    let mut ui = load(json!({
        "statusBar": false,
        "statusBarItems": {"sum": false},
        "paneWidths": {"comments": 420.0, "watch": 380.0},
        "dialogPositions": {"find": {"x": 100.0, "y": 80.0}}
    }));
    assert_eq!(ui.pane_width(PaneKind::Comments), 420.0);
    assert_eq!(ui.visible_pane_width(PaneKind::Comments, 640.0), 320.0);
    assert_eq!(ui.pane_width(PaneKind::Comments), 420.0, "display clamping must not rewrite the stored width");
    assert_eq!(ui.pane_width(PaneKind::PivotFields), 280.0);
    ui.remember_pane_width(PaneKind::Queries, 999.0);
    assert_eq!(ui.pane_width(PaneKind::Queries), 300.0, "out-of-range drag result is ignored");
    ui.remember_pane_width(PaneKind::Queries, 350.0);
    assert_eq!(ui.pane_width(PaneKind::Queries), 350.0);

    ui.reset_pane_width(PaneKind::Comments);
    let saved = save(&ui);
    assert_numbers(group(&saved, "paneWidths"), &[("watch", 380.0), ("queries", 350.0)]);
    assert_eq!(ui.pane_width(PaneKind::Comments), 300.0);
    assert_eq!(ui.pane_width(PaneKind::Watch), 380.0);

    ui.reset_pane_widths();
    let saved = save(&ui);
    assert!(group(&saved, "paneWidths").is_empty(), "all pane widths return to defaults: {saved}");
    assert_eq!(saved["statusBar"], json!(false));
    assert!(!ui.status_item(StatusItem::Sum));
    assert_eq!(point(group(&saved, "dialogPositions"), "find"), (100.0, 80.0));
}

#[test]
fn reset_dialog_positions_clears_only_positions_and_clamping_never_writes_back() {
    let mut ui = load(json!({
        "statusBar": false,
        "statusBarItems": {"zoom": false},
        "paneWidths": {"comments": 420.0},
        "dialogPositions": {
            "find": {"x": 100.0, "y": 60.0},
            "sort": {"x": 700.0, "y": 900.0}
        }
    }));
    let origin = egui::pos2(0.0, 46.0);
    let safe = egui::Rect::from_min_max(egui::pos2(8.0, 54.0), egui::pos2(632.0, 412.0));
    assert_eq!(ui.dialog_position(DialogKind::Find), Some(LogicalPoint { x: 100.0, y: 60.0 }));
    assert_eq!(
        ui.visible_dialog_position(DialogKind::Find, origin, safe, egui::vec2(380.0, 200.0)),
        Some(egui::pos2(100.0, 106.0)),
        "origin plus stored offset, without adding the safe inset again"
    );
    assert_eq!(
        ui.visible_dialog_position(DialogKind::Sort, origin, safe, egui::vec2(380.0, 200.0)),
        Some(egui::pos2(252.0, 212.0)),
        "the whole dialog is clamped inside the safe rect"
    );
    assert_eq!(ui.dialog_position(DialogKind::Sort), Some(LogicalPoint { x: 700.0, y: 900.0 }), "display clamping must not rewrite stored offsets");
    ui.remember_dialog_position(DialogKind::GoTo, origin, egui::pos2(200.0, 150.0));
    assert_eq!(ui.dialog_position(DialogKind::GoTo), Some(LogicalPoint { x: 200.0, y: 104.0 }));

    ui.reset_dialog_positions();
    let saved = save(&ui);
    assert!(group(&saved, "dialogPositions").is_empty(), "all dialog positions return to defaults: {saved}");
    assert_numbers(group(&saved, "paneWidths"), &[("comments", 420.0)]);
    assert_eq!(saved["statusBar"], json!(false));
    assert!(!ui.status_item(StatusItem::Zoom));
}
