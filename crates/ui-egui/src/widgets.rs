//! Ribbon-style widgets: icon buttons, large buttons, split buttons, colour palettes, and the
//! message box / toast overlays.

use egui::{Align2, Color32, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::SheetApp;
use crate::i18n;
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens};

/// Translates a label or tooltip for the language of the frame being drawn (English if untranslated).
/// Ribbon chrome all flows through these widgets, so translating here localises it in one place.
pub(crate) fn tr<'a>(ui: &Ui, text: &'a str) -> &'a str {
    i18n::current(ui.ctx()).tr(text)
}

/// Keyboard shortcuts shown after a ribbon tooltip's command name: Excel for Mac's on macOS,
/// Excel for Windows' elsewhere (each one Cella binds). Only the name is translated.
const TOOLTIP_SHORTCUTS: &[(&str, &str, &str)] = &[
    ("Save", "⌘S", "Ctrl+S"),
    ("Undo", "⌘Z", "Ctrl+Z"),
    ("Redo", "⌘Y", "Ctrl+Y"),
    ("Paste", "⌘V", "Ctrl+V"),
    ("Cut", "⌘X", "Ctrl+X"),
    ("Copy", "⌘C", "Ctrl+C"),
    ("Bold", "⌘B", "Ctrl+B"),
    ("Italic", "⌘I", "Ctrl+I"),
    ("Underline", "⌘U", "Ctrl+U"),
    ("AutoSum", "⌘⇧T", "Alt+="),
    ("Table", "⌘T", "Ctrl+T"),
    ("Insert Link", "⌘K", "Ctrl+K"),
    ("Filter", "⌘⇧F", "Ctrl+Shift+L"),
    ("Flash Fill", "⌘E", "Ctrl+E"),
];

/// The shortcut a ribbon tooltip shows after `tip`, for this platform (`mac`).
pub fn tooltip_shortcut(tip: &str, mac: bool) -> Option<&'static str> {
    TOOLTIP_SHORTCUTS.iter().find(|(name, _, _)| *name == tip).map(|(_, m, other)| if mac { *m } else { *other })
}

/// A ribbon tooltip: the translated command name, then its shortcut for this platform, as Excel
/// shows them ("Bold (Ctrl+B)" on Windows, "Bold (⌘B)" on macOS). Public so a test can read the
/// shape of a translated tooltip without hovering a painted button.
pub fn tooltip_text(ui: &Ui, tip: &str) -> String {
    // A name shared with a two-line ribbon label (Czech "Automatický\nsoučet") reads as one line.
    let name = tr(ui, tip).replace('\n', " ");
    match tooltip_shortcut(tip, cfg!(target_os = "macos")) {
        // The brackets around the shortcut are part of the sentence, not punctuation to assume:
        // Chinese draws them full width ("粗体（Ctrl+B）"), so the shape is a catalog key too.
        Some(keys) => tr(ui, "{name} ({keys})").replace("{name}", &name).replace("{keys}", keys),
        None => name.to_string(),
    }
}

/// The height of a control in the app's vocabulary: a band field, a dialog field, a button.
pub const CONTROL_H: f32 = 22.0;

/// A single-line field in the app's own frame: [`CONTROL_H`] tall, a 4 px corner, the input border
/// and a hover tint, with the accent on focus. The ribbon draws its fields this way; a dialog calls
/// this so a field looks the same wherever it is, instead of egui's own 24 px text box.
///
/// `label` is the field's accessible name (the text beside it in a form is a separate node).
pub fn text_field(ui: &mut Ui, id: egui::Id, label: &str, text: &mut String, width: f32, password: bool) -> egui::Response {
    text_field_inner(ui, id, label, None, text, width, password)
}

/// A single-line search field: the shared field with a hint inside the empty box. Used by the
/// command palette, which has no separate caption beside its input.
pub fn search_field(ui: &mut Ui, id: egui::Id, label: &str, hint: &str, text: &mut String, width: f32) -> egui::Response {
    let hint = tr(ui, hint).to_string();
    text_field_inner(ui, id, label, Some(hint.as_str()), text, width, false)
}

fn text_field_inner(ui: &mut Ui, id: egui::Id, label: &str, hint: Option<&str>, text: &mut String, width: f32, password: bool) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let enabled = ui.is_enabled();
    let height = CONTROL_H.max(ui.spacing().interact_size.y.min(24.0));
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    // Reserve the tint's slot under the field's text: the TextEdit paints its value first, so
    // filling this slot after it would cover the text with an opaque hover colour.
    let background = ui.painter().add(egui::Shape::Noop);
    let mut child =
        ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(6.0, 2.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let mut edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .desired_width((width - 12.0).max(8.0))
        .font(theme::ui_font(13.0))
        .password(password);
    if let Some(hint) = hint {
        edit = edit.hint_text(hint);
    }
    let resp = child.add(edit);
    // The accessible name belongs on the real TextEdit's own node. Naming the hover wrapper below
    // instead leaves the input node unnamed and gives assistive technology two input nodes for one
    // field; the wrapper only extends the pointer hit area.
    let name = tr(ui, label).trim_end_matches([':', '：']).to_string();
    if !name.is_empty() {
        ui.ctx().accesskit_node_builder(resp.id, |node| node.set_label(name));
    }
    // The union must keep the real TextEdit's id (the first argument): `take_first_focus` and
    // callers request focus and load TextEditState through `response.id`. The hover wrapper only
    // extends the pointer hit area and contributes its hover flags; it must not become the
    // returned identity or focus lands on the wrapper and typing never reaches the field.
    let focused = resp.has_focus();
    let wrapper = ui.interact(rect, id.with("field_box"), Sense::hover());
    let resp = resp.union(wrapper);
    let hot = resp.hovered() || focused;
    if hot && enabled {
        ui.painter().set(background, egui::Shape::rect_filled(rect, 4.0, t.hover));
    }
    let border = if focused { t.accent } else { t.input_border };
    ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, border), StrokeKind::Inside);
    resp
}

/// How the shared text-button body inks itself. A tone is not another `bool`: a call site that
/// reads `true, false, true` cannot say which flag is the fill and which the destructive ink.
#[derive(Clone, Copy)]
enum ButtonTone {
    Primary,
    Ghost,
    Danger,
}

/// A text button in the app's vocabulary: 28 px tall, a 6 px corner, 72 px at least. `primary`
/// fills it with the accent; every other button is a ghost with an outline. Dialog rows, the filter
/// popup on the sheet and the task panes all draw their actions through it, so no two buttons in
/// one window are shaped differently.
///
/// Unavailable, a button keeps its shape but drops the accent: a faded accent button left white
/// text on a pale green fill at about 2:1. The muted fill and dim ink here read at better than
/// 4.5:1 in both themes.
pub fn text_button(ui: &mut Ui, label: &str, primary: bool, enabled: bool) -> Response {
    let tone = if primary { ButtonTone::Primary } else { ButtonTone::Ghost };
    text_button_sized(ui, label, tone, enabled, vec2(72.0, 28.0))
}

/// A constrained floating bar pinned at `at` on the Tooltip layer: the shared host for one-off
/// floating chrome (the Data Validation range picker's bar). Owns the layer, window-clamping and
/// interactivity plus the `Tokens` frame/insets, and returns this frame's bar rect so the caller
/// can hit-test against it in the same frame. What the bar shows — and any state it drives — stays
/// with the caller.
pub(crate) fn floating_action_bar(ctx: &egui::Context, id: egui::Id, at: Pos2, contents: impl FnOnce(&mut Ui)) -> Rect {
    let t = Tokens::get(ctx);
    egui::Area::new(id)
        .fixed_pos(at)
        .order(egui::Order::Tooltip)
        .constrain(true)
        .interactable(true)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(t.menu_bg)
                .stroke(Stroke::new(1.0, t.input_border))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, contents)
        })
        .response
        .rect
}

/// The same button as [`text_button`] at the height of a control row: a card or a pane row that
/// holds three of them cannot spend 72 px of a 240 px card on each, so the label sets the width
/// and the height is the row's own. Everything else — fill, outline, ink, corner — is the shared
/// body's.
pub fn text_button_compact(ui: &mut Ui, label: &str, primary: bool, enabled: bool) -> Response {
    let tone = if primary { ButtonTone::Primary } else { ButtonTone::Ghost };
    text_button_sized(ui, label, tone, enabled, vec2(0.0, CONTROL_H))
}

/// A compact ghost button whose enabled ink is [`Tokens::danger`]: a destructive row action, such
/// as Delete in the Comments pane, reads as danger without becoming a filled primary. It shares
/// the family's body, so its shape, outline, disabled ink and accessible name are the same as
/// [`text_button_compact`]'s. Disabled, it is the ordinary dim button.
///
/// Danger here is text, so it keeps body-text contrast on the surface behind the button: on the
/// light, dark and high-contrast pane fills it reads at 6.5:1, 5.5:1 and 8.3:1. The Comments
/// card must therefore sit on a token surface, not the literal white card the pane used to draw.
pub fn danger_button_compact(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    text_button_sized(ui, label, ButtonTone::Danger, enabled, vec2(0.0, CONTROL_H))
}

fn text_button_sized(ui: &mut Ui, label: &str, tone: ButtonTone, enabled: bool, min_size: Vec2) -> Response {
    let t = Tokens::get(ui.ctx());
    let (fill, stroke) = match tone {
        ButtonTone::Primary if enabled => (t.accent, Stroke::NONE),
        ButtonTone::Primary => (t.hover, Stroke::new(1.0, t.input_border)),
        ButtonTone::Ghost | ButtonTone::Danger => (Color32::TRANSPARENT, Stroke::new(1.0, t.input_border)),
    };
    let ink = match tone {
        ButtonTone::Primary if enabled => {
            if t.dark {
                Color32::BLACK
            } else {
                Color32::WHITE
            }
        }
        ButtonTone::Primary => t.text_dim,
        ButtonTone::Danger if enabled => t.danger,
        ButtonTone::Ghost if enabled => t.text,
        ButtonTone::Ghost | ButtonTone::Danger => t.text_dim,
    };
    let name = tr(ui, label);
    ui.scope(|ui| {
        if !enabled {
            // The disabled fade would take the muted ink down to 50 % alpha; the colour above
            // already carries the state, so keep it at full strength.
            ui.style_mut().visuals.disabled_alpha = 1.0;
        }
        ui.add_enabled(
            enabled,
            egui::Button::new(egui::RichText::new(name).size(13.0).color(ink)).fill(fill).stroke(stroke).corner_radius(6.0).min_size(min_size),
        )
    })
    .inner
}

/// A flat square icon button with hover highlight and tooltip.
///
/// The tooltip's name is also the button's accessible name: the ribbon is painted from icons, so
/// the tooltip is the only text a control has, and a screen reader (or a UI test) needs it.
pub fn icon_button(ui: &mut Ui, icon: Icon, color: Color32, tip: &str, size: egui::Vec2) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let (name, enabled) = (tr(ui, tip), ui.is_enabled());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    let t = Tokens::get(ui.ctx());
    if resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 4.0, t.pressed);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, t.hover);
    }
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), icon, color);
    resp.on_hover_text(tooltip_text(ui, tip))
}

