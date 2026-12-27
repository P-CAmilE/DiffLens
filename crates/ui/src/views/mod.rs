//! Every view, as functions that draw the app state and change it directly.
//!
//! The upper row holds files, local changes and the viewer. The lower row holds Git history
//! and terminals, with one status bar below both. Popups and menus sit above the workspace.

mod branch_picker;
mod caption;
pub mod components;
mod dialog;
mod file_tree;
mod git_graph;
mod menu;
mod popups;
mod project_tabs;
mod group_panel;
mod layout_switches;
mod workspace;
mod project_panel;
mod commit_panel;
mod sidebar;
mod terminal_panel;
mod themes;
mod viewer_panel;

pub use components::ViewState;

use crate::theme::radii;
use crate::app::App;
use crate::geom::{Color, Rect, Size};
use crate::layout::{self, Axis, Region};
use crate::paint::{Overflow, Weight};
use crate::platform::Platform;
use crate::ui::{layer, Align, Id, Ui};
use crate::widgets::splitter_clicks;

/// Width of the Project panel's range, as on the Mac.
pub const LIST_RANGE: (f32, f32) = (236.0, 620.0);

pub fn root(app: &mut App, ui: &mut Ui, platform: &mut dyn Platform) {
    if app.avatar_web.is_none() {
        app.avatar_web = Some(platform.http_bytes().map(|fetch| (fetch, platform.waker())));
    }
    if app.ai_web.is_none() {
        app.ai_web = Some(crate::app::ai_actions::AiWeb { post: platform.http_post(), keys: platform.key_store() });
    }
    let mut vs = std::mem::take(&mut app.views);
    app.ensure_something_shows();
    menu::menu_keys(app, ui);
    let t = ui.theme;
    let bounds = ui.bounds();
    let background = t.workspace_background();
    ui.fill(bounds, background);
    let caption = platform.caption_buttons();
    let caption_w = if caption { caption::BUTTON_W * 3.0 } else { 0.0 };
    let (leading, native_height, menu_width) = platform.title_bar_insets();
    let mut content = bounds;
    let title = content.take_top(caption::bar_height(ui).max(native_height));
    // The split line occupies one pixel. Match both outer margins to the gap.
    let inset = t.s(2.0);
    let left = leading + 2.0 * inset + 1.0;
    let right = title.right() - caption_w;
    let available = (right - left - menu_width - 12.0).max(0.0);
    let inline = platform.inline_title_row(title.h, app.settings.ui_font_size);
    let h = inline.map_or(t.s(27.0), |row| row.height);
    let y = inline.map_or_else(|| ((title.h + inset - h) / 2.0).round(), |row| row.center_y - h / 2.0);
    let controls = Rect::new(left, title.y + y, available, h);
    let end = sidebar::selectors(app, &mut vs, ui, controls, inline) + t.s(8.0);
    vs.title_space = Rect::new(end, title.y, (right - end).max(0.0), title.h);
    let status = content.take_bottom(t.s(30.0));
    content = content.inset_xy(inset + 1.0, 0.0);
    app.tabs_height = if app.uses_tabs() { project_tabs::height(ui) } else { 0.0 };
    if app.tabs_height > 0.0 {
        project_tabs::tab_bar(app, &mut vs, ui, platform, content.take_top(app.tabs_height));
    }

    // The parts that show, where the floor plan puts them (#43).
    // The viewer's header is as tall as the interface is big (#99): `viewer_panel` takes it, and the line under it.
    let project = app.current_project().map(|p| p.id);
    if project.is_some() && !app.needs_missing_git() {
        app.sync_git_graph();
    }
    let layout = workspace::arrange(app, bounds.w, content, t.s(38.0) + 1.0);
    // Maximized (or on its way there and back), the terminal panel is drawn over everything else, after it.
    let over = project.is_some() && app.maximized_panel().is_none() && (app.terminals.maximized || app.terminals.motion.is_some());
    if layout.rect(Region::Terminal).is_none() && !over {
        app.terminals.pane_rects.clear();
        app.terminals.dragging_divider = false;
    }
    for (region, rect) in layout.rects.clone() {
        if region == Region::Terminal && over { continue; }
        let rect = rect.inset(inset);
        ui.fill(rect, t.panel);
        let tabs = app.combined_sidebar && matches!(region, Region::Sidebar | Region::List);
        let prefix = if tabs { workspace::tab_width(ui, rect) } else { 0.0 };
        ui.clipped(rect, |ui| match region {
            Region::Sidebar => sidebar::sidebar(app, &mut vs, ui, platform, rect),
            Region::List => match app.group_in_view() {
                Some(folder) => group_panel::group_panel(app, &mut vs, ui, platform, folder, rect, prefix),
                None => project_panel::project_panel(app, &mut vs, ui, platform, rect, prefix),
            },
            Region::Viewer if app.needs_missing_git() => sidebar::git_missing(app, ui, platform, rect),
            // A file opened on its own shows in the welcome's place too.
            Region::Viewer if project.is_some() || app.viewer.loose => viewer_panel::viewer_panel(app, &mut vs, ui, platform, rect),
            Region::Viewer => sidebar::welcome(app, ui, platform, rect),
            Region::Graph => {
                ui.fill(rect, t.panel);
                if app.popup != Some(crate::app::Popup::GitGraph) && !app.graph_under_dialog {
                    git_graph::docked(app, &mut vs, ui, platform, rect);
                }
            }
            Region::Terminal => {
                if let Some(project) = project {
                    terminal_panel::terminal_panel(app, ui, platform, rect, project);
                }
            }
        });
        if tabs { workspace::tabs(app, ui, rect, region, prefix); }
        if tabs || region == Region::Sidebar { workspace::layout_button(app, ui, rect, tabs); }
        round_corners(ui, rect, background);
    }

    // Over the panels' edges, so a drag there resizes rather than selects. The drag starts from the length on screen,
    // which a small window may have made shorter than the one kept.
    for d in layout.dividers.clone().into_iter().filter(|_| !over) {
        let key = d.key;
        let vertical = d.axis == Axis::Row;
        let rect = if vertical { Rect::new(d.line.x - 3.0, d.line.y, 7.0, d.line.h) } else { Rect::new(d.line.x, d.line.y - 4.0, d.line.w, 9.0) };
        let id = Id::new("split").with(d.key.name());
        let hot = ui.is_hovered(id) || ui.st.is_active(id);
        if hot || !vertical {
            let c = d.line.center();
            let (w, h) = if vertical { (3.0, t.s(34.0)) } else { (t.s(34.0), 3.0) };
            let grip = Rect::new(c.x - w / 2.0, c.y - h / 2.0, w, h);
            ui.round(grip, radii::GRIP, if hot { t.text2 } else { t.text3.alpha(0.55) });
        }
        let mut value = d.length;
        let (done, reset) = splitter_clicks(ui, id, rect, vertical, &mut value, d.least, d.most, d.sign);
        if reset || (value - d.length).abs() >= 0.5 {
            let width = value.clamp(key.range().0, key.range().1);
            if app.combined_sidebar && key == layout::SizeKey::ListWidth {
                app.settings.combined_width = (!reset).then_some(width);
            } else {
                *app.settings.sizes.get_mut(key) = if reset { key.default_value() } else { width };
            }
        }
        if done || reset {
            app.settings.save();
        }
    }

    if let Some(project) = project.filter(|_| over) {
        // From its place to the whole window (below the tabs), or back; with no place to come from, it is simply there.
        let docked = layout.rect(Region::Terminal).unwrap_or(content);
        let k = app.terminals.maximized_amount();
        let lerp = |a: f32, b: f32| a + (b - a) * k;
        let rect = Rect::new(lerp(docked.x, content.x), lerp(docked.y, content.y), lerp(docked.w, content.w), lerp(docked.h, content.h)).snapped(ui.painter.scale());
        let rect = rect.inset(inset);
        if k < 1.0 {
            ui.painter.shadow(rect, t.radii.terminal_shadow, t.s(18.0), Color::BLACK.alpha(0.25 * k.min(1.0 - k) * 2.0));
        }
        ui.clipped(rect, |ui| terminal_panel::terminal_panel(app, ui, platform, rect, project));
        round_corners(ui, rect, background);
    }

    git_graph::status(app, ui, status);
    if caption {
        caption::caption_buttons(app, ui, platform);
    }
    if menu_width > 0.0 {
        ui.painter.begin_overlays();
    }
    project_tabs::all_projects(app, &mut vs, ui, platform);
    branch_picker::show(app, &mut vs, ui, platform);
    popups::popups(app, &mut vs, ui, platform);
    menu::menu(app, ui);
    toast(app, ui);
    if app.drop_targeted {
        // Over a terminal, the paths are typed there: that terminal lights up. Anywhere else they are added as projects.
        let mouse = ui.mouse();
        match app.terminals.pane_rects.iter().find(|(_, r)| r.contains(mouse)) {
            Some((_, pane)) => {
                ui.fill(*pane, t.accent.alpha(0.06));
                ui.painter.stroke_rect(pane.inset(1.0), 2.0, t.accent);
            }
            None => {
                let r = bounds.inset(10.0);
                ui.round(r, t.radii.outline, t.accent.alpha(0.08));
                ui.painter.stroke_round_rect(r.inset(1.5), t.radii.outline, 3.0, t.accent);
            }
        }
    }
    vs.end_frame();
    app.views = vs;
}

