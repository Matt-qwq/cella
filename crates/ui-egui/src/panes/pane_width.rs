//! Width memory shared by the right-hand panes.
//!
//! `egui::Panel` remains the owner of the splitter, its pointer drag, cursor and accessibility
//! node. The preference is the source of truth here: the panel's own cached size is only a
//! display cache, so a width changed by the window or a reset is applied before the next draw.

use std::collections::BTreeMap;

use egui::Ui;

use crate::ui_prefs;
use crate::{PaneKind, SheetApp};

/// Pixel rounding and the frame's own margins make sub-point differences noise. A real drag is
/// larger than this, and a width change below it must not re-trigger the one-frame correction.
const WIDTH_EPSILON: f32 = 1.0;

#[derive(Clone, Copy, Default)]
struct WidthMemory {
    /// The outer width the last frame actually showed.
    last_outer: Option<f32>,
    /// The available width before the panel last drew. A window or zoom change is automatic
    /// layout, not a user resize.
    last_available: Option<f32>,
    /// A pointer gesture that began on this pane's splitter.
    dragging: bool,
    drag_start_outer: f32,
    drag_start_available: f32,
}

#[derive(Default)]
struct AccessKitResizeRequest {
    steps: i32,
    set_fraction: Option<f64>,
}

#[derive(Clone, Copy)]
struct PaneWidthObservation {
    available: f32,
    previous_available: Option<f32>,
    previous_outer: Option<f32>,
    outer: f32,
}

fn memory_id(kind: PaneKind) -> egui::Id {
    egui::Id::unique(("cella.pane_width_memory", kind))
}

fn splitter_rect(rect: egui::Rect, grab: f32) -> egui::Rect {
    egui::Rect::from_x_y_ranges(egui::Rangef::point(rect.left()), rect.y_range()).expand2(egui::vec2(grab, 0.0))
}

/// Did an assistive-technology numeric action produce this frame's width? egui's Splitter
/// publishes `Increment`/`Decrement` (one `interact_size` step) and numeric `SetValue`
/// (a fraction of the available width) and applies them inside `Panel`. We match the requested
/// value with the width this pane actually took, and require that neither the window nor this
/// pane's own layout changed. That identifies an active adjustment without needing the panel's
/// private splitter id.
fn accesskit_resize_adjustment(events: &[egui::Event], observed: PaneWidthObservation, limits: (f32, f32), step: f32) -> bool {
    let PaneWidthObservation { available, previous_available, previous_outer, outer } = observed;
    let (min, max) = limits;
    let (Some(previous_available), Some(previous_outer)) = (previous_available, previous_outer) else {
        return false;
    };
    if (available - previous_available).abs() > WIDTH_EPSILON || (outer - previous_outer).abs() <= WIDTH_EPSILON {
        return false;
    }

    let mut targets: BTreeMap<egui::accesskit::NodeId, AccessKitResizeRequest> = BTreeMap::new();
    for event in events {
        let egui::Event::AccessKitActionRequest(request) = event else { continue };
        if request.target_tree != egui::accesskit::TreeId::ROOT {
            continue;
        }
        let target = targets.entry(request.target_node).or_default();
        match request.action {
            egui::accesskit::Action::Increment => target.steps = target.steps.saturating_add(1),
            egui::accesskit::Action::Decrement => target.steps = target.steps.saturating_sub(1),
            egui::accesskit::Action::SetValue => {
                if let Some(egui::accesskit::ActionData::NumericValue(fraction)) = &request.data {
                    target.set_fraction = Some(*fraction);
                }
            }
            _ => {}
        }
    }

    targets.values().any(|request| {
        if request.steps == 0 && request.set_fraction.is_none() {
            return false;
        }
        let base = request.set_fraction.map_or(previous_outer, |fraction| fraction.clamp(0.0, 1.0) as f32 * available);
        let expected = (base + request.steps as f32 * step).clamp(min, max);
        (expected - outer).abs() <= WIDTH_EPSILON
    })
}