/// A toggle-able small button (e.g. Bold) showing a checked state.
///
/// Also reported to assistive technology as a pressed button (Bold is "pressed", not "checked").
pub fn toggle_button(ui: &mut Ui, icon: Icon, on: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::click());
    let (name, enabled) = (tr(ui, tip), ui.is_enabled());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, name));
    let t = Tokens::get(ui.ctx());
    if on {
        ui.painter().rect_filled(rect, 4.0, t.pressed);
        ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, t.separator), StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, t.hover);
    }
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), icon, t.text);
    resp.on_hover_text(tooltip_text(ui, tip))
}

/// Large ribbon button: 32px icon over a one- or two-line label.
pub fn big_button(ui: &mut Ui, icon: Icon, label: &str, tip: &str, dropdown: bool) -> Response {
    let t = Tokens::get(ui.ctx());
    let font = theme::ui_font(11.5);
    let label = tr(ui, label);
    let lines: Vec<_> = label.split('\n').map(|line| ui.painter().layout_no_wrap(line.to_string(), font.clone(), t.text)).collect();
    let arrow_size = 10.0;
    let arrow_space = if dropdown { 4.0 + arrow_size } else { 0.0 };
    let text_w = lines.iter().enumerate().map(|(i, line)| line.size().x + if i + 1 == lines.len() { arrow_space } else { 0.0 }).fold(0.0, f32::max);
    let w = (text_w + 12.0).max(44.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 72.0), Sense::click());
    if resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 5.0, t.pressed);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 5.0, t.hover);
    }
    icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.center().x, rect.top() + 21.0), vec2(30.0, 30.0)), icon, t.text);
    for (i, line) in lines.iter().enumerate() {
        let has_arrow = dropdown && i + 1 == lines.len();
        let line_w = line.size().x + if has_arrow { arrow_space } else { 0.0 };
        let left = rect.center().x - line_w / 2.0;
        let y = rect.top() + 46.0 + i as f32 * 13.0;
        ui.painter().galley(pos2(left, y - line.size().y / 2.0), line.clone(), t.text);
        if has_arrow {
            icons::paint(
                ui.painter(),
                Rect::from_center_size(pos2(left + line_w - arrow_size / 2.0, y + 1.0), vec2(arrow_size, arrow_size)),
                Icon::Chevron,
                t.text_dim,
            );
        }
    }
    resp.on_hover_text(tooltip_text(ui, tip))
}

/// Small ribbon button: 16px icon with optional label to the right.
pub fn small_button(ui: &mut Ui, icon: Icon, label: &str, tip: &str, dropdown: bool) -> Response {
    let t = Tokens::get(ui.ctx());
    let font = theme::ui_font(12.5);
    let label = tr(ui, label);
    let tw = if label.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(label.to_string(), font.clone(), t.text).size().x + 6.0 };
    let w = 24.0 + tw + if dropdown { 12.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 23.0), Sense::click());
    if resp.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 4.0, t.pressed);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, t.hover);
    }
    icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), vec2(16.0, 16.0)), icon, t.text);
    if !label.is_empty() {
        ui.painter().text(pos2(rect.left() + 24.0, rect.center().y), Align2::LEFT_CENTER, label, font, t.text);
    }
    if dropdown {
        icons::paint(
            ui.painter(),
            Rect::from_center_size(pos2(rect.right() - 7.0, rect.center().y + 1.0), vec2(10.0, 10.0)),
            Icon::Chevron,
            t.text_dim,
        );
    }
    // The button is painted, so it carries no widget info of its own: a reader meeting it would
    // hear "button" and nothing else.
    let name = if label.is_empty() { tooltip_text(ui, tip) } else { label.to_string() };
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name.clone()));
    resp.on_hover_text(tooltip_text(ui, tip))
}

/// A split button: main part runs the default action (a toggle, when `on`), the arrow opens a
/// menu. The main part is named for assistive tech the way its tooltip names it: it is painted, so
/// it has no widget info of its own and a reader would meet an unnamed button.
/// Returns (main clicked, arrow response).
pub fn split_button(ui: &mut Ui, icon: Icon, accent: Option<Color32>, on: Option<bool>, tip: &str) -> (bool, Response) {
    let t = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(38.0, 24.0), Sense::hover());
    let main = Rect::from_min_size(rect.min, vec2(25.0, 24.0));
    let arrow = Rect::from_min_max(pos2(main.right(), rect.top()), rect.max);
    let m = ui.interact(main, ui.scope_id().with((tip, "main")), Sense::click());
    let a = ui.interact(arrow, ui.scope_id().with((tip, "arrow")), Sense::click());
    if on == Some(true) {
        // A toggle's pressed state wins over hover, as it does on the plain toggle buttons.
        ui.painter().rect_filled(rect, 4.0, t.pressed);
        ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, t.separator), StrokeKind::Inside);
    } else if m.hovered() || a.hovered() {
        ui.painter().rect_filled(rect, 4.0, t.hover);
    }
    if m.hovered() || a.hovered() {
        ui.painter().line_segment([pos2(main.right(), rect.top() + 3.0), pos2(main.right(), rect.bottom() - 3.0)], Stroke::new(1.0, t.separator));
    }
    icons::paint(ui.painter(), Rect::from_center_size(main.center() - vec2(0.0, 2.0), vec2(16.0, 16.0)), icon, t.text);
    if let Some(c) = accent {
        ui.painter().rect_filled(Rect::from_min_size(pos2(main.left() + 4.0, main.bottom() - 5.0), vec2(17.0, 3.0)), 0.0, c);
    }
    icons::paint(ui.painter(), Rect::from_center_size(arrow.center(), vec2(10.0, 10.0)), Icon::Chevron, t.text_dim);
    // Translated before the closure: widget_info runs while egui holds the context lock, so
    // reading the frame language inside it deadlocks.
    let name = tooltip_text(ui, tip);
    let enabled = ui.is_enabled();
    m.widget_info(|| match on {
        Some(on) => egui::WidgetInfo::selected(egui::Role::Button, enabled, on, name.clone()),
        None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, name.clone()),
    });
    // Both halves share the control's name; a query tells them apart by their rectangles.
    a.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name.clone()));
    (m.on_hover_text(name).clicked(), a)
}

/// A one-line text field for a value stored in the workbook, which callers reload every frame. The text being typed is
/// kept in egui memory until the field loses focus, then returned to commit (`None` when Escape cancels the edit).
pub fn committed_text(ui: &mut Ui, id: egui::Id, label: &str, current: &str, width: Option<f32>) -> Option<String> {
    let width = width.unwrap_or(ui.spacing().text_edit_width);
    let draft = id.with("draft");
    let mut text = ui.data_mut(|d| d.get_temp::<String>(draft)).unwrap_or_else(|| current.to_string());
    let r = ui.add(egui::TextEdit::singleline(&mut text).id(id).desired_width(width));
    // A field with no name cannot be announced: name it for what it edits.
    let label = crate::widgets::tr(ui, label);
    let enabled = ui.is_enabled();
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, enabled, label));
    if r.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(draft));
        return (!ui.input(|i| i.key_pressed(egui::Key::Escape))).then_some(text);
    }
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(draft, text));
    } else {
        ui.data_mut(|d| d.remove::<String>(draft));
    }
    None
}

/// How many custom colours the palette's Recent Colors row remembers.
pub const RECENT_COLORS: usize = 10;

/// `#RRGGBB` for a colour.
pub fn hex_of(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// A colour typed as `#RRGGBB`, `RRGGBB`, `#RGB` or `RGB` (any case, spaces around it ignored).
pub fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let t = text.trim();
    let t = t.strip_prefix('#').unwrap_or(t);
    let digits: Vec<u32> = t.chars().map(|c| c.to_digit(16)).collect::<Option<_>>()?;
    let byte = |hi: u32, lo: u32| u8::try_from(hi * 16 + lo).ok();
    match digits[..] {
        [r, g, b] => Some([byte(r, r)?, byte(g, g)?, byte(b, b)?]),
        [r1, r2, g1, g2, b1, b2] => Some([byte(r1, r2)?, byte(g1, g2)?, byte(b1, b2)?]),
        _ => None,
    }
}

/// Puts `hex` first in the recent colours, once, keeping at most [`RECENT_COLORS`].
pub fn remember_color(recent: &mut Vec<String>, hex: &str) {
    let hex = hex.to_ascii_uppercase();
    recent.retain(|h| *h != hex);
    recent.insert(0, hex);
    recent.truncate(RECENT_COLORS);
}

fn recent_colors_id() -> egui::Id {
    egui::Id::unique("cella.recent_colors")
}

/// The More Colors… picker's state while it is open in a palette.
#[derive(Clone)]
struct MoreColors {
    hsva: egui::ecolor::Hsva,
    hex: String,
}

impl MoreColors {
    fn new(rgb: [u8; 3]) -> Self {
        Self { hsva: egui::ecolor::Hsva::from_srgb(rgb), hex: hex_of(rgb) }
    }
}

/// Our colour palette (theme row + tints + standard colours, then Recent Colors and More Colors…),
/// returns a picked hex colour, `Some("none")` for No Fill/Automatic. Arrow keys move a highlight
/// through the swatches and Enter applies; the key events are stripped so the grid behind the popup
/// does not also react (not while More Colors… is open, whose boxes take the keys).
pub fn color_palette(ui: &mut Ui, theme_colors: &[u32; 12], none_label: &str) -> Option<String> {
    palette(ui, theme_colors, none_label, true)
}

/// [`color_palette`] without More Colors…, for a menu that closes on any click inside it (a sub-menu
/// of a context menu), where the picker would vanish as soon as it is used. Recent Colors stays.
pub fn color_palette_fixed(ui: &mut Ui, theme_colors: &[u32; 12], none_label: &str) -> Option<String> {
    palette(ui, theme_colors, none_label, false)
}

