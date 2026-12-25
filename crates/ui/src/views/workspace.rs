//! Resolve automatic choices for this frame. Never persist a temporary window size.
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
    let combined = shown.contains(&Sidebar)
        && (app.settings.layout == Preset::Combined || (app.settings.layout == Preset::Standard && width < 1600.0));
    if combined {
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
    if tabbed && !app.tabbed_dock {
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
    if combined && (app.files_tab || !app.list_visible) {
        for (region, _) in &mut solution.rects {
            if *region == List { *region = Sidebar; }
        }
    }
    solution
}

pub(super) fn tab_width(ui: &Ui, rect: Rect) -> f32 {
    ui.theme.s(156.0).min(rect.w - ui.theme.s(40.0))
}

pub(super) fn tabs(app: &mut App, ui: &mut Ui, rect: Rect, active: Region, width: f32) {
    let t = ui.theme;
    let mut row = Rect::new(rect.x, rect.y, width, t.s(38.0));
    if active == Region::Sidebar {
        ui.hline(row.x, row.bottom(), rect.w, t.hairline);
    }
    let separate = row.take_right(t.s(25.0)).inset_xy(0.0, t.s(7.0));
    let count = if let Some(folder) = app.group_in_view() {
        app.group_projects(&folder).into_iter().filter_map(|id| app.project(id)).map(|p| p.changed_files().len()).sum()
    } else {
        app.current_project().map_or(0, |p| {
            if p.comparison.is_some() { p.compare_changes.len() } else { p.changed_files().len() }
        })
    };
    let files = row.take_left((row.w * 0.37).floor());
    let changes = format!("{} {count}", l("Changes", "变更"));
    for (region, slot, label, command) in [
        (Region::Sidebar, files, l("Files", "文件"), "view.files"),
        (Region::List, row, changes, "view.changes"),
    ] {
        let hit = ui.interact(Id::new("navigation-tab").with(region), slot);
        let current = active == region;
        if hit.hovered { ui.round(slot.inset(t.s(4.0)), t.s(4.0), t.hover); }
        let font = t.font_w(12.0, if current { Weight::Semibold } else { Weight::Medium });
        ui.label_with(slot, &label, font, if current { t.text } else { t.text2 }, Align::Center, Overflow::Ellipsis);
        if current {
            ui.round(Rect::new(slot.x + t.s(7.0), slot.bottom() - t.s(2.0), slot.w - t.s(14.0), t.s(2.0)), 1.0, t.accent);
        }
        ui.tooltip(&hit, &app.tip(label, command));
        if hit.clicked && !current {
            if region == Region::Sidebar { app.focus_tree(); } else { app.focus_list(); }
        }
    }
    if icon_button(ui, Id::new("separate-navigation"), separate, Icon::SplitVertical,
        &l("Show files and changes side by side", "文件与变更分栏显示"), true, false).clicked {
        app.set_layout(Preset::Columns);
    }
}