/// Draw one right-hand pane with the shared width, splitter, drag and reset behaviour.
///
/// `id_salt` is the stable part of the panel id; the kind keeps the five mutually exclusive task
/// panes and the independent pivot pane from sharing a cached width.
pub(crate) fn pane_panel<R>(
    app: &mut SheetApp,
    ui: &mut Ui,
    kind: PaneKind,
    id_salt: &'static str,
    frame: egui::Frame,
    add_contents: impl FnOnce(&mut SheetApp, &mut Ui) -> R,
) -> R {
    let available = ui.available_width();
    let (min, max) = ui_prefs::pane_width_limits(available);
    let want = app.ui.visible_pane_width(kind, available);
    let id = memory_id(kind);
    let mut memory: WidthMemory = ui.ctx().data_mut(|data| data.get_temp::<WidthMemory>(id)).unwrap_or_default();
    let previous_outer = memory.last_outer;
    let previous_available = memory.last_available;

    // The preference is the source of truth for the width, so the panel is held at `want`
    // with an exact size whenever the pointer is not actively dragging the splitter (or an
    // assistive-technology resize is in flight this frame). Letting the panel fall back to
    // its stored size on alternate frames flip-flops the width between the stored size and
    // `want`: the pane jumps every frame, and neighbouring widgets (the grid's scrollbar
    // track) slide under the pane's left edge on alternate frames and can steal presses
    // meant for pane rows.
    let accesskit_resizing = ui.input(|input| {
        input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::AccessKitActionRequest(request)
                    if matches!(request.action, egui::accesskit::Action::Increment | egui::accesskit::Action::Decrement | egui::accesskit::Action::SetValue)
            )
        })
    });
    let mut panel = egui::Panel::right((id_salt, kind)).resizable(true).frame(frame);
    panel =
        if memory.dragging || accesskit_resizing { panel.default_size(want).size_range(egui::Rangef::new(min, max)) } else { panel.exact_size(want) };

    let shown = panel.show(ui, |ui| {
        // The pane is a column, not a content-sized box. Keep every pane at the width this frame
        // gave it, so a long title, value or reply field cannot ask the resizable panel to grow.
        ui.set_width(ui.available_width());
        add_contents(app, ui)
    });
    let rect = shown.response.rect;
    let width = rect.width();

    let (pressed, press_pos, released, down, double_clicked, pointer_pos) = ui.input(|input| {
        let pointer = &input.pointer;
        (
            pointer.primary_pressed(),
            pointer.press_origin().or_else(|| pointer.interact_pos()),
            pointer.primary_released(),
            pointer.primary_down(),
            pointer.button_double_clicked(egui::PointerButton::Primary),
            pointer.interact_pos().or_else(|| pointer.latest_pos()),
        )
    });
    let grab = ui.style().interaction.resize_grab_radius_side;
    let splitter = splitter_rect(rect, grab);
    let pointer_on_splitter = ui.rect_contains_pointer(splitter);

    // A press just outside the panel (on the neighbouring grid's edge) can fall inside
    // the splitter's grab rect, which straddles the edge. That is not a splitter drag:
    // treating it as one stops the width forcing below and lets the panel jump, after
    // which the grid's scrollbar track can cover the pane's first pixels and steal
    // presses meant for pane rows near the edge. Only presses inside the panel count.
    if !memory.dragging && pressed && pointer_on_splitter && press_pos.is_some_and(|pos| splitter.contains(pos) && rect.contains(pos)) {
        memory.dragging = true;
        memory.drag_start_outer = width;
        memory.drag_start_available = available;
    }

    if memory.dragging && released {
        let changed = (width - memory.drag_start_outer).abs() > WIDTH_EPSILON;
        let window_same = (available - memory.drag_start_available).abs() <= WIDTH_EPSILON;
        if changed && window_same {
            app.ui.remember_pane_width(kind, width);
        }
        memory.dragging = false;
    } else if memory.dragging && !down && !pressed {
        // The gesture ended without a release event (focus loss, pane replaced).
        memory.dragging = false;
    }

    // Double-clicking the splitter restores this kind's default. It is not a collapse gesture:
    // the pane stays open at the default width. The pointer must still reach this layer, so a
    // floating menu or dialog over the splitter consumes the double-click instead.
    let reset = double_clicked && pointer_on_splitter && pointer_pos.is_some_and(|pos| splitter.contains(pos));
    if reset {
        app.ui.reset_pane_width(kind);
        memory.last_outer = None;
    } else {
        // An assistive technology can move the Splitter with Increment/Decrement/SetValue. egui
        // applies that inside Panel; match the request with the width this pane took and only
        // persist it when no pointer, window or preference change explains the new width.
        let step = ui.style().spacing.interact_size.x;
        let pointer_idle = !pressed && !released && !down;
        let observed = PaneWidthObservation { available, previous_available, previous_outer, outer: width };
        let active_adjustment = accesskit_resizing
            && !memory.dragging
            && pointer_idle
            && ui.input(|input| accesskit_resize_adjustment(&input.events, observed, (min, max), step));
        if active_adjustment {
            app.ui.remember_pane_width(kind, width);
        }
        memory.last_outer = Some(width);
    }
    memory.last_available = Some(available);

    ui.ctx().data_mut(|data| data.insert_temp(id, memory));
    shown.inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::{Action, ActionData, ActionRequest, NodeId, TreeId};

    fn action(target: u64, action: Action, data: Option<ActionData>) -> egui::Event {
        egui::Event::AccessKitActionRequest(ActionRequest { action, target_tree: TreeId::ROOT, target_node: NodeId::from(target), data })
    }

    fn observed(available: f32, previous_available: f32, previous_outer: f32, outer: f32) -> PaneWidthObservation {
        PaneWidthObservation { available, previous_available: Some(previous_available), previous_outer: Some(previous_outer), outer }
    }

    #[test]
    fn pane_width_limits_keep_half_before_the_floor() {
        assert_eq!(crate::ui_prefs::pane_width_limits(320.0), (160.0, 160.0));
        assert_eq!(crate::ui_prefs::visible_pane_width(430.0, 320.0), 160.0);
        assert_eq!(crate::ui_prefs::pane_width_limits(640.0), (220.0, 320.0));
        assert_eq!(crate::ui_prefs::visible_pane_width(430.0, 640.0), 320.0);
        assert_eq!(crate::ui_prefs::pane_width_limits(1440.0), (220.0, 520.0));
        assert_eq!(crate::ui_prefs::visible_pane_width(430.0, 1440.0), 430.0);
        assert_eq!(crate::ui_prefs::pane_width_limits(f32::NAN), (220.0, 520.0));
    }

    #[test]
    fn accesskit_numeric_actions_match_the_width_egui_applies() {
        let limits = (220.0, 520.0);
        let increment = [action(7, Action::Increment, None)];
        assert!(accesskit_resize_adjustment(&increment, observed(1200.0, 1200.0, 300.0, 322.0), limits, 22.0));
        assert!(!accesskit_resize_adjustment(&increment, observed(1200.0, 1200.0, 300.0, 300.0), limits, 22.0));

        let set_value = [action(7, Action::SetValue, Some(ActionData::NumericValue(0.25)))];
        assert!(accesskit_resize_adjustment(&set_value, observed(1200.0, 1200.0, 430.0, 300.0), limits, 22.0));
        let clamped = [action(7, Action::SetValue, Some(ActionData::NumericValue(0.9)))];
        assert!(accesskit_resize_adjustment(&clamped, observed(1200.0, 1200.0, 430.0, 520.0), limits, 22.0));
        let mixed = [action(7, Action::SetValue, Some(ActionData::NumericValue(0.25))), action(8, Action::Increment, None)];
        assert!(!accesskit_resize_adjustment(&mixed, observed(1200.0, 1200.0, 400.0, 322.0), limits, 22.0));

        // A window/zoom change and a non-numeric or unrelated action are not this pane's resize.
        assert!(!accesskit_resize_adjustment(&set_value, observed(800.0, 1200.0, 430.0, 220.0), (220.0, 400.0), 22.0));
        assert!(!accesskit_resize_adjustment(&[action(7, Action::Focus, None)], observed(1200.0, 1200.0, 300.0, 322.0), limits, 22.0));
        assert!(!accesskit_resize_adjustment(
            &[action(7, Action::SetValue, Some(ActionData::Value("322".into())))],
            observed(1200.0, 1200.0, 300.0, 322.0),
            limits,
            22.0
        ));
    }

    #[test]
    fn accesskit_splitter_increment_is_kept_as_a_user_width() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        let mut session = cella_engine::Session::new();
        session.new_workbook();
        let mut app = SheetApp::new(session, Default::default());
        app.ui.interface_scale = 100;
        let mut h = egui_kittest::Harness::builder().with_step_dt(1.0 / 60.0).with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
            |ui, app: &mut SheetApp| {
                app.logic(ui.ctx());
                app.ui(ui);
            },
            app,
        );
        h.ctx.set_fonts(crate::theme::font_definitions());
        h.run_steps(6);
        h.state_mut().run("review.showComments", serde_json::json!({"on": true})).expect("the Comments pane opens");
        h.run_steps(4);

        let before = h.state().ui.pane_width(PaneKind::Comments);
        h.get_by_role_and_label(Role::Splitter, "Resize panel").increment_accesskit();
        h.run();

        let after = h.state().ui.pane_width(PaneKind::Comments);
        assert!(after > before, "an AccessKit increment should widen the pane: {before} -> {after}");
        let saved = serde_json::to_value(&h.state().ui).expect("UiState serialises");
        let stored = saved["paneWidths"]["comments"].as_f64().expect("the AccessKit width was not remembered");
        assert!((stored - f64::from(after)).abs() < 0.01, "saved width {stored} does not match {after}");
    }
}
