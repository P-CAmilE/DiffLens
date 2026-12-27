//! Resolve automatic choices for this frame. Never persist a temporary window size.
use crate::theme::radii;
use crate::app::{ids, App};
use crate::core::lang::l;
use crate::geom::Rect;
use crate::icons::Icon;
use crate::layout::{self, Preset, Region, Solution};
use crate::paint::{Overflow, Weight};
use crate::ui::{Align, Id, Ui};
use crate::widgets::icon_button;

pub(super) fn arrange(app: &mut App, width: f32, content: Rect, header: f32) -> Solution {
    use Region::*;
    let mut shown = app.shown_regions();
    let mut sizes = app.settings.sizes;
    if app.current_project().is_none() || app.needs_missing_git() {
        shown.retain(|r| *r != Sidebar);
    }
    let zoom = app.maximized_panel();
    let combined = (shown.contains(&Sidebar) || zoom.is_some() && app.sidebar_visible)
        && (app.settings.layout == Preset::Combined || (app.settings.layout == Preset::Standard && width < 1600.0));
    if combined && zoom.is_none() {
        let target = app.focus_request.or(if app.combined_sidebar { None } else { app.focus });
        if target == Some(ids::tree()) || target == Some(Id::new("tree-filter")) {
            app.files_tab = true;
            app.navigation_collapsed = false;
        } else if target.is_some_and(|id| id == ids::commit_message() || id == ids::list()) {
            app.files_tab = false;
            app.navigation_collapsed = false;
        }
        if !app.viewer_visible { app.navigation_collapsed = false; }
        // Solve both tabs as one list slot, with its own saved width and a single divider.
        shown.retain(|r| !matches!(r, Sidebar | List));
        if !app.navigation_collapsed { shown.insert(0, List); }
        let default = if width < 900.0 { 236.0 } else if width < 1200.0 { 254.0 } else { 284.0 };
        sizes.list_width = app.settings.combined_width.unwrap_or(default);
    }
    app.combined_sidebar = combined;
    let unified = if app.settings.manual_diff_mode { app.settings.unified } else { width < 900.0 };
    app.viewer.set_unified(unified);
    let tabbed = !app.settings.dock_split.unwrap_or(width >= 1200.0);
    if tabbed && !app.tabbed_dock && zoom.is_none() {
        match app.keyboard_region() {
            Some(Graph) => app.history_tab = true,
            Some(Terminal) => app.history_tab = false,
            _ => {}
        }
    }
    app.tabbed_dock = tabbed;
    if app.tabbed_dock && shown.contains(&Graph) && shown.contains(&Terminal) {
        let hidden = if app.history_tab { Terminal } else { Graph };
        shown.retain(|r| *r != hidden);
    }
    if sizes.graph_height <= 0.0 && (tabbed || !shown.contains(&Terminal)) {
        sizes.graph_height = (content.h * 0.30).round();
    }
    let mut solution = layout::solve(Preset::Standard, &shown, content, &sizes, header);
    if combined && zoom.is_none() && (app.files_tab || !app.list_visible) {
        for (region, _) in &mut solution.rects {
            if *region == List { *region = Sidebar; }
        }
    }
    solution
}

pub(super) fn tab_width(ui: &Ui, rect: Rect) -> f32 {
    let preferred = (rect.w - ui.theme.s(112.0)).max(rect.w * 0.40);
    preferred.min(ui.theme.s(116.0))
}

pub(super) fn panel_tip(title: &str, shortcut: &str) -> String {
    let keys = if shortcut.is_empty() { String::new() } else { format!(" ({shortcut})") };
    format!("{title}{keys} · {}", l("Double-click to maximize or restore", "双击放大或还原"))
}

pub(super) const LAYOUT_SLOT: f32 = 34.0;

pub(super) fn files_header(app: &mut App, ui: &mut Ui, rect: Rect) -> Rect {
    let mut tools = rect;
    tools.take_right(ui.theme.s(LAYOUT_SLOT));
    if app.combined_sidebar {
        tools.take_left(tab_width(ui, rect));
        return tools;
    }
    let t = ui.theme;
    let cy = rect.y + t.s(38.0) / 2.0;
    let mut x = rect.x + t.s(8.0);
    let hit = super::project_panel::tab_button(ui, &mut x, cy, &l("Files", "文件"), None, &app.shortcut_label("view.files"), true);
    app.panel_button(ui, &hit, Region::Sidebar, App::focus_tree);
    tools.take_left(x - rect.x + t.s(5.0));
    tools
}

/// Keep the layout switch on the same edge regardless of the active tab.
pub(super) fn layout_button(app: &mut App, ui: &mut Ui, rect: Rect, combined: bool) {
    let t = ui.theme;
    let x = rect.right() - t.s(LAYOUT_SLOT);
    let cy = rect.y + t.s(38.0) / 2.0;
    ui.fill(Rect::new(x, cy - t.s(7.0), 1.0, t.s(14.0)), t.hairline);
    let button = Rect::new(x + t.s(4.0), cy - t.s(12.0), t.s(26.0), t.s(24.0));
    let (id, icon, tip) = if combined {
        ("separate-navigation", Icon::SplitVertical, l("Show files and changes side by side", "文件与变更分栏显示"))
    } else {
        ("combine-navigation", Icon::Merge, l("Combine files and changes into tabs", "合并文件与变更为标签页"))
    };
    if icon_button(ui, Id::new(id), button, icon, &tip, true, false).clicked {
        app.set_layout(if combined { Preset::Columns } else { Preset::Combined });
        if !combined { app.focus_tree(); }
    }
}

pub(super) fn tabs(app: &mut App, ui: &mut Ui, rect: Rect, active: Region, width: f32) {
    let t = ui.theme;
    let mut row = Rect::new(rect.x, rect.y, width, t.s(38.0));
    let count = if let Some(folder) = app.group_in_view() {
        app.group_projects(&folder).into_iter().filter_map(|id| app.project(id)).map(|p| p.changed_files().len()).sum()
    } else {
        app.current_project().map_or(0, |p| {
            if p.comparison.is_some() { p.compare_changes.len() } else { p.changed_files().len() }
        })
    };
    let files = row.take_left((row.w * 0.37).floor());
    let changes = l("Changes", "变更");
    for (region, slot, title, command) in [
        (Region::Sidebar, files, l("Files", "文件"), "view.files"),
        (Region::List, row, changes, "view.changes"),
    ] {
        let label = if region == Region::List { format!("{title} {count}") } else { title.clone() };
        let hit = ui.interact(Id::new("navigation-tab").with(region), slot);
        let current = active == region;
        if hit.hovered { ui.round(slot.inset(t.s(4.0)), t.radii.tag, t.hover); }
        let font = t.font_w(12.0, if current { Weight::Semibold } else { Weight::Medium });
        ui.label_with(slot, &label, font, if current { t.text } else { t.text2 }, Align::Center, Overflow::Ellipsis);
        if current {
            ui.round(Rect::new(slot.x + t.s(7.0), slot.bottom() - t.s(2.0), slot.w - t.s(14.0), t.s(2.0)), radii::HAIRLINE, t.accent);
        }
        ui.tooltip(&hit, &panel_tip(&title, &app.shortcut_label(command)));
        app.panel_button(ui, &hit, region, if current { |_| {} } else if region == Region::Sidebar { App::focus_tree } else { App::focus_list });
    }
}