fn palette(ui: &mut Ui, theme_colors: &[u32; 12], none_label: &str, more_colors: bool) -> Option<String> {
    let mut picked = None;
    const ROWS: usize = 7; // 6 tint rows + 1 standard row
    const COLS: usize = 10;
    let pal_id = ui.scope_id().with("__color_palette");
    let mut cur: Option<(usize, usize)> = ui.data_mut(|d| d.get_temp(pal_id)).unwrap_or(None);
    let more_id = pal_id.with("more");
    let mut more: Option<MoreColors> = ui.data_mut(|d| d.get_temp(more_id)).unwrap_or(None);
    let (mut dl, mut dr, mut du, mut dd, mut ent) = (false, false, false, false, false);
    if more.is_none() {
        ui.input(|i| {
            dl = i.key_pressed(egui::Key::ArrowLeft);
            dr = i.key_pressed(egui::Key::ArrowRight);
            du = i.key_pressed(egui::Key::ArrowUp);
            dd = i.key_pressed(egui::Key::ArrowDown);
            ent = i.key_pressed(egui::Key::Enter);
        });
    }
    if dl || dr || du || dd {
        cur = match cur {
            None => Some((
                0,
                if dr {
                    1
                } else if dl {
                    COLS - 1
                } else {
                    0
                },
            )),
            Some((r, c)) => {
                let r2 = if du {
                    r.saturating_sub(1)
                } else if dd {
                    (r + 1).min(ROWS - 1)
                } else {
                    r
                };
                let c2 = if dl {
                    (c + COLS - 1) % COLS
                } else if dr {
                    (c + 1) % COLS
                } else {
                    c
                };
                Some((r2, c2))
            }
        };
    }
    if dl || dr || du || dd || ent {
        ui.ctx().input_mut(|i| {
            i.events.retain(|e| {
                !matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::ArrowLeft | egui::Key::ArrowRight | egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::Enter,
                        pressed: true,
                        ..
                    }
                )
            });
        });
    }
    let theme_hex = |base: u32, tint: f64| -> String {
        let rgb = [(base >> 16) as u8, (base >> 8) as u8, base as u8];
        let c = cella_engine::model::style::apply_tint(rgb, tint);
        let (r0, r1, r2) = (c[0], c[1], c[2]);
        format!("#{r0:02X}{r1:02X}{r2:02X}")
    };
    let std_hex = ["#C00000", "#FF0000", "#FFC000", "#FFFF00", "#92D050", "#00B050", "#00B0F0", "#0070C0", "#002060", "#7030A0"];
    if ent && let Some((r, c)) = cur {
        picked = Some(if r < ROWS - 1 {
            let base = theme_colors.get(c).copied().unwrap_or(0);
            theme_hex(base, [0.0f64, 0.8, 0.6, 0.4, -0.25, -0.5][r])
        } else {
            std_hex[c].to_string()
        });
        ui.data_mut(|d| d.remove_temp::<Option<(usize, usize)>>(pal_id));
    }
    if ui.button(tr(ui, none_label)).clicked() {
        picked = Some("none".to_string());
    }
    ui.label(egui::RichText::new(crate::widgets::tr(ui, "Theme Colors")).small());
    let order = [0usize, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    let tints = [0.0f64, 0.8, 0.6, 0.4, -0.25, -0.5];
    egui::Grid::new(ui.scope_id().with("theme_grid")).spacing(vec2(2.0, 2.0)).show(ui, |ui| {
        for (row, tint) in tints.iter().enumerate() {
            for (col, &i) in order.iter().enumerate() {
                let base = theme_colors.get(i).copied().unwrap_or(0);
                let rgb = [(base >> 16) as u8, (base >> 8) as u8, base as u8];
                let c = cella_engine::model::style::apply_tint(rgb, *tint);
                let col32 = Color32::from_rgb(c[0], c[1], c[2]);
                let (r, resp) = ui.allocate_exact_size(vec2(16.0, 14.0), Sense::click());
                ui.painter().rect_filled(r, 1.0, col32);
                ui.painter().rect_stroke(r, 1.0, Stroke::new(1.0, Color32::from_gray(200)), StrokeKind::Inside);
                if resp.hovered() || cur == Some((row, col)) {
                    ui.painter().rect_stroke(r.expand(1.0), 1.0, Stroke::new(1.5, Color32::from_rgb(0xE8, 0x7D, 0x2B)), StrokeKind::Outside);
                }
                if resp.clicked() {
                    picked = Some(theme_hex(base, *tint));
                }
            }
            ui.end_row();
        }
    });
    ui.label(egui::RichText::new(crate::widgets::tr(ui, "Standard Colors")).small());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (col, hex) in std_hex.iter().enumerate() {
            let c =
                cella_engine::model::Color::from_hex(hex).and_then(|c| c.resolve(&Default::default())).map(theme::color32).unwrap_or(Color32::BLACK);
            let (r, resp) = ui.allocate_exact_size(vec2(16.0, 14.0), Sense::click());
            ui.painter().rect_filled(r, 1.0, c);
            if resp.hovered() || cur == Some((ROWS - 1, col)) {
                ui.painter().rect_stroke(r.expand(1.0), 1.0, Stroke::new(1.5, Color32::from_rgb(0xE8, 0x7D, 0x2B)), StrokeKind::Outside);
            }
            if resp.clicked() {
                picked = Some(hex.to_string());
            }
        }
    });
    // Recent Colors: the custom colours picked below, newest first.
    let mut recent: Vec<String> = ui.ctx().data(|d| d.get_temp(recent_colors_id())).unwrap_or_default();
    if !recent.is_empty() {
        ui.label(egui::RichText::new(crate::widgets::tr(ui, "Recent Colors")).small());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for hex in &recent {
                let c = parse_hex(hex).map_or(Color32::BLACK, |c| Color32::from_rgb(c[0], c[1], c[2]));
                let (r, resp) = ui.allocate_exact_size(vec2(16.0, 14.0), Sense::click());
                ui.painter().rect_filled(r, 1.0, c);
                ui.painter().rect_stroke(r, 1.0, Stroke::new(1.0, Color32::from_gray(200)), StrokeKind::Inside);
                if resp.hovered() {
                    ui.painter().rect_stroke(r.expand(1.0), 1.0, Stroke::new(1.5, Color32::from_rgb(0xE8, 0x7D, 0x2B)), StrokeKind::Outside);
                }
                if resp.on_hover_text(hex).clicked() {
                    picked = Some(hex.clone());
                }
            }
        });
    }
    if more_colors {
        ui.separator();
    }
    if more_colors && ui.button(tr(ui, "More Colors…")).clicked() {
        let start = recent.first().and_then(|h| parse_hex(h)).unwrap_or([0x44, 0x72, 0xC4]);
        more = Some(MoreColors::new(start));
    }
    if let Some(m) = more.as_mut() {
        let mut done = false;
        // The saturation / value area with its hue bar and egui's red-green-blue boxes, then the hex
        // box with the new colour beside it.
        if egui::color_picker::color_picker_hsva_2d(ui, &mut m.hsva, egui::color_picker::Alpha::Opaque) {
            m.hex = hex_of(m.hsva.to_srgb());
        }
        ui.horizontal(|ui| {
            let label = ui.label(tr(ui, "Hex"));
            let r = ui.add(egui::TextEdit::singleline(&mut m.hex).desired_width(72.0).char_limit(7)).labelled_by(label.id);
            if r.changed()
                && let Some(c) = parse_hex(&m.hex)
            {
                m.hsva = egui::ecolor::Hsva::from_srgb(c);
            }
            let c = m.hsva.to_srgb();
            let (sw, _) = ui.allocate_exact_size(vec2(36.0, 18.0), Sense::hover());
            ui.painter().rect_filled(sw, 1.0, Color32::from_rgb(c[0], c[1], c[2]));
            ui.painter().rect_stroke(sw, 1.0, Stroke::new(1.0, Color32::from_gray(160)), StrokeKind::Inside);
            ui.label(egui::RichText::new(tr(ui, "New")).small());
        });
        ui.horizontal(|ui| {
            if ui.button(tr(ui, "  OK  ")).clicked() {
                // A hex still being typed that is not a colour falls back to the picker's.
                let c = parse_hex(&m.hex).unwrap_or_else(|| m.hsva.to_srgb());
                let hex = hex_of(c);
                remember_color(&mut recent, &hex);
                picked = Some(hex);
                done = true;
            }
            if ui.button(tr(ui, "Cancel")).clicked() {
                done = true;
            }
        });
        if done {
            more = None;
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(recent_colors_id(), recent));
    ui.data_mut(|d| d.insert_temp(more_id, more));
    ui.data_mut(|d| d.insert_temp(pal_id, cur));
    picked
}

pub fn message_box(app: &mut SheetApp, ctx: &egui::Context) {
    let Some((title, msg)) = app.message.clone() else { return };
    let title = app.ui.language.tr(&title).to_owned();
    let msg = app.ui.language.tr_error(&msg);
    // A message raised by an Enter/Esc confirm earlier in this same frame (a dialog's OK
    // refused and set it while handling that keypress) would be dismissed by that very
    // keypress here, in its birth frame, before the user ever sees it. Dismissal keys
    // count only from the next frame the same text is drawn (temp data, touched every
    // frame the box stands, is dropped once it stops being drawn).
    let born = egui::Id::unique(("message_box_born", title.as_str(), msg.as_str()));
    let seen_before = ctx.data_mut(|d| {
        let seen = d.get_temp::<bool>(born).unwrap_or(false);
        d.insert_temp(born, true);
        seen
    });
    let mut close = false;
    let mut copy = false;
    egui::Modal::new(egui::Id::unique("message_box")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 16.0, Color32::from_rgb(0xF2, 0xC3, 0x2E));
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "!", theme::ui_bold(20.0), Color32::WHITE);
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(title).strong());
                ui.add(egui::Label::new(msg.clone()).wrap());
            });
        });
        ui.add_space(8.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(tr(ui, "  OK  ")).clicked()
                || (seen_before && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape)))
            {
                close = true;
            }
            // The details of a failure are worth keeping: a refresh report or a backend error can be
            // pasted into a message without retyping it.
            if text_button_compact(ui, tr(ui, "Copy"), false, true).clicked() {
                copy = true;
            }
        });
    });
    if copy {
        ctx.copy_text(msg);
        let copied = app.ui.language.tr("Copied").to_string();
        app.toast = Some((copied, crate::now_ms()));
    }
    if close {
        app.message = None;
        // Back to the entry the message was about (a validation alert, a formula error), so it can
        // be fixed from the keyboard without clicking the cell again.
        if let Some(ed) = &mut app.editor {
            ed.request_focus = true;
        }
    }
}

/// How long a toast stays, and the two motions that make it read as a message: 120 ms in, 180 ms
/// out, six pixels of rise. Everything is a function of age, so a dropped frame changes nothing.
pub const TOAST_MS: f64 = 2500.0;
pub const TOAST_IN_MS: f64 = 120.0;
pub const TOAST_OUT_MS: f64 = 180.0;
pub const TOAST_RISE_PX: f32 = 6.0;

/// Opacity of a toast that appeared at `at`: a 120 ms fade in, opaque in the middle, a 180 ms fade
/// out at the end of its life. Reduced motion keeps it at 1 throughout — the toast still comes and
/// goes, it just does not fade.
pub fn toast_alpha(age_ms: f64, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 1.0;
    }
    let rise = smoothstep(age_ms / TOAST_IN_MS);
    let fall = smoothstep((TOAST_MS - age_ms) / TOAST_OUT_MS);
    (rise * fall).clamp(0.0, 1.0) as f32
}

/// How far below its resting place the toast still sits: 6 px at birth, 0 once the entrance is
/// done. Reduced motion starts it at rest.
pub fn toast_rise(age_ms: f64, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 0.0;
    }
    let t = smoothstep(age_ms / TOAST_IN_MS) as f32;
    TOAST_RISE_PX * (1.0 - t)
}