/// The canvas, terminal and scrolling lists paint to a rectangular clip. Mask just
/// the four corners so their own backgrounds and scrollbars meet the same curve.
fn round_corners(ui: &mut Ui, rect: Rect, color: Color) {
    let r = ui.theme.panel_radius().min(rect.w * 0.5).min(rect.h * 0.5);
    if r <= 0.0 { return; }
    let at = crate::paint::Placement { offset: rect.origin(), scale: 1.0 };
    corner_paths(rect.size(), r, |path| ui.painter.fill_path(path, at, color));
}

// CPUI sizes its coverage mask to the bounding box of a path. Combining the
// corners would allocate and clear a mask as large as the entire panel.
fn corner_paths(size: Size, r: f32, mut draw: impl FnMut(&crate::paint::VectorPath)) {
    use crate::geom::Point;
    use crate::paint::VectorPath;
    let k = r * 0.44771525;
    let mut path = VectorPath::new();
    for (x, dx) in [(0.0, 1.0), (size.w, -1.0)] {
        for (y, dy) in [(0.0, 1.0), (size.h, -1.0)] {
            path.cmds.clear();
            path.move_to(x, y).line_to(x + dx * r, y)
                .cubic_to(Point::new(x + dx * k, y), Point::new(x, y + dy * k), Point::new(x, y + dy * r)).close();
            draw(&path);
        }
    }
}

