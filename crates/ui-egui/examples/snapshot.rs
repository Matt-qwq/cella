//! Renders the whole Cella window offscreen (wgpu, no window) to a PNG.
//!
//! `cargo run --release -p cella-ui-egui --example snapshot -- [--sample sales] [--in file.xlsx]
//!  [--size 1440x900] [--scale 2] [--fonts] [--cmd 'id={json}']... [--tab Insert] [--dark] [--high-contrast] [--language en|es|zh|ja|ko|ru|pt|de|cs|fr|tr]
//!  [--dialog 'name={json}'] [--hf-edit header|footer] [--pane formatChart] [--chart <id>|last]
//!  [--drag se=120x60] [--format chart|axisX|axisY|seriesN] [--expand 'Axis Options'] out.png
//!
//! `--drag` leaves a chart resize in progress (the handle pressed and moved, not released), so a
//! snapshot can show what a drag looks like.

use cella_engine::Session;
use cella_ui_egui::SheetApp;
use serde_json::json;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut sample = None;
    let mut input = None;
    let mut size = (1440.0f32, 900.0f32);
    let mut scale = 2.0f32;
    let mut cmds: Vec<String> = vec![];
    let mut tab = None;
    let mut dark = false;
    let mut keytips = String::new();
    let mut high_contrast = false;
    let mut pane: Option<String> = None;
    let mut chart: Option<u32> = None;
    let mut chart_last = false;
    let mut format: Option<String> = None;
    let mut expand: Vec<String> = vec![];
    let mut drag: Option<String> = None;
    let mut dialog: Option<String> = None;
    let mut language: Option<String> = None;
    let mut hf_edit: Option<String> = None;
    let mut sheet_group: Option<String> = None;
    let mut script: Option<String> = None;
    let mut filter_menu: Option<(usize, u32)> = None;
    let mut filter_tab: Option<u8> = None;
    let mut backstage = false;
    // A named File page (`--page options`), for the screenshots of a pane the sheet hides.
    let mut backstage_page: Option<String> = None;
    let mut right_click: Option<(f32, f32)> = None;
    let mut click: Option<(f32, f32)> = None;
    let mut hover: Option<(f32, f32)> = None;
    let mut click_labels: Vec<String> = vec![];
    // The busy card a save or an open puts over the sheet, held still for a look at it: the work it
    // stands for would block the frame this render happens on.
    let mut saving: Option<(String, String)> = None;
    let mut saved_ms: Option<f64> = None;
    let mut saved_fraction: Option<f32> = None;
    // A toast the app would show a moment after a command finished, held for the same reason.
    let mut toast_text: Option<String> = None;
    let mut hover_label: Option<String> = None;
    let mut dump_labels = false;
    let mut fake_link: Option<String> = None;
    let mut wait_fonts = false;
    let mut lcd_strength: Option<f32> = None;
    // The Options ▸ Editing text weight (0–100), so a render can show any stop of the slider.
    let mut text_weight: Option<f32> = None;
    let mut subpixel = true;
    let mut out = "snapshot.png".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sample" => {
                i += 1;
                sample = args.get(i).cloned();
            }
            "--in" => {
                i += 1;
                input = args.get(i).cloned();
            }
            "--size" => {
                i += 1;
                if let Some((w, h)) = args.get(i).and_then(|s| s.split_once('x')) {
                    size = (w.parse().unwrap_or(1440.0), h.parse().unwrap_or(900.0));
                }
            }
            "--fonts" => wait_fonts = true,
            // A/B: the same sheet with epaint's own grayscale glyph atlas.
            "--no-subpixel" => subpixel = false,
            "--scale" => {
                i += 1;
                scale = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(2.0);
            }
            "--cmd" => {
                i += 1;
                if let Some(c) = args.get(i) {
                    cmds.push(c.clone());
                }
            }
            "--tab" => {
                i += 1;
                tab = args.get(i).cloned();
            }
            "--dark" => dark = true,
            "--keytips" => {
                i += 1;
                keytips = args.get(i).cloned().unwrap_or_default();
            }
            "--weight" => {
                i += 1;
                text_weight = args.get(i).and_then(|s| s.parse().ok());
            }
            "--lcd-strength" => {
                i += 1;
                lcd_strength = args.get(i).and_then(|s| s.parse().ok());
            }
            "--high-contrast" => high_contrast = true,
            "--pane" => {
                i += 1;
                pane = args.get(i).cloned();
            }
            "--chart" => {
                i += 1;
                match args.get(i).map(String::as_str) {
                    Some("last") => chart_last = true,
                    other => chart = other.and_then(|s| s.parse().ok()),
                }
            }
            "--drag" => {
                i += 1;
                drag = args.get(i).cloned();
            }
            "--format" => {
                i += 1;
                format = args.get(i).cloned();
            }
            "--expand" => {
                i += 1;
                if let Some(t) = args.get(i) {
                    expand.push(t.clone());
                }
            }
            "--dialog" => {
                i += 1;
                dialog = args.get(i).cloned();
            }
            // A JSONL file of {"command", "params"}: the reliable way to drive a render on Windows,
            // where a shell will not pass JSON through --cmd unchanged.
            // `--filter-menu 0,0` opens the filter dropdown of that column's header, so a menu
            // layout can be looked at the way the grid draws it.
            "--filter-menu" => {
                filter_menu = args.get(i + 1).and_then(|v| v.split_once(',')).and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)));
                i += 1;
            }
            "--backstage" => {
                backstage = true;
            }
            "--page" => {
                i += 1;
                backstage_page = args.get(i).cloned();
            }
            "--filter-tab" => {
                filter_tab = args.get(i + 1).and_then(|v| v.parse().ok());
                i += 1;
            }
            "--script" => {
                i += 1;
                script = args.get(i).cloned();
            }
            // A group of sheet tabs selected together (Ctrl-click), for the batch-action screenshots.
            // A right-click at a screen point, driven through the harness so the cell menu opens
            // from the same code a person's click runs.
            "--right-click" => {
                i += 1;
                if let Some((x, y)) = args.get(i).and_then(|s| s.split_once(',')) {
                    right_click = x.parse().ok().zip(y.parse().ok());
                }
            }
            // An external link on the active sheet, the state a workbook with one arrives in: the
            // Edit Links dialog has something to list.
            // A primary click at a screen point, so a dropdown or a menu can be looked at open.
            "--click" => {
                click = args.get(i + 1).and_then(|s| s.split_once(',')).and_then(|(x, y)| x.parse().ok().zip(y.parse().ok()));
                i += 1;
            }
            // Leaves the pointer over a point long enough for a tooltip to appear.
            "--hover" => {
                hover = args.get(i + 1).and_then(|s| s.split_once(',')).and_then(|(x, y)| x.parse().ok().zip(y.parse().ok()));
                i += 1;
            }
            // The same, by accessible name: `--click-label Bold --click-label "Font Color"`. The
            // name is matched on a substring first, then exactly, so "Bold" finds the band button
            // wherever the layout put it.
            "--toast" => {
                toast_text = args.get(i + 1).cloned();
                i += 1;
            }
            // `--saving label|detail|ms|fraction`: how far into the work the held card is, so a run
            // of renders can be strung together into the motion the card really has. A fraction
            // draws the track as a filled bar, which is what a save reports now.
            "--saving" => {
                let spec = args.get(i + 1).cloned().unwrap_or_default();
                let mut parts = spec.splitn(4, '|');
                let label = parts.next().unwrap_or("").to_string();
                let detail = parts.next().unwrap_or("").to_string();
                saved_ms = parts.next().and_then(|m| m.parse::<f64>().ok());
                saved_fraction = parts.next().and_then(|f| f.parse::<f32>().ok());
                saving = Some((label, detail));
                i += 1;
            }
            "--click-label" => {
                if let Some(l) = args.get(i + 1) {
                    click_labels.push(l.clone());
                }
                i += 1;
            }
            "--dump-labels" => dump_labels = true,
            "--hover-label" => {
                hover_label = args.get(i + 1).cloned();
                i += 1;
            }
            "--fake-link" => {
                i += 1;
                fake_link = args.get(i).cloned();
            }
            "--sheet-group" => {
                i += 1;
                sheet_group = args.get(i).cloned();
            }
            "--hf-edit" => {
                i += 1;
                hf_edit = args.get(i).cloned();
            }
            "--language" => {
                i += 1;
                language = args.get(i).cloned();
            }
            other => out = other.to_string(),
        }
        i += 1;
    }
    let mut session = Session::new();
    if let Some(p) = &input {
        session.execute("file.open", json!({"path": p})).expect("open");
    } else if let Some(s) = &sample {
        session.execute("file.new", json!({"sample": s})).expect("sample");
    } else {
        session.new_workbook();
    }
    for c in &cmds {
        let (id, p) = c.split_once('=').map(|(a, b)| (a.to_string(), serde_json::from_str(b).unwrap_or(json!({})))).unwrap_or((c.clone(), json!({})));
        if let Err(e) = session.execute(&id, p) {
            eprintln!("{id}: {e}");
        }
    }
    if let Some(path) = &script {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                    let v: serde_json::Value = match serde_json::from_str(line) {
                        Ok(v) => v,
                        Err(e) => {
                            eprintln!("script: {e}: {line}");
                            continue;
                        }
                    };
                    let id = v.get("command").and_then(|c| c.as_str()).unwrap_or_default().to_string();
                    let params = v.get("params").cloned().unwrap_or_else(|| json!({}));
                    if let Err(e) = session.execute(&id, params) {
                        eprintln!("{id}: {e}");
                    }
                }
            }
            Err(e) => eprintln!("script {path}: {e}"),
        }
    }
    // `--fonts` waits for the installed-font scan, so workbook fonts (宋体, Cambria, …) are bound
    // before the first frame instead of the snapshot falling back to a generic face.
    if wait_fonts {
        cella_ui_egui::fonts::catalog();
        if let Some(v) = lcd_strength {
            cella_ui_egui::lcd::set_strength(v);
        }
    }
    // The desktop shell sets the font context up before the first frame. Without it the grid paints
    // with egui's built-in fonts and every non-Latin script shows as boxes (`--fonts` only waits for
    // the catalog to finish scanning; it does not install the faces). The app's own `logic` does it
    // one frame later, after that first, misleading picture.
    let language = language.as_deref().and_then(cella_ui_egui::i18n::Language::parse);
    let mut harness =
        egui_kittest::Harness::builder().with_size(egui::vec2(size.0, size.1)).with_pixels_per_point(scale).with_max_steps(12).wgpu().build_ui_state(
            move |ui, app: &mut SheetApp| {
                if let Some(tab) = filter_tab {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(("filter_tab", 0u32)), tab));
                }
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            {
                let mut app = SheetApp::new(session, Default::default());
                if let Some(text) = toast_text.clone() {
                    app.toast = Some((text, cella_ui_egui::now_ms()));
                }
                if let Some((label, detail)) = saving.clone() {
                    // Backdated so the card's live count reads as a save in progress, not one that just began.
                    app.busy = Some(cella_ui_egui::Busy {
                        label,
                        fraction: saved_fraction,
                        started: cella_ui_egui::now_ms() - saved_ms.unwrap_or(1300.0),
                        detail,
                        modal: true,
                    });
                }
                app.ui.dark = dark;
                app.ui.high_contrast = high_contrast;
                app.ui.subpixel_text = subpixel;
                if let Some(w) = text_weight {
                    app.ui.text_weight = w;
                }
                if let Some(l) = language {
                    app.ui.language = l;
                }
                if let Some(t) = tab {
                    app.ui.ribbon_tab = t;
                }
                app.grid.pane = pane;
                if backstage {
                    app.open_backstage(cella_ui_egui::backstage::Page::Home);
                }
                if let Some(page) = backstage_page.as_deref().and_then(cella_ui_egui::backstage::Page::parse) {
                    app.open_backstage(page);
                }
                if let Some((col, row)) = filter_menu {
                    app.grid.filter_menu = Some((u32::try_from(col).unwrap_or(0), row, egui::pos2(260.0, 120.0)));
                }
                if let Some(g) = &sheet_group {
                    app.grid.sheet_group = g.split(',').filter_map(|n| n.trim().parse::<usize>().ok()).collect();
                    if let Some(first) = app.grid.sheet_group.first() {
                        app.ui.ribbon_tab = "Home".to_string();
                        let _ = first;
                    }
                }
                app.selected_chart = chart;
                if let Some(f) = &format {
                    app.format_selection = cella_ui_egui::chart_format::Selection::parse(f);
                }
                if let Some(d) = &dialog {
                    let (name, p) =
                        d.split_once('=').map(|(a, b)| (a, serde_json::from_str(b).unwrap_or(json!({})))).unwrap_or((d.as_str(), json!({})));
                    app.open_dialog(name, p);
                }
                // Page Layout view: edit the first page's centre header (or footer) section.
                let active = app.session.active().and_then(|d| d.wb.active().cloned().map(|s| (d.wb.active_sheet, s)));
                if let (Some(part), Some((si, sh))) = (&hf_edit, active) {
                    let zone = cella_engine::paper::HfZone { footer: part == "footer", section: 1 };
                    cella_ui_egui::paper_view::begin(&mut app, si, &sh, (0, 0), zone);
                }
                app
            },
        );
    // `--keytips` arms the ribbon's key hints the way a tap of Alt does, so the badges can be
    // looked at without a window.
    if !keytips.is_empty() {
        harness.input_mut().events.extend([
            egui::Event::Key { key: egui::Key::AltLeft, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::ALT },
            egui::Event::Key { key: egui::Key::AltLeft, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE },
        ]);
        harness.run_steps(2);
        for c in keytips.chars().filter(|c| c.is_ascii_alphabetic()) {
            let key = egui::Key::from_name(&c.to_ascii_uppercase().to_string()).unwrap_or(egui::Key::A);
            harness.input_mut().events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            harness.input_mut().events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            harness.run_steps(2);
        }
    }
    if let Some(target) = &fake_link {
        use cella_engine::model::preserved::{Preserved, PreservedPart, PreservedRel};
        let xml = concat!(
            "<externalLink><externalBook r:id=\"rId1\"><sheetNames><sheetName val=\"Sheet1\"/></sheetNames>",
            "<sheetDataSet><sheetData sheetId=\"0\"><row r=\"1\"><cell r=\"A1\"><v>10</v></cell></row></sheetData></sheetDataSet>",
            "</externalBook></externalLink>"
        );
        let part = PreservedPart {
            name: "xl/externalLinks/externalLink1.xml".into(),
            content_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml".into(),
            data: std::sync::Arc::from(xml.as_bytes()),
            rels: vec![PreservedRel {
                id: "rId1".into(),
                rel_type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLinkPath".into(),
                target: target.clone(),
                external: true,
            }],
        };
        let preserved = Preserved { parts: vec![part], ..Default::default() };
        if let Ok(doc) = harness.state_mut().session.doc_mut() {
            let wb = std::sync::Arc::make_mut(&mut doc.wb);
            wb.preserved = Some(std::sync::Arc::new(preserved));
            eprintln!("fake link {:?} installed; preserved now {}", target, wb.preserved.is_some());
        }
        harness.run_steps(2);
    }
    SheetApp::setup_context_for_language(&harness.ctx, dark, language.unwrap_or_default());
    harness.run_steps(8);
    if chart_last {
        harness.state_mut().selected_chart =
            harness.state().session.active().and_then(|d| d.wb.active()).and_then(|sh| sh.charts.iter().map(|c| c.id).max());
        harness.run_steps(2);
    }
    if let Some(spec) = drag {
        resize_drag(&mut harness, &spec);
    }
    // Open named collapsing sections (the Format pane's "Axis Options", "Data Labels"…).
    for title in expand {
        use egui_kittest::kittest::Queryable as _;
        let found = harness.query_by_label_contains(&title).or_else(|| harness.query_by_label(&title));
        if let Some(node) = found {
            node.click();
            harness.run_steps(2);
        } else {
            eprintln!("{title:?}: no such section");
        }
    }
    if let Some((x, y)) = right_click {
        let pos = egui::pos2(x, y);
        for button in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed: button,
                modifiers: Default::default(),
            });
            harness.run_steps(2);
        }
    }
    let dump_tree = |harness: &egui_kittest::Harness<'static, SheetApp>| {
        use egui_kittest::kittest::NodeT as _;
        // Every named control with its role and rect, so `--click-label` has something to aim at.
        for node in harness.root().children_recursive() {
            let n = node.accesskit_node();
            if let Some(label) = n.label() {
                // The raw box is in physical pixels; `node.rect()` panics on a node without one.
                eprintln!("{:?} | {} | {:?}", n.role(), label, n.bounding_box());
            }
        }
    };
    if dump_labels {
        dump_tree(&harness);
    }
    {
        use egui_kittest::kittest::Queryable as _;
        for label in &click_labels {
            // Exact first, then a substring; the first match wins, so a split button's main half
            // (which comes before its caret half) is the one that gets clicked. A trailing `#2`
            // picks the second match instead (the caret half of a split button, usually).
            let (text, nth) = match label.rsplit_once('#') {
                Some((t, n)) if n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty() => (t, n.parse::<usize>().unwrap_or(1)),
                _ => (label.as_str(), 1),
            };
            let found = harness.query_all_by_label(text).chain(harness.query_all_by_label_contains(text)).nth(nth - 1);
            match found {
                Some(node) => {
                    node.click();
                    harness.run_steps(3);
                }
                None => eprintln!("{label:?}: no such control"),
            }
        }
        if let Some(label) = &hover_label {
            let found = harness.query_all_by_label(label).next().or_else(|| harness.query_all_by_label_contains(label).next());
            match found {
                Some(node) => {
                    node.hover();
                    harness.run_steps(60);
                }
                None => eprintln!("{label:?}: no such control"),
            }
        }
    }
    if let Some((x, y)) = click {
        let pos = egui::pos2(x, y);
        harness.input_mut().events.push(egui::Event::PointerMoved(pos));
        harness.run_steps(2);
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            harness.run_steps(2);
        }
    }
    if let Some((x, y)) = hover {
        harness.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(x, y)));
        // Long enough for the tooltip delay (the harness advances a frame's worth of time per step).
        harness.run_steps(60);
    }
    if dump_labels {
        // Again, with whatever the clicks and the hover opened.
        harness.run_steps(1);
        dump_tree(&harness);
    }
    let img = harness.render().expect("render");
    img.save(&out).expect("save png");
    let lcd = harness.state().lcd.stats();
    eprintln!(
        "wrote {out} ({}x{}) -- subpixel text: {}, atlas {} KiB ({} texels, {} inked), {} patches, {} glyphs rasterized, {} quads this frame, {} fallbacks",
        img.width(),
        img.height(),
        if harness.state().ui.subpixel_text { "on" } else { "off" },
        lcd.bytes / 1024,
        lcd.texels,
        lcd.used,
        lcd.patches,
        lcd.rasterized,
        lcd.drawn,
        lcd.fallbacks
    );
}