/// `1,234,567`: a count in a status bar is read in thousands, not in digits.
pub(crate) fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// `t` clamped to `0..=1`, eased with the usual cubic: slow at both ends, quick in the middle.
pub fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The card a save or an open puts over the sheet while it holds the frame.
///
/// The command runs at the top of the frame after this one is painted, so the window shows this
/// card for as long as the work takes: a label, the file it is about, a spinner and an
/// indeterminate track. It is the one thing the app can say while its own thread is busy, and it
/// is deliberately not dismissible — the work under it cannot be stopped.
pub fn busy_card(app: &mut SheetApp, ctx: &egui::Context) {
    let Some(busy) = app.busy.clone().filter(|b| b.modal) else { return };
    let t = Tokens::get(ctx);
    // The whole window goes a shade darker so the card reads as "nothing else is happening": the
    // sheet is still visible underneath, which is what separates a wait from a crash.
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("busy_dim")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(if t.dark { 96 } else { 64 }));
    });
    let width = 340.0;
    egui::Area::new(egui::Id::unique("busy_card")).order(egui::Order::Tooltip).fixed_pos(screen.center() - vec2(width / 2.0, 62.0)).show(ctx, |ui| {
        egui::Frame::NONE
            .fill(t.menu_bg)
            .stroke(Stroke::new(1.0, t.separator))
            .corner_radius(10.0)
            .shadow(egui::epaint::Shadow { offset: [0, 12], blur: 32, spread: 0, color: t.shadow })
            .inner_margin(16)
            .show(ui, |ui| {
                ui.set_width(width - 32.0);
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(18.0).color(t.accent));
                    ui.add_space(2.0);
                    ui.label(egui::RichText::new(&busy.label).font(theme::ui_bold(15.0)).color(t.text));
                });
                if !busy.detail.is_empty() {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(&busy.detail).font(theme::ui_font(12.5)).color(t.text_dim));
                }
                ui.add_space(10.0);
                let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), egui::Sense::hover());
                ui.painter().rect_filled(track, 3.0, t.hover);
                let fill = match busy.fraction {
                    Some(f) => egui::Rect::from_min_size(track.min, vec2(track.width() * f.clamp(0.0, 1.0), track.height())),
                    None => {
                        // No length known: a block slides along the track. It is still while
                        // the thread is held, which is the honest picture of the work.
                        let phase = ((crate::now_ms() - busy.started) / 700.0).rem_euclid(1.0) as f32;
                        let w = track.width() * 0.3;
                        egui::Rect::from_min_size(track.min + vec2((track.width() - w) * phase, 0.0), vec2(w, track.height()))
                    }
                };
                ui.painter().rect_filled(fill, 3.0, t.accent);
                // How long it has been. The work runs on a worker thread and the frames keep
                // coming, so this is a live count rather than the time the card went up.
                ui.add_space(5.0);
                let elapsed = ((crate::now_ms() - busy.started) / 1000.0).max(0.0);
                // In a horizontal row: a right-to-left layout straight in a vertical one takes all
                // the height it is offered, which would stretch the card to the window.
                ui.horizontal(|ui| {
                    // A save knows how far it has got: say the number, not just the fill.
                    if let Some(f) = busy.fraction {
                        ui.label(egui::RichText::new(format!("{:.0} %", f.clamp(0.0, 1.0) * 100.0)).font(theme::ui_font(11.5)).color(t.text_dim));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(format!("{elapsed:.1} s")).font(theme::ui_font(11.5)).color(t.text_dim));
                    });
                });
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(tr(ui, "Working on the file in the background; the rest of the window still works."))
                        .font(theme::ui_font(11.5))
                        .color(t.text_disabled),
                );
            });
    });
    ctx.request_repaint_after(std::time::Duration::from_millis(16));
}

pub fn toast(app: &mut SheetApp, ctx: &egui::Context) {
    let Some((msg, at)) = app.toast.clone() else { return };
    let age = crate::now_ms() - at;
    if age > TOAST_MS {
        app.toast = None;
        return;
    }
    let calm = app.ui.reduce_motion;
    let alpha = toast_alpha(age, calm);
    let rise = toast_rise(age, calm);
    let msg = app.ui.language.tr_error(&msg);
    let Some(rect) = app.grid.rect else { return };
    egui::Area::new(egui::Id::unique("toast"))
        .fixed_pos(pos2(rect.center().x - 160.0, rect.bottom() - 48.0 + rise))
        .order(egui::Order::Tooltip)
        .show(ctx, |ui| {
            ui.set_opacity(alpha);
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(320.0);
                ui.label(msg);
            });
        });
    // Animate while entering or leaving; otherwise the toast only needs to be checked for expiry.
    let animating = !(TOAST_IN_MS..=TOAST_MS - TOAST_OUT_MS).contains(&age);
    ctx.request_repaint_after(std::time::Duration::from_millis(if animating { 16 } else { 200 }));
}

/// The info bar under the ribbon (Excel's message-bar slot). Shows an open-time notice with an
/// optional action button and a dismiss ✕. Returns nothing; dismissing clears `app.notice`.
pub fn notice_bar(app: &mut SheetApp, ui: &mut Ui) {
    let Some(notice) = app.notice.clone() else { return };
    let t = Tokens::get(ui.ctx());
    let (bg, border) = match notice.kind {
        crate::NoticeKind::Warning => (t.notice_warn_bg, t.notice_warn_border),
        crate::NoticeKind::Info => (t.notice_info_bg, t.notice_info_border),
    };
    let mut dismiss = false;
    let mut action: Option<(String, String)> = None;
    egui::Panel::top("notice_bar").frame(egui::Frame::NONE.fill(bg).inner_margin(egui::Margin::symmetric(12, 0))).show(ui, |ui| {
        // Bottom border as a 1px strip spanning the bar.
        let bar = ui.max_rect();
        ui.painter().rect_stroke(bar, 0.0, Stroke::new(1.0, border), StrokeKind::Inside);
        ui.horizontal_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            icons::paint(
                ui.painter(),
                r,
                match notice.kind {
                    crate::NoticeKind::Warning => Icon::Lock,
                    crate::NoticeKind::Info => Icon::Note,
                },
                border,
            );
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tr(ui, &notice.text)).font(theme::ui_font(12.5)).color(t.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Icon::Close, t.text_dim, "Dismiss", vec2(20.0, 20.0)).clicked() {
                    dismiss = true;
                }
                if let Some((label, dialog)) = &notice.action
                    && ui.button(egui::RichText::new(tr(ui, label)).font(theme::ui_font(12.5))).clicked()
                {
                    action = Some((label.clone(), dialog.clone()));
                }
            });
        });
    });
    if let Some((_, dialog)) = action {
        app.open_dialog(&dialog, serde_json::json!({}));
    }
    if dismiss {
        app.notice = None;
    }
}

#[cfg(test)]
mod color_tests {
    use super::*;

    #[test]
    fn hex_is_read_in_the_forms_people_type() {
        assert_eq!(parse_hex("#1A2b3C"), Some([0x1A, 0x2B, 0x3C]));
        assert_eq!(parse_hex(" 1a2b3c "), Some([0x1A, 0x2B, 0x3C]));
        assert_eq!(parse_hex("#f80"), Some([0xFF, 0x88, 0x00]));
        for bad in ["", "#", "#12", "#1234", "#12345", "#1234567", "#12345G", "##123456", "é12345"] {
            assert_eq!(parse_hex(bad), None, "{bad:?}");
        }
        assert_eq!(hex_of([0, 10, 255]), "#000AFF");
    }

    #[test]
    fn recent_colours_keep_the_newest_first_once_each_and_at_most_ten() {
        let mut r = Vec::new();
        for i in 0..12u8 {
            remember_color(&mut r, &hex_of([i, 0, 0]));
        }
        assert_eq!(r.len(), RECENT_COLORS);
        assert_eq!(r[0], "#0B0000");
        remember_color(&mut r, "#050000");
        remember_color(&mut r, "#0b0000");
        assert_eq!(&r[..2], ["#0B0000", "#050000"]);
        assert_eq!(r.iter().filter(|h| *h == "#050000").count(), 1);
        assert_eq!(r.len(), RECENT_COLORS);
    }
}

#[cfg(test)]
mod tooltip_shortcut_tests {
    use super::tooltip_shortcut;

    #[test]
    fn tooltips_show_each_platforms_own_shortcut() {
        // #1191: Windows and Linux show Excel for Windows' shortcuts, never the Mac ⌘ ones.
        assert_eq!(tooltip_shortcut("Bold", false), Some("Ctrl+B"));
        assert_eq!(tooltip_shortcut("AutoSum", false), Some("Alt+="));
        assert_eq!(tooltip_shortcut("Filter", false), Some("Ctrl+Shift+L"));
        assert_eq!(tooltip_shortcut("Bold", true), Some("⌘B"));
        assert_eq!(tooltip_shortcut("Filter", true), Some("⌘⇧F"));
        // Search commands has no shortcut of its own (Ctrl+Shift+Space selects all).
        assert_eq!(tooltip_shortcut("Search commands", false), None);
        for (name, mac, other) in super::TOOLTIP_SHORTCUTS {
            assert!(!other.contains(['⌘', '⇧', '⌥']), "{name}: {other}");
            assert!(mac.starts_with('⌘'), "{name}: {mac}");
        }
    }
}

/// The Latin accelerator a menu item answers to: the first ASCII letter of its *English* label,
/// so a Chinese menu still takes what Excel and WPS accept there (删除 → D, 重命名 → R). Items in
/// one menu get distinct letters, in list order: a second item that would start with the same
/// letter takes the next unused one from its own label ("Duplicate" after "Delete" answers to U).
pub fn menu_letters(labels: &[&str]) -> Vec<Option<char>> {
    let mut used: Vec<char> = Vec::new();
    labels
        .iter()
        .map(|label| {
            let mut letters = label.chars().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_lowercase());
            letters.find(|c| !used.contains(c)).inspect(|c| used.push(*c))
        })
        .collect()
}

/// The letter typed while a menu is open this frame, if one was (the event is consumed so the
/// grid behind does not also see the key). Nothing is taken while a text field has focus.
pub fn typed_menu_letter(ui: &egui::Ui) -> Option<char> {
    // Only a *text field* may swallow the letter. The grid itself keeps focus after a click, so
    // bailing on any focused widget meant a right-click menu never saw a key at all.
    if let Some(id) = ui.memory(|m| m.focused())
        && egui::text_edit::TextEditState::load(ui.ctx(), id).is_some()
    {
        return None;
    }
    let mut typed = None;
    ui.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Text(t) if typed.is_none() => match t.chars().find(|c| c.is_ascii_alphabetic()) {
                Some(c) => {
                    typed = Some(c.to_ascii_lowercase());
                    false
                }
                None => true,
            },
            _ => true,
        });
    });
    typed
}

#[cfg(test)]
mod mnemonic_tests {
    use super::*;

    #[test]
    fn menu_letters_are_the_first_unused_letters() {
        let l = menu_letters(&["Delete", "Duplicate", "Rename", "Move or Copy…", "Select All Sheets"]);
        assert_eq!(l, vec![Some('d'), Some('u'), Some('r'), Some('m'), Some('s')]);
    }