/// The capsule at the bottom. Only a toast with a button takes clicks; a plain one never gets in the way.
fn toast(app: &mut App, ui: &mut Ui) {
    let Some(toast) = &app.toast else { return };
    let t = ui.theme;
    let text_font = t.font_w(12.5, Weight::Medium);
    let action_font = t.font_w(12.5, Weight::Semibold);
    let bounds = ui.bounds();
    let max_text = (bounds.w * 0.7).min(t.s(640.0));
    let text_w = ui.text_width(&toast.text, text_font).min(max_text).ceil();
    let action_w = toast.action.as_ref().map(|a| ui.text_width(&a.title, action_font).ceil() + t.s(12.0)).unwrap_or(0.0);
    let pad = t.s(14.0);
    let h = t.s(32.0);
    let w = pad * 2.0 + text_w + action_w;
    let rect = Rect::new((bounds.w - w) / 2.0, bounds.bottom() - t.s(28.0) - h, w, h).snapped(ui.painter.scale());
    let text = toast.text.clone();
    let action_title = toast.action.as_ref().map(|a| a.title.clone());
    let mut fire = false;
    ui.with_layer(layer::DIALOG, |ui| {
        ui.painter.shadow(rect, radii::pill(h), t.s(12.0), t.shadow);
        ui.round(rect, radii::pill(h), t.elevated);
        ui.painter.stroke_round_rect(rect.inset(0.5), radii::pill(h), 1.0, t.hairline);
        ui.label_with(Rect::new(rect.x + pad, rect.y, text_w + 1.0, h), &text, text_font, t.text, Align::Left, Overflow::Ellipsis);
        if let Some(title) = action_title {
            let b = Rect::new(rect.x + pad + text_w + t.s(6.0), rect.y, action_w, h);
            let r = ui.interact(Id::new("toast-action"), b);
            let color = if r.hovered { t.accent.lerp(t.text, 0.2) } else { t.accent };
            ui.label_with(b, &title, action_font, color, Align::Center, Overflow::Clip);
            if r.clicked {
                fire = true;
            }
        }
    });
    if fire {
        if let Some(action) = app.toast.take().and_then(|t| t.action) {
            (action.handler)(app);
        }
    }
}