/// Presses a selected chart's resize handle and moves the pointer, leaving the drag in progress:
/// `se=120x60`, `nw=-40x-20`, `e=60x0`.
fn resize_drag(harness: &mut egui_kittest::Harness<'static, SheetApp>, spec: &str) {
    use cella_ui_egui::chartview::{Handle, handle_centres};
    let (which, by) = spec.split_once('=').unwrap_or((spec, "120x60"));
    let (dx, dy) = by.split_once('x').and_then(|(a, b)| a.trim().parse::<f32>().ok().zip(b.trim().parse::<f32>().ok())).unwrap_or((120.0, 60.0));
    let handle = match which.trim().to_ascii_lowercase().as_str() {
        "nw" => Handle::Nw,
        "n" => Handle::N,
        "ne" => Handle::Ne,
        "e" => Handle::E,
        "s" => Handle::S,
        "sw" => Handle::Sw,
        "w" => Handle::W,
        _ => Handle::Se,
    };
    let start = {
        let app = harness.state();
        let Some(sh) = app.session.active().and_then(|d| d.wb.active()) else { return };
        let Some(rect) = app.grid.rect else { return };
        let Some(id) = app.selected_chart else { return };
        let Some(ch) = sh.charts.iter().find(|c| c.id == id) else { return };
        let geo = cella_ui_egui::grid::Geo::new(sh, rect, app.view().scroll);
        let a = &ch.anchor;
        let min = egui::pos2(geo.x(sh, a.cell.col) + a.dx * geo.z, geo.y(sh, a.cell.row) + a.dy * geo.z);
        let r = egui::Rect::from_min_size(min, egui::vec2(a.width.max(1.0), a.height.max(1.0)) * geo.z);
        let centres = handle_centres(r);
        centres[match handle {
            Handle::Nw => 0,
            Handle::N => 1,
            Handle::Ne => 2,
            Handle::E => 3,
            Handle::Se => 4,
            Handle::S => 5,
            Handle::Sw => 6,
            Handle::W => 7,
        }]
    };
    harness.input_mut().events.push(egui::Event::PointerMoved(start));
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    harness.input_mut().events.push(egui::Event::PointerMoved(start + egui::vec2(dx, dy)));
    harness.run_steps(3);
}