    #[test]
    fn menu_letters_skip_items_without_latin_letters() {
        let l = menu_letters(&["删除", "Delete"]);
        assert_eq!(l, vec![None, Some('d')]);
    }
}

/// The height of one menu row, in points. Every menu — cell, header, fill, object, sheet tab, the
/// status bar's chooser — draws its rows at this height, so two menus seen side by side line up.
pub const MENU_ROW_HEIGHT: f32 = 20.0;

/// Where a row's label starts, from the row's left edge. A separator's hairline starts here too.
pub const MENU_TEXT_INSET: f32 = 10.0;

/// Where the keyboard letter's right edge sits, from the row's right edge. Every row of every menu
/// keeps this column, so letters do not move from row to row or from menu to menu.
pub const MENU_LETTER_RIGHT: f32 = 22.0;

/// Where a submenu's arrow sits, from the row's right edge: outside the letter column.
const MENU_ARROW_RIGHT: f32 = 8.0;

/// The air after a label plus the letter itself: [`menu_width`] adds it so a wide label can never
/// push a letter off its column.
pub const MENU_LETTER_ROOM: f32 = 18.0;

/// Where a row's real keyboard shortcut ends, from the row's right edge. The shortcut column sits
/// left of the mnemonic letter's column ([`MENU_LETTER_RIGHT`]) and never shares it.
pub const MENU_SHORTCUT_RIGHT: f32 = 44.0;

/// The width of the real-shortcut column. Every row of a menu that shows shortcuts reserves it,
/// even when the row has none, so the labels end on one edge and the shortcuts on another. The
/// longest binding the cell menu shows ("Ctrl+Shift+F2") fits.
pub const MENU_SHORTCUT_COLUMN: f32 = 80.0;

/// The air between the label's clip edge and the real-shortcut column.
const MENU_SHORTCUT_GAP: f32 = 8.0;

/// The extra left inset for a menu that puts icons beside its labels. Every row of that menu
/// reserves it, so the labels still share one edge.
pub const MENU_ICON_ROOM: f32 = 20.0;

/// The extra left inset a menu with check marks gives its labels, so the ticks get a column.
const MENU_CHECK_ROOM: f32 = 16.0;

fn menu_font(ui: &egui::Ui) -> egui::FontId {
    egui::TextStyle::Button.resolve(ui.style())
}

/// `label` narrowed with a trailing ellipsis when it does not fit `max_width` in the row's label
/// face. A label that fits is returned unchanged; the caller keeps the full text in its tooltip
/// and accessible name.
fn fit_menu_label(ui: &egui::Ui, label: &str, max_width: f32) -> String {
    if max_width <= 0.0 || label.is_empty() {
        return String::new();
    }
    let measure = |text: &str| ui.painter().layout_no_wrap(text.to_string(), menu_font(ui), Color32::PLACEHOLDER).size().x;
    if measure(label) <= max_width {
        return label.to_string();
    }
    let ellipsis = "…";
    let ellipsis_width = measure(ellipsis);
    if ellipsis_width > max_width {
        return String::new();
    }
    let budget = max_width - ellipsis_width;
    let mut out = String::new();
    for ch in label.chars() {
        out.push(ch);
        if measure(&out) > budget {
            out.pop();
            break;
        }
    }
    out.push_str(ellipsis);
    out
}

/// The one width a menu's rows share: its widest label plus the row's insets and letter column,
/// never less than `min`. Sizing each row to its own label would move the letter column.
pub fn menu_width(ui: &egui::Ui, labels: &[&str], min: f32) -> f32 {
    let font = menu_font(ui);
    let widest = labels
        .iter()
        .filter(|label| **label != "-")
        .map(|label| ui.painter().layout_no_wrap((*label).to_string(), font.clone(), Color32::PLACEHOLDER).size().x)
        .fold(0.0_f32, f32::max);
    (widest + MENU_TEXT_INSET + MENU_LETTER_ROOM + MENU_LETTER_RIGHT).max(min)
}

/// The one width every row of a menu with the icon and real-shortcut columns shares: its widest
/// label plus those columns' insets. Menus that show neither keep [`menu_width`] and their existing
/// geometry.
pub fn menu_width_with_columns(ui: &egui::Ui, labels: &[&str], icon_column: bool, min: f32) -> f32 {
    let font = menu_font(ui);
    let widest = labels
        .iter()
        .filter(|label| **label != "-")
        .map(|label| ui.painter().layout_no_wrap((*label).to_string(), font.clone(), Color32::PLACEHOLDER).size().x)
        .fold(0.0_f32, f32::max);
    let left = MENU_TEXT_INSET + if icon_column { MENU_ICON_ROOM } else { 0.0 };
    let right = MENU_SHORTCUT_RIGHT + MENU_SHORTCUT_COLUMN + MENU_SHORTCUT_GAP;
    (widest + left + right).max(min)
}

/// The width of the widest label in a menu, without the row's insets or columns.
pub fn menu_label_width(ui: &egui::Ui, labels: &[&str]) -> f32 {
    let font = menu_font(ui);
    labels
        .iter()
        .filter(|label| **label != "-")
        .map(|label| ui.painter().layout_no_wrap((*label).to_string(), font.clone(), Color32::PLACEHOLDER).size().x)
        .fold(0.0_f32, f32::max)
}

/// The width the real-shortcut column needs to show every shortcut whole, at the 11 px face the
/// column paints with.
pub fn menu_shortcut_text_width(ui: &egui::Ui, shortcuts: &[Option<&str>]) -> f32 {
    let font = crate::theme::ui_font(11.0);
    shortcuts
        .iter()
        .filter_map(|shortcut| *shortcut)
        .map(|shortcut| ui.painter().layout_no_wrap(shortcut.to_string(), font.clone(), Color32::PLACEHOLDER).size().x)
        .fold(0.0_f32, f32::max)
}

/// The width the shortcut column gets inside a menu whose inner width is `inner_width`: its full
/// width while the labels fit, otherwise the column gives way first (down to the widest shortcut,
/// so no binding is cut), and only then are labels ellipsized. The mnemonic letter column never
/// takes part in that trade.
pub fn menu_shortcut_column_width(inner_width: f32, label_width: f32, shortcut_min: f32, icon_column: bool) -> f32 {
    let fixed = MENU_TEXT_INSET + if icon_column { MENU_ICON_ROOM } else { 0.0 } + MENU_SHORTCUT_RIGHT + MENU_SHORTCUT_GAP;
    let floor = shortcut_min.min(MENU_SHORTCUT_COLUMN);
    (inner_width - fixed - label_width).clamp(floor, MENU_SHORTCUT_COLUMN)
}

/// One row of a context menu. Every menu in the app draws its rows through this, so a menu never
/// looks different from its neighbours: the label, the keyboard letter at the right edge, the
/// hover fill, the disabled ink. Drawn rather than built from a widget, because egui styles a menu
/// button differently inside its own menus (no frame) than in an `Area` (a bordered box): the row
/// must look the same in both hosts.
pub fn menu_row(ui: &mut egui::Ui, label: &str, accel: Option<char>, enabled: bool, selected: bool, width: f32) -> egui::Response {
    menu_entry(ui, label, accel, None, false, None, false, None, false, 0.0, enabled, selected, width)
}

/// One row of the cell context menu: [`menu_row`] plus an optional leading icon and a real keyboard
/// shortcut in its own column, left of the mnemonic letter. The shortcut column is always
/// reserved, and `icon_column` reserves the icon slot on every row of the menu, so labels share one
/// edge even when only a few rows carry an icon. Other menus keep [`menu_row`] and its geometry.
#[allow(clippy::too_many_arguments)]
pub fn menu_row_with_columns(
    ui: &mut egui::Ui,
    label: &str,
    accel: Option<char>,
    shortcut: Option<&str>,
    icon: Option<Icon>,
    icon_column: bool,
    enabled: bool,
    selected: bool,
    width: f32,
) -> egui::Response {
    menu_row_with_columns_fitted(ui, label, accel, shortcut, icon, icon_column, enabled, selected, width, MENU_SHORTCUT_COLUMN)
}

/// [`menu_row_with_columns`] with the shortcut column narrowed to fit a small window; labels that
/// no longer fit are ellipsized while the mnemonic letter column stays where it is.
#[allow(clippy::too_many_arguments)]
pub fn menu_row_with_columns_fitted(
    ui: &mut egui::Ui,
    label: &str,
    accel: Option<char>,
    shortcut: Option<&str>,
    icon: Option<Icon>,
    icon_column: bool,
    enabled: bool,
    selected: bool,
    width: f32,
    shortcut_width: f32,
) -> egui::Response {
    menu_entry(ui, label, accel, None, false, icon, icon_column, shortcut, true, shortcut_width, enabled, selected, width)
}

/// [`menu_row`] with the extra columns a menu may carry: check marks, icons and real shortcuts.
#[allow(clippy::too_many_arguments)]
fn menu_entry(
    ui: &mut egui::Ui,
    label: &str,
    accel: Option<char>,
    checked: Option<bool>,
    check_column: bool,
    icon: Option<Icon>,
    icon_column: bool,
    shortcut: Option<&str>,
    shortcut_column: bool,
    shortcut_width: f32,
    enabled: bool,
    selected: bool,
    width: f32,
) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, MENU_ROW_HEIGHT), sense);
    if enabled && (selected || resp.hovered()) {
        ui.painter().rect_filled(rect, 0.0, t.hover);
    }
    let ink = if enabled { t.text } else { t.text_disabled };
    let x = rect.left() + MENU_TEXT_INSET + if check_column { MENU_CHECK_ROOM } else { 0.0 } + if icon_column { MENU_ICON_ROOM } else { 0.0 };
    // A label wider than the menu (a runtime name, a longer translation) is ellipsized before the
    // letter column (or the shortcut column) rather than growing the row and taking the column
    // with it.
    let shortcut_room = shortcut_width.max(0.0);
    let has_shortcut_column = shortcut_column && shortcut_room > 0.0;
    let label_right = if has_shortcut_column {
        rect.right() - MENU_SHORTCUT_RIGHT - shortcut_room - MENU_SHORTCUT_GAP
    } else {
        rect.right() - MENU_LETTER_RIGHT - 8.0
    };
    let clip = Rect::from_min_max(pos2(x, rect.top()), pos2(label_right.max(x), rect.bottom()));
    let label_text: std::borrow::Cow<'_, str> = if shortcut_column {
        std::borrow::Cow::Owned(fit_menu_label(ui, label, (label_right - x).max(0.0)))
    } else {
        std::borrow::Cow::Borrowed(label)
    };
    let shown: &str = label_text.as_ref();
    let elided = shortcut_column && shown != label;
    ui.painter().with_clip_rect(clip).text(pos2(x, rect.center().y), Align2::LEFT_CENTER, shown, menu_font(ui), ink);
    if icon_column && let Some(icon) = icon {
        let at = pos2(rect.left() + MENU_TEXT_INSET + MENU_ICON_ROOM * 0.5, rect.center().y);
        crate::icons::paint(ui.painter(), Rect::from_center_size(at, vec2(14.0, 14.0)), icon, ink);
    }
    if check_column {
        let at = pos2(rect.left() + MENU_TEXT_INSET + 5.0, rect.center().y);
        if checked == Some(true) {
            ui.painter().add(egui::Shape::line(
                vec![pos2(at.x - 4.5, at.y + 0.2), pos2(at.x - 0.8, at.y + 3.6), pos2(at.x + 5.0, at.y - 3.6)],
                Stroke::new(1.6, ink),
            ));
        }
    }
    // The letter and the shortcut use the same inks: disabled rows keep the column full, a
    // highlighted row takes the label's ink, and the resting ink is the dim one.
    let hint_ink = if !enabled {
        t.text_disabled
    } else if selected || resp.hovered() {
        t.text
    } else {
        t.text_dim
    };
    if let Some(c) = accel {
        let at = pos2(rect.right() - MENU_LETTER_RIGHT, rect.center().y);
        ui.painter().text(at, Align2::RIGHT_CENTER, c.to_ascii_uppercase().to_string(), crate::theme::ui_font(11.0), hint_ink);
    }
    if has_shortcut_column && let Some(shortcut) = shortcut {
        let right = rect.right() - MENU_SHORTCUT_RIGHT;
        let left = right - shortcut_room;
        let clip = Rect::from_min_max(pos2(left, rect.top()), pos2(right + 1.0, rect.bottom()));
        ui.painter().with_clip_rect(clip).text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, shortcut, crate::theme::ui_font(11.0), hint_ink);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if elided { resp.on_hover_text(label) } else { resp }
}