/// A centred notice with a big glyph, a title, a line of detail and buttons under it (welcome, Git missing).
pub(crate) fn notice_layout(ui: &mut Ui, area: Rect, title: &str, detail: &str, buttons_h: f32) -> (Rect, f32) {
    let t = ui.theme;
    let title_font = t.font_w(22.0, Weight::Semibold);
    let mut style = crate::paint::TextStyle::new(t.font(13.0));
    style.max_width = Some(t.s(420.0).min(area.w - t.s(40.0)).max(100.0));
    style.overflow = Overflow::Wrap;
    let detail_layout = ui.text_layout(detail, style);
    let glyph = t.s(54.0);
    let title_h = t.s(30.0);
    let d = detail_layout.size();
    let total = glyph + t.s(18.0) + title_h + t.s(6.0) + d.h + t.s(18.0) + buttons_h;
    let top = area.y + ((area.h - total) / 2.0).max(t.s(20.0));
    let glyph_rect = Rect::new(area.center().x - glyph / 2.0, top, glyph, glyph);
    let y = top + glyph + t.s(18.0);
    ui.label_with(Rect::new(area.x, y, area.w, title_h), title, title_font, t.text, Align::Center, Overflow::Ellipsis);
    let y = y + title_h + t.s(6.0);
    let size = Size::new(d.w, d.h);
    ui.draw_layout(&detail_layout, Rect::new(area.center().x - size.w / 2.0, y, size.w, size.h), t.text2, Align::Left);
    (glyph_rect, y + d.h + t.s(18.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Point;
    use crate::paint::PathCmd::*;

    #[test]
    fn each_corner_mask_is_bounded_by_the_radius() {
        for size in [Size::new(1686.0, 976.0), Size::new(1.0, 2.0)] {
            let r = 8.0_f32.min(size.w * 0.5).min(size.h * 0.5);
            let mut corners = vec![Point::new(0.0, 0.0), Point::new(size.w, 0.0),
                Point::new(0.0, size.h), Point::new(size.w, size.h)];
            corner_paths(size, r, |path| {
                let [MoveTo(origin), LineTo(a), CubicTo(b, c, d), Close] = path.cmds.as_slice() else {
                    panic!("expected a single corner");
                };
                assert!(corners.contains(origin));
                corners.retain(|p| p != origin);
                for p in [a, b, c, d] {
                    assert!((p.x - origin.x).abs() <= r && (p.y - origin.y).abs() <= r);
                }
            });
            assert!(corners.is_empty());
        }
    }
}