/// The width [`check_row`] needs for `label` and nothing else: the tick column, the label, and the
/// clip every row keeps clear of its letter column. A row in a line with other controls (Select All
/// beside its count and the quick actions) is sized with this.
pub fn check_row_width(ui: &egui::Ui, label: &str) -> f32 {
    let text = ui.painter().layout_no_wrap(label.to_string(), menu_font(ui), Color32::PLACEHOLDER).size().x;
    MENU_TEXT_INSET + MENU_CHECK_ROOM + text + MENU_LETTER_RIGHT + 12.0
}

/// The width [`check_row`] needs for a label and a trailing detail together: "Select All" and the
/// number of values it covers. Sized this way the count sits one gap column after the words and no
/// further — a row measured for its label alone leaves the count in the menu's letter column, which
/// reads as a hole between the two.
pub fn check_row_width_with_detail(ui: &egui::Ui, label: &str, detail: &str) -> f32 {
    let measure = |text: &str| ui.painter().layout_no_wrap(text.to_string(), menu_font(ui), Color32::PLACEHOLDER).size().x;
    MENU_TEXT_INSET + MENU_CHECK_ROOM + measure(label) + 8.0 + measure(detail) + MENU_TEXT_INSET
}

/// A row that toggles one of several values, with an optional count at the right edge: the filter
/// menu's value list, and its Select All. The same row as every menu's — the tick column, the hover
/// fill, the shared height — with the tally the value's cell shows elsewhere on the sheet.
pub fn check_row(ui: &mut egui::Ui, label: &str, checked: bool, detail: Option<&str>, width: f32) -> egui::Response {
    // A check row keeps its tick column whether or not the tick is on, so the labels line up.
    let resp = menu_entry(ui, label, None, Some(checked), true, None, false, None, false, 0.0, true, false, width);
    if let Some(detail) = detail {
        let t = Tokens::get(ui.ctx());
        let at = pos2(resp.rect.right() - MENU_TEXT_INSET, resp.rect.center().y);
        ui.painter().text(at, Align2::RIGHT_CENTER, detail, crate::theme::ui_font(11.0), t.text_dim);
    }
    resp
}

/// A gallery's group heading: the light 12 px label over a block of swatches ("Light", "Medium",
/// "Dark", "Good, Bad and Neutral"). It carries the space above the block itself, so the first
/// block in a gallery is not indented away from the popup's edge.
pub fn gallery_section(ui: &mut egui::Ui, label: &str, first: bool) {
    if !first {
        ui.add_space(8.0);
    }
    let ink = Tokens::get(ui.ctx()).text_dim;
    ui.label(egui::RichText::new(tr(ui, label)).size(12.0).strong().color(ink));
    ui.add_space(3.0);
}

/// The ring a gallery swatch shows under the pointer: the orange the reference uses for a style
/// under consideration, distinct from the accent ring of the style in force.
const HOVER_RING: Color32 = Color32::from_rgb(0xE8, 0x7D, 0x2B);

/// One swatch in a gallery: a table style, a cell style, a border preset. The cell keeps the size
/// it is handed, paints its own content, and draws its own edge — a hairline when idle, the accent
/// ring when hovered, the accent-soft ring when it is the value in force.
///
/// The size is exact on purpose. A gallery laid out by egui's grid asks for its content twice, and
/// the headings painted in the first pass stay on screen where the second pass moved them.
pub fn gallery_cell(ui: &mut egui::Ui, size: Vec2, label: &str, current: bool, draw: impl FnOnce(&egui::Ui, Rect)) -> Response {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    draw(ui, rect);
    // The swatch is the control: a style gallery is a list of named styles, and a screen reader (or
    // a test) that cannot name them sees a block of colours. `selected` is the style in force, so
    // the same fact the ring draws is the one assistive tools get.
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, current, label));
    // Hover is the gallery's own orange, the one the reference rings a swatch with; the style in
    // force keeps the accent ring whether or not the pointer is on it, so the answer to "which one
    // am I using" is there before anything is hovered.
    let (stroke, pad) = if resp.hovered() {
        (Stroke::new(2.0, HOVER_RING), 1.0)
    } else if current {
        (Stroke::new(2.0, t.accent), 1.0)
    } else {
        (Stroke::new(1.0, t.input_border), 0.0)
    };
    ui.painter().rect_stroke(rect.expand(pad), 2.0, stroke, StrokeKind::Outside);
    resp
}

/// The rule between two groups of rows: as tall as a row, its hairline inset to the labels' block
/// (never edge to edge), with the breathing room either side the row height gives it.
pub fn menu_separator(ui: &mut egui::Ui, width: f32) {
    let t = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(width, MENU_ROW_HEIGHT), Sense::hover());
    let y = rect.center().y;
    ui.painter().line_segment([pos2(rect.left() + MENU_TEXT_INSET, y), pos2(rect.right() - MENU_TEXT_INSET, y)], Stroke::new(1.0, t.separator));
}

/// Where a right-click menu opens inside `bounds` for the cell it belongs to: below the cell
/// first, then above it, then beside it, and finally clamped into the window. The left edge follows
/// `anchor.x` (the pointer, or the cell's centre for Shift+F10) unless it has to move back into the
/// window. The returned rectangle is never taller than the room the chosen side leaves, so a menu
/// too tall for that room scrolls vertically instead of growing beyond it. `gap` is the air between
/// the menu and the cell.
pub fn place_menu(cell: Rect, anchor: Pos2, size: Vec2, bounds: Rect, gap: f32) -> Rect {
    let width = size.x.min(bounds.width()).max(0.0);
    let height = size.y.min(bounds.height()).max(0.0);
    let preferred_left = if anchor.x + width > bounds.right() { anchor.x - width } else { anchor.x };
    let left = preferred_left.clamp(bounds.left(), (bounds.right() - width).max(bounds.left()));
    let clamped_top = |y: f32, h: f32| y.clamp(bounds.top(), (bounds.bottom() - h).max(bounds.top()));

    // Below the cell: the preferred position.
    let below = cell.bottom() + gap;
    if below + height <= bounds.bottom() + 0.5 && below >= bounds.top() - 0.5 {
        return Rect::from_min_size(pos2(left, clamped_top(below, height)), vec2(width, height));
    }
    // Above the cell: the first retreat.
    let above = cell.top() - gap - height;
    if above >= bounds.top() - 0.5 && cell.top() - gap <= bounds.bottom() + 0.5 {
        return Rect::from_min_size(pos2(left, clamped_top(above, height)), vec2(width, height));
    }
    // Beside the cell: the second retreat, which keeps the cell's value uncovered.
    let side_y = clamped_top(cell.top(), height);
    let right = cell.right() + gap;
    if right >= bounds.left() - 0.5 && right + width <= bounds.right() + 0.5 {
        return Rect::from_min_size(pos2(right, side_y), vec2(width, height));
    }
    let left_side = cell.left() - gap - width;
    if left_side >= bounds.left() - 0.5 && left_side + width <= bounds.right() + 0.5 {
        return Rect::from_min_size(pos2(left_side, side_y), vec2(width, height));
    }
    // No side has room for the width: keep the cell uncovered where there is any vertical room,
    // and let the rows scroll within what is left.
    let below_space = (bounds.bottom() - below).max(0.0);
    let above_space = (cell.top() - gap - bounds.top()).max(0.0);
    if below_space.max(above_space) > 0.0 {
        if below_space >= above_space {
            let h = height.min(below_space);
            Rect::from_min_size(pos2(left, clamped_top(below, h)), vec2(width, h))
        } else {
            let h = height.min(above_space);
            Rect::from_min_size(pos2(left, clamped_top(cell.top() - gap - h, h)), vec2(width, h))
        }
    } else {
        Rect::from_min_size(pos2(left, bounds.top()), vec2(width, height))
    }
}

/// A row that opens a submenu: the same row as its siblings, with its arrow in the column outside
/// the keyboard letters. egui's own submenu machinery keeps the parent menu open while it is up.
///
/// `typed` is the letter typed while the menu is open this frame, if the host read one (see
/// [`typed_menu_letter`]). A letter that belongs to this row opens its submenu, as hovering the
/// row does, so the letter a row shows is never a letter that does nothing.
pub fn menu_submenu(
    ui: &mut egui::Ui,
    label: &str,
    accel: Option<char>,
    typed: Option<char>,
    enabled: bool,
    width: f32,
    content: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let resp = menu_row(ui, label, accel, enabled, false, width);
    menu_submenu_arrow(ui, resp.rect, enabled);
    // Two hosts, two mechanisms. Inside an egui menu (the sheet tab menu) `SubMenu` is the one
    // that keeps the parent open; the grid's object menu is a plain `Area`, where that bookkeeping
    // has no menu stack to hang from, so it uses a memory popup, which the object menu's
    // press-away dismissal already knows how to wait for.
    if enabled {
        if egui::containers::menu::is_in_menu(ui) {
            open_by_letter(ui, &resp, accel, typed);
            let _ = egui::containers::menu::SubMenu::new().show(ui, &resp, content);
        } else {
            let _ = egui::Popup::menu(&resp).align(egui::RectAlign::RIGHT_START).show(content);
        }
    }
    resp
}

/// The small right-pointing arrow a submenu row carries, in the column outside the keyboard
/// letters (see [`menu_submenu`]). The cell menu draws its rows itself (icon and shortcut
/// columns), so it paints the same arrow through here instead of forking the shape.
pub fn menu_submenu_arrow(ui: &egui::Ui, rect: Rect, enabled: bool) {
    let t = Tokens::get(ui.ctx());
    let at = pos2(rect.right() - MENU_ARROW_RIGHT, rect.center().y);
    ui.painter().add(egui::Shape::line(
        vec![pos2(at.x - 2.0, at.y - 3.5), pos2(at.x + 2.0, at.y), pos2(at.x - 2.0, at.y + 3.5)],
        Stroke::new(1.25, if enabled { t.text_dim } else { t.text_disabled }),
    ));
}

/// Makes the menu's open item follow a typed letter (see [`menu_submenu`]).
///
/// egui opens a submenu when its row is hovered or clicked and has no keyboard path, and the
/// pointer cannot be moved from inside a frame. So the row names itself as the menu's open item
/// instead, every frame from the letter until the pointer moves to another row: that is the rule
/// egui applies to a hovered row, and it closes the submenu when another row is hovered.
fn open_by_letter(ui: &mut egui::Ui, resp: &egui::Response, accel: Option<char>, typed: Option<char>) {
    use egui::containers::menu::{MenuState, SubMenu};
    let id = SubMenu::id_from_widget_id(resp.id);
    let flag = id.with("cella_letter_open");
    let pass = ui.ctx().cumulative_pass_nr();
    // The pass the letter was typed in, and where the pointer was then. A flag older than the
    // last pass belongs to a menu that has closed since: it must not open this one.
    let stored = ui.ctx().data(|d| d.get_temp::<(u64, Option<egui::Pos2>)>(flag));
    // The submenu needs a couple of passes to lay itself out (its first pass measures), and the
    // menu drops an open item that was not shown in the previous pass: the request has to outlive
    // that, so it stands for a handful of passes rather than one.
    let was_open = stored.is_some_and(|(at, _)| at.saturating_add(6) >= pass);
    let hit = accel.is_some() && typed == accel;
    // (Nothing that touches the context may run inside `from_ui`'s closure: it holds the context's
    // data lock.)
    let menu_id = MenuState::from_ui(ui, |_, stack| stack.unique_id);
    let root = ui.ctx().read_response(menu_id);
    let hover = ui.ctx().pointer_hover_pos();
    let in_menu = match (root, hover) {
        (Some(root), Some(at)) => ui.ctx().layer_id_at(at) == Some(root.layer_id) && root.rect.contains(at),
        _ => false,
    };
    // A pointer that has not moved since the letter is where the user left it, not a choice
    // against this row: a submenu opened from the keyboard stays open until the pointer goes to
    // another row, and egui then closes it as it closes a hovered one.
    let moved = stored.map(|(_, at)| at) != Some(hover);
    let elsewhere = in_menu && !hover.is_some_and(|at| resp.rect.contains(at)) && moved;
    if !hit && !(was_open && !elsewhere) {
        return;
    }
    ui.ctx().data_mut(|d| d.insert_temp(flag, (pass, hover)));
    // Both the menu and the submenu itself have to have been "shown" for the open item to survive
    // the next pass's clean-up.
    MenuState::mark_shown(ui.ctx(), id);
    MenuState::mark_shown(ui.ctx(), menu_id);
    MenuState::from_ui(ui, |state, _| state.open_item = Some(id));
}

/// One entry of a [`menu_list`]: `key` is the English label the letter comes from (`label` may be
/// translated), so a Chinese menu keeps the Latin keys WPS and Excel accept.
#[derive(Clone, Copy)]
pub struct MenuRow<'a> {
    pub label: &'a str,
    pub key: &'a str,
    pub enabled: bool,
    /// `Some` turns the row into a toggle and the whole menu into a check list: the tick column
    /// appears left of every label, and the rows that are on carry a tick.
    pub checked: Option<bool>,
}

impl<'a> MenuRow<'a> {
    pub fn new(label: &'a str, key: &'a str) -> Self {
        MenuRow { label, key, enabled: true, checked: None }
    }

    /// A toggle row for a menu that chooses among several independent options (the status bar's
    /// figures), drawn by the same row renderer as every action.
    pub fn checked(label: &'a str, key: &'a str, on: bool) -> Self {
        MenuRow { label, key, enabled: true, checked: Some(on) }
    }
}

/// Draw a menu's rows and report the index the user chose — a click, its letter, or the row Enter
/// is on (`nav`). Separators are rows whose label is "-". One implementation means the letters,
/// the hints and the disabled rows behave the same in every menu.
pub fn menu_list(ui: &mut egui::Ui, rows: &[MenuRow<'_>], nav: Option<usize>, width: f32) -> Option<usize> {
    menu_list_with(ui, rows, nav, width, |_, _, _| {})
}

/// [`menu_list`] for a host that needs each row as it is drawn: `on_row` is called with the row's
/// index, its response and the menu's own `Ui` after every action row (separators are skipped), so
/// the host can paint on that row — the ribbon's menus put a keytip badge there. The rows, their
/// letters and the index returned are [`menu_list`]'s.
pub fn menu_list_with(
    ui: &mut egui::Ui,
    rows: &[MenuRow<'_>],
    nav: Option<usize>,
    width: f32,
    mut on_row: impl FnMut(usize, &egui::Response, &mut egui::Ui),
) -> Option<usize> {
    let keys: Vec<&str> = rows.iter().map(|r| r.key).collect();
    let labels: Vec<&str> = rows.iter().map(|r| r.label).collect();
    let letters = menu_letters(&keys);
    let typed = typed_menu_letter(ui);
    let check_column = rows.iter().any(|r| r.checked.is_some());
    // A check list needs the tick column on top of the letter column, or the widest label would
    // run under its own tick.
    let width = menu_width(ui, &labels, width) + if check_column { MENU_CHECK_ROOM } else { 0.0 };
    let mut chosen = None;
    for (i, row) in rows.iter().enumerate() {
        if row.label == "-" {
            menu_separator(ui, width);
            continue;
        }
        let accel = letters.get(i).copied().flatten();
        let hit = row.enabled && typed.is_some() && typed == accel;
        let resp = menu_entry(ui, row.label, accel, row.checked, check_column, None, false, None, false, 0.0, row.enabled, nav == Some(i), width);
        on_row(i, &resp, ui);
        if chosen.is_none() && row.enabled && (resp.clicked() || hit) {
            chosen = Some(i);
        }
    }
    chosen
}

/// One row of a list that picks a single value — a combo box's dropdown, where typing filters, so
/// there is no letter column. It is [`menu_row`]'s row (same height, same inset, same hover fill)
/// with two additions: `current`, the value the list is on, keeps the accent-soft fill whenever
/// nothing else is highlighted; and `detail` is a second column, right-aligned in the dim ink, for
/// a preview. The keyboard or pointer highlight (`selected`) is drawn over the current row, since
/// that is the row Enter would pick. Every row's ink is the body text ink, the current one
/// included: the fill says which row is current, never the colour of the text.
pub fn list_row(ui: &mut egui::Ui, label: &str, detail: Option<&str>, current: bool, selected: bool, width: f32) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let enabled = ui.is_enabled();
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, MENU_ROW_HEIGHT), sense);
    if enabled && (selected || resp.hovered()) {
        ui.painter().rect_filled(rect, 0.0, t.hover);
    } else if current {
        ui.painter().rect_filled(rect, 0.0, t.accent_soft);
    }
    let ink = if enabled { t.text } else { t.text_disabled };
    let x = rect.left() + MENU_TEXT_INSET;
    // The list's right inset is the label's inset: with no letter column the text runs to it.
    let right = rect.right() - MENU_TEXT_INSET;
    // A preview's right edge is the row's own, so the previews line up down the list; the label
    // gives way before it, the way a menu label gives way before the letter column.
    let detail_width = detail.map(|d| ui.painter().layout_no_wrap(d.to_string(), menu_font(ui), Color32::PLACEHOLDER).size().x).unwrap_or(0.0);
    let label_right = if detail.is_some() { (right - detail_width - MENU_TEXT_INSET).max(x) } else { right };
    let clip = Rect::from_min_max(pos2(x, rect.top()), pos2(label_right, rect.bottom()));
    ui.painter().with_clip_rect(clip).text(pos2(x, rect.center().y), Align2::LEFT_CENTER, label, menu_font(ui), ink);
    if let Some(detail) = detail {
        let clip = Rect::from_min_max(pos2(x, rect.top()), pos2(right, rect.bottom()));
        let detail_ink = if enabled { t.text_dim } else { t.text_disabled };
        ui.painter().with_clip_rect(clip).text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, detail, menu_font(ui), detail_ink);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

/// Width of the widest label in a command-search result set, for one shared name column across
/// all rows. Measured in the same face the rows paint with.
pub fn search_label_width(ui: &egui::Ui, labels: &[&str]) -> f32 {
    let font = menu_font(ui);
    labels.iter().map(|label| ui.painter().layout_no_wrap((*label).to_string(), font.clone(), Color32::PLACEHOLDER).size().x).fold(0.0_f32, f32::max)
}

/// A narrow string that fits `max_width` in `font`, with a trailing ellipsis when it has to give
/// way. Shared by the search row's name, path, shortcut and reason columns.
fn fit_search_text(ui: &egui::Ui, text: &str, max_width: f32, font: &egui::FontId) -> String {
    if max_width <= 0.0 || text.is_empty() {
        return String::new();
    }
    let measure = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), Color32::PLACEHOLDER).size().x;
    if measure(text) <= max_width {
        return text.to_string();
    }
    let ellipsis = "…";
    let ew = measure(ellipsis);
    if ew > max_width {
        return String::new();
    }
    let budget = max_width - ew;
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if measure(&out) > budget {
            out.pop();
            break;
        }
    }
    out.push_str(ellipsis);
    out
}

/// The air between a search row's text columns.
const SEARCH_ROW_GAP: f32 = 12.0;

/// Which selection-applicability tag a narrow search row paints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SearchMarkerFit {
    /// The normal-width selection sentence.
    Normal,
    /// The short tag that fits when the sentence does not.
    Short,
}

/// The horizontal slots of one search row, measured from the row's text inset.
#[derive(Clone, Copy, Debug)]
struct SearchRowColumns {
    label_room: f32,
    show_shortcut: bool,
    content_right: f32,
    marker_left: Option<f32>,
    marker_fit: Option<SearchMarkerFit>,
    path_right: f32,
}

/// Split a search row's available text width into its columns. The shared name column and a real
/// shortcut keep their room first; the selection marker uses its normal-width sentence when that
/// fits whole, falls back to its short tag, and is omitted rather than clipped when neither fits.
/// The path gives way before either column is cut.
fn search_row_columns(
    available: f32,
    label_col: f32,
    has_shortcut: bool,
    shortcut_room: f32,
    marker_normal_room: f32,
    marker_short_room: f32,
) -> SearchRowColumns {
    let label_col = label_col.max(0.0).min(available);
    // The name wins over the shortcut when the row is too narrow for both. With room for the
    // name column and the shortcut, the path takes whatever is left and may ellipsize.
    let show_shortcut = has_shortcut && shortcut_room > 0.0 && label_col + SEARCH_ROW_GAP + shortcut_room < available;
    let content_right = if show_shortcut { available - shortcut_room - SEARCH_ROW_GAP } else { available };
    let label_room = label_col.min(content_right.max(0.0));
    let fits = |room: f32| room > 0.0 && label_room + SEARCH_ROW_GAP + room <= content_right;
    let (marker_left, marker_fit) = if fits(marker_normal_room) {
        (Some((content_right - marker_normal_room).max(0.0)), Some(SearchMarkerFit::Normal))
    } else if fits(marker_short_room) {
        (Some((content_right - marker_short_room).max(0.0)), Some(SearchMarkerFit::Short))
    } else {
        (None, None)
    };
    let path_right = marker_left.map_or(content_right, |left| (left - SEARCH_ROW_GAP).max(0.0));
    SearchRowColumns { label_room, show_shortcut, content_right, marker_left, marker_fit, path_right }
}

/// One result row of the command search: the action name, its menu path, a real platform
/// shortcut, an optional selection-applicability marker (normal-width sentence, short fallback tag
/// and complete accessible/tooltip sentence), and (when unavailable) the reason. It shares
/// `list_row`'s 20 px row, insets, fills and button semantics. The whole description rides in the
/// accessible description and the tooltip so an elided path is still readable from the keyboard
/// or a screen reader.
#[allow(clippy::too_many_arguments)]
pub fn search_row(
    ui: &mut egui::Ui,
    label: &str,
    label_width: f32,
    path: Option<&str>,
    shortcut: Option<&str>,
    // `(normal-width visible sentence, short visible fallback, complete accessible/tooltip
    // sentence)` for an applicable command. Deliberately a plain painted tag, not a widget: it
    // adds no focus stop and only `enabled` rows draw it.
    marker: Option<(&str, &str, &str)>,
    enabled: bool,
    reason: Option<&str>,
    selected: bool,
    width: f32,
) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, MENU_ROW_HEIGHT), sense);
    if selected || (enabled && resp.hovered()) {
        ui.painter().rect_filled(rect, 0.0, t.hover);
    }
    let ink = if enabled { t.text } else { t.text_disabled };
    let dim = if enabled { t.text_dim } else { t.text_disabled };
    let x = rect.left() + MENU_TEXT_INSET;
    let right = rect.right() - MENU_TEXT_INSET;
    let available = (right - x).max(0.0);
    let gap = SEARCH_ROW_GAP;
    let label_font = menu_font(ui);
    let small_font = crate::theme::ui_font(11.0);
    let marker = marker.filter(|_| enabled);
    let marker_normal_room =
        marker.map_or(0.0, |(normal, _, _)| ui.painter().layout_no_wrap(normal.to_string(), small_font.clone(), Color32::PLACEHOLDER).size().x);
    let marker_short_room =
        marker.map_or(0.0, |(_, short, _)| ui.painter().layout_no_wrap(short.to_string(), small_font.clone(), Color32::PLACEHOLDER).size().x);
    let shortcut = if enabled { shortcut.filter(|s| !s.trim().is_empty()) } else { None };
    let shortcut_room =
        shortcut.map(|s| ui.painter().layout_no_wrap(s.to_string(), small_font.clone(), Color32::PLACEHOLDER).size().x).unwrap_or(0.0);
    let label_col = label_width.max(0.0);
    let columns = search_row_columns(available, label_col, shortcut.is_some(), shortcut_room, marker_normal_room, marker_short_room);
    let reason = reason.map(str::trim).filter(|s| !s.is_empty());
    if enabled {
        let label_room = columns.label_room;
        let content_right = x + columns.content_right;
        let marker_left = columns.marker_left.map(|left| x + left);
        let clip = Rect::from_min_max(pos2(x, rect.top()), pos2(x + label_room, rect.bottom()));
        let shown = fit_search_text(ui, label, label_room, &label_font);
        ui.painter().with_clip_rect(clip).text(pos2(x, rect.center().y), Align2::LEFT_CENTER, shown, label_font.clone(), ink);

        // The path gives way to the marker; only when the shared label column would leave no
        // visible path does a marked row start its path at its own label's end inside that
        // column's unused tail. Unmarked rows, and rows whose marker does not fit whole, keep
        // the shared layout.
        let path_right = x + columns.path_right;
        let shared_path_left = x + label_room + gap;
        let mut path_left = shared_path_left;
        if marker_left.is_some() {
            let shared_visible = path.filter(|p| !p.is_empty()).is_some_and(|path| {
                let path_room = path_right - shared_path_left;
                path_room > 0.0 && fit_search_text(ui, path, path_room, &label_font).chars().any(|ch| ch != '…')
            });
            if !shared_visible {
                let label_px = ui.painter().layout_no_wrap(label.to_string(), label_font.clone(), Color32::PLACEHOLDER).size().x;
                path_left = (x + label_px.min(label_col) + gap).min(shared_path_left);
            }
        }
        if let Some(path) = path.filter(|p| !p.is_empty())
            && path_left < path_right
        {
            let path_room = path_right - path_left;
            let clip = Rect::from_min_max(pos2(path_left, rect.top()), pos2(path_right, rect.bottom()));
            let shown = fit_search_text(ui, path, path_room, &label_font);
            ui.painter().with_clip_rect(clip).text(pos2(path_left, rect.center().y), Align2::LEFT_CENTER, shown, label_font.clone(), dim);
        }
        if let Some((normal, short, _)) = marker
            && let Some(left) = marker_left
            && let Some(fit) = columns.marker_fit
        {
            let tag = match fit {
                SearchMarkerFit::Normal => normal,
                SearchMarkerFit::Short => short,
            };
            let clip = Rect::from_min_max(pos2(left, rect.top()), pos2(content_right, rect.bottom()));
            ui.painter().with_clip_rect(clip).text(pos2(content_right, rect.center().y), Align2::RIGHT_CENTER, tag, small_font.clone(), t.accent);
        }
    } else {
        let reason_w = reason.map(|r| ui.painter().layout_no_wrap(r.to_string(), small_font.clone(), Color32::PLACEHOLDER).size().x).unwrap_or(0.0);
        let reserved_reason = reason_w.min(available * 0.45);
        let label_room = label_col.min((available - gap - reserved_reason).max(0.0));
        let clip = Rect::from_min_max(pos2(x, rect.top()), pos2(x + label_room, rect.bottom()));
        let shown = fit_search_text(ui, label, label_room, &label_font);
        ui.painter().with_clip_rect(clip).text(pos2(x, rect.center().y), Align2::LEFT_CENTER, shown, label_font.clone(), ink);
        let after_label = (x + label_room + gap).min(right);
        let reason_room = (right - after_label).max(0.0);
        let shown_reason = reason.map(|reason| fit_search_text(ui, reason, reason_room, &small_font)).unwrap_or_default();
        let reason_w = if shown_reason.is_empty() {
            0.0
        } else {
            ui.painter().layout_no_wrap(shown_reason.clone(), small_font.clone(), Color32::PLACEHOLDER).size().x
        };
        if let Some(path) = path.filter(|p| !p.is_empty()) {
            let path_right = if reason_w > 0.0 { (right - reason_w - gap).max(after_label) } else { right };
            let path_room = path_right - after_label;
            if path_room > 0.0 {
                let clip = Rect::from_min_max(pos2(after_label, rect.top()), pos2(path_right, rect.bottom()));
                let shown = fit_search_text(ui, path, path_room, &label_font);
                ui.painter().with_clip_rect(clip).text(pos2(after_label, rect.center().y), Align2::LEFT_CENTER, shown, label_font.clone(), dim);
            }
        }
        if !shown_reason.is_empty() && reason_room > 0.0 {
            let clip = Rect::from_min_max(pos2(after_label, rect.top()), pos2(right, rect.bottom()));
            ui.painter().with_clip_rect(clip).text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, shown_reason, small_font.clone(), t.text_dim);
        }
    }
    if columns.show_shortcut
        && let Some(shortcut) = shortcut
    {
        let left = right - shortcut_room;
        let clip = Rect::from_min_max(pos2(left, rect.top()), pos2(right, rect.bottom()));
        ui.painter().with_clip_rect(clip).text(pos2(right, rect.center().y), Align2::RIGHT_CENTER, shortcut, small_font.clone(), dim);
    }
    let mut detail = String::new();
    if let Some(path) = path.filter(|p| !p.is_empty()) {
        detail.push_str(path);
    }
    if let Some(shortcut) = shortcut {
        if !detail.is_empty() {
            detail.push_str(" · ");
        }
        detail.push_str(shortcut);
    }
    if let Some(reason) = reason {
        if !detail.is_empty() {
            detail.push_str(" · ");
        }
        detail.push_str(reason);
    }
    if let Some((_, _, full_marker)) = marker {
        if !detail.is_empty() {
            detail.push_str(" · ");
        }
        detail.push_str(full_marker);
    }
    let full = (!detail.is_empty()).then(|| format!("{label} — {detail}"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    // Set the selectable-row state directly: `WidgetInfo::selected` writes a toggle's pressed
    // state, which assistive technology reads as an on/off switch.
    ui.ctx().accesskit_node_builder(resp.id, |node| {
        node.set_selected(selected);
        if let Some(full) = &full {
            node.set_description(full.clone());
        }
    });
    match full {
        Some(full) => resp.on_hover_text(full),
        None => resp,
    }
}

#[cfg(test)]
mod search_layout_tests {
    use super::{SearchMarkerFit, search_row_columns};

    #[test]
    fn wide_rows_show_the_selection_sentence_and_narrow_rows_fall_back_to_the_short_tag() {
        // Wide: the normal-width selection sentence fits whole, before the real shortcut.
        let wide = search_row_columns(420.0, 150.0, true, 30.0, 115.0, 38.0);
        assert!(wide.show_shortcut);
        assert!((wide.label_room - 150.0).abs() < 0.01);
        assert_eq!(wide.marker_fit, Some(SearchMarkerFit::Normal));
        let marker_left = wide.marker_left.expect("the selection sentence fits whole");
        assert!((wide.path_right - (marker_left - 12.0)).abs() < 0.01, "the path stops a gap before the marker");
        assert_eq!(wide.content_right, 378.0);

        // Narrower: the sentence no longer fits, but the short tag does; the path has already
        // given way and the name/shortcut columns stay intact.
        let short = search_row_columns(280.0, 150.0, true, 30.0, 115.0, 38.0);
        assert!(short.show_shortcut, "the real shortcut survives the marker degradation");
        assert_eq!(short.label_room, 150.0, "the shared name column is not squeezed");
        assert_eq!(short.marker_fit, Some(SearchMarkerFit::Short));
        assert_eq!(short.path_right, 188.0);

        // Narrowest: even the short tag cannot fit whole, so it is omitted rather than clipped.
        let none = search_row_columns(220.0, 150.0, true, 30.0, 115.0, 38.0);
        assert!(none.show_shortcut);
        assert_eq!(none.label_room, 150.0);
        assert_eq!(none.marker_fit, None);
        assert!(none.marker_left.is_none(), "no marker is painted when it cannot fit whole");
        assert_eq!(none.path_right, 178.0);
    }
}
