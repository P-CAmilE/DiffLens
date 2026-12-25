//! The Git graph shares branch, history and detail views between the workspace and the expanded panel.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::caption;
use super::components::{self, ListView, ViewState};
use super::project_panel::{draw_change_row, labels_and_subject, CopiedText, RowClicks};
use crate::app::change_tree;
use crate::app::project::{GitActivity, ProjectId};
use crate::app::git_graph::{BranchRow, BranchRowKind, SEARCH_LIMIT};
use crate::app::{ids, App, MenuItem, PlatformRequest, Popup};
use crate::core::git::{Commit, LogAuthor};
use crate::core::history::{GitRef, GraphRow, RefKind, RefLabel, Span};
use crate::core::lang::l;
use crate::core::lf;
use crate::core::util::{branch_exact_text, branch_relative_text, date_time_text, relative_text};
use crate::geom::{Color, Point, Rect, Size};
use crate::icons::Icon;
use crate::input::{Event, Key};
use crate::app::settings::{AuthorAvatars, LogDetails};
use crate::paint::{CursorIcon, ImageSource, Overflow, Placement, TextStyle, VectorPath, Weight};
use crate::platform::Platform;
use crate::text_field::FieldOutcome;
use crate::ui::{layer, Align, Id, Response, Ui};
use crate::widgets::{icon_button, scroll_area, splitter_clicks};

fn filter_id() -> Id {
    Id::new("graph-branch-filter")
}

/// The search box over the commits (#78).
fn search_id() -> Id {
    Id::new("graph-search")
}

/// The branch list's width (unscaled): the least it is dragged to, and what it has until it is.
pub const LEAST_BRANCHES: f32 = 140.0;
pub const USUAL_BRANCHES: f32 = 270.0;
/// What the commit graph keeps beside the branch list, at the least (unscaled).
const LEAST_GRAPH: f32 = 520.0;
/// The commit details' width (unscaled, #77): the least they are dragged to, and what they have until they are.
pub const LEAST_DETAILS: f32 = 220.0;
pub const USUAL_DETAILS: f32 = 300.0;
/// What the commits keep beside the details, at the least (unscaled).
const LEAST_COMMITS: f32 = 400.0;

/// The standalone graph shares the same centre as other popups. Maximizing keeps the window controls free.
pub fn graph_rect(window: Rect, maximized: bool, top_bar: f32, scale: f32, details: bool) -> Rect {
    if maximized {
        return window.inset_by(8.0, top_bar + 4.0, 8.0, 8.0);
    }
    let safe = window.inset(8.0);
    let extra = if details { USUAL_DETAILS + 1.0 } else { 0.0 };
    let width = ((940.0 + extra) * scale).round().min(safe.w);
    safe.centered(Size::new(width, (580.0 * scale).round().min(safe.h)))
}

/// The most the branch list may take of a dropdown `panel` wide (both unscaled): what leaves the graph its room.
pub fn most_branches(panel: f32) -> f32 {
    (panel - 1.0 - LEAST_GRAPH).max(LEAST_BRANCHES)
}

/// How wide the branch list is in a dropdown `panel` wide (both unscaled): as dragged, or the usual width, within
/// what the panel allows.
pub fn branches_width(chosen: Option<f32>, panel: f32) -> f32 {
    chosen.unwrap_or(USUAL_BRANCHES).clamp(LEAST_BRANCHES, most_branches(panel))
}

/// The most the details may take of a dropdown `panel` wide (both unscaled): what leaves the branches and the commits
/// their least.
pub fn most_details(panel: f32) -> f32 {
    (panel - 2.0 - LEAST_BRANCHES - LEAST_COMMITS).max(LEAST_DETAILS)
}

/// How wide the details are in a dropdown `panel` wide (both unscaled): None when they are hidden (`shown` off) or
/// there is no room for them; otherwise as dragged (`chosen`), or the usual width, within what the panel allows.
pub fn details_width(shown: bool, chosen: Option<f32>, panel: f32) -> Option<f32> {
    (shown && panel - 2.0 - LEAST_BRANCHES - LEAST_COMMITS >= LEAST_DETAILS).then(|| chosen.unwrap_or(USUAL_DETAILS).clamp(LEAST_DETAILS, most_details(panel)))
}

pub fn git_graph(app: &mut App, vs: &mut ViewState, ui: &mut Ui, platform: &mut dyn Platform) {
    let t = ui.theme;
    ui.with_layer(layer::POPUP, |ui| {
        let window = ui.bounds();
        ui.fill(window, Color::BLACK.alpha(0.06));
        // Under a question (#84) it only shows: the question has the keyboard and the mouse.
        let active = app.popup == Some(Popup::GitGraph);
        if ui.block(Id::new("graph-back"), window).pressed && active {
            app.dismiss_popup(true);
            return;
        }
        let top_bar = caption::bar_height(ui) + app.tabs_height;
        let rect = graph_rect(window, app.settings.git_graph_maximized, top_bar, t.scale, app.settings.git_graph_details)
            .snapped(ui.painter.scale());
        components::popup_panel(ui, rect);
        ui.block(Id::new("graph-panel"), rect);

        // Escape closes from anywhere inside; a filter or the search clears itself first.
        let query = app.current_project().filter(|p| p.scoped_history()).map_or(&app.git_graph.query, |p| &p.log_query);
        let clears = (ui.has_focus(filter_id()) && !app.git_graph.branch_filter.text.is_empty())
            || (ui.has_focus(search_id()) && !query.text.is_empty());
        if active && ui.key().is_some_and(|(k, m)| k == Key::Escape && m.none()) && !clears {
            ui.consume();
            app.dismiss_popup(true);
            return;
        }

        graph_panel(app, vs, ui, platform, rect, false);
    });
}

pub fn docked(app: &mut App, vs: &mut ViewState, ui: &mut Ui, platform: &mut dyn Platform, rect: Rect) {
    graph_panel(app, vs, ui, platform, rect, true);
}

fn graph_panel(app: &mut App, vs: &mut ViewState, ui: &mut Ui, platform: &mut dyn Platform, rect: Rect, docked: bool) {
    if !docked { app.sync_git_graph(); }
    let t = ui.theme;
    let mut body = rect;
    let bar = if docked { None } else {
        let bar = body.take_top(t.s(34.0));
        ui.fill(body.take_top(1.0), t.hairline);
        Some(bar)
    };
    let panel = rect.w / t.scale.max(0.5);
    let compact = panel < 800.0;
    let (min_branches, min_details, min_commits) = if compact { (120.0, 166.0, 250.0) } else { (LEAST_BRANCHES, LEAST_DETAILS, LEAST_COMMITS) };
    let hidden = app.settings.graph_branches_hidden;
    let min_branches = if hidden { 0.0 } else { min_branches };
    let max_details = panel - min_branches - min_commits - 2.0;
    let details = if app.git_graph.selected_commit_id.is_none() && !app.current_project().is_some_and(|p| p.scoped_history()) { None } else if compact || hidden {
        (app.settings.git_graph_details && max_details >= min_details).then(|| {
            app.settings.git_graph_details_width.unwrap_or((panel * 0.27).min(USUAL_DETAILS)).clamp(min_details, max_details)
        })
    } else {
        details_width(app.settings.git_graph_details, app.settings.git_graph_details_width, panel)
    };
    let rest = panel - details.map_or(0.0, |d| d + 1.0);
    let max_branches = if compact { (rest - min_commits - 1.0).max(min_branches) } else { most_branches(rest) };
    let chosen = if hidden { 0.0 } else if compact {
        app.settings.git_graph_branches_width.unwrap_or((panel * 0.22).min(USUAL_BRANCHES)).clamp(min_branches, max_branches)
    } else {
        branches_width(app.settings.git_graph_branches_width, rest)
    };
    if docked && t.dark {
        ui.fill(Rect::new(body.x, body.y, t.s(chosen), body.h), t.sidebar);
    }
    let branches = Rect::new(body.x, body.y, t.s(chosen), body.h);
    let details_rect = details.map(|d| Rect::new(body.right() - t.s(d), body.y, t.s(d), body.h));
    let graph_right = details_rect.map_or(body.right(), |r| r.x - 1.0);
    let column = Rect::new(branches.right() + 1.0, body.y, graph_right - branches.right() - 1.0, body.h);
    if !hidden {
        ui.clipped(branches, |ui| branch_list(app, vs, ui, platform, branches));
        ui.vline(branches.right(), body.y, body.h, t.hairline);
    }
    if !docked && app.popup.is_none() {
        return;
    }
    let scoped = app.current_project().filter(|p| p.scoped_history()).map(|p| p.id);
    let mut list = column;
    let search = list.take_top(t.s(HEADER_HEIGHT));
    search_row(app, ui, platform, search, max_details >= min_details, scoped);
    if let Some(id) = scoped {
        ui.clipped(list, |ui| super::project_panel::history_list(app, vs, ui, id, list));
    } else {
        let g = &app.git_graph;
        if !g.is_loading && (g.is_capped || g.searched_part) {
            let footer = list.take_bottom(t.s(27.0));
            let hit = ui.interact(Id::new("graph-full-history"), footer);
            if hit.hovered {
                ui.round(footer.inset(t.s(2.0)), t.s(5.0), t.hover);
            }
            let label = if g.is_filtering() { l("Search entire history", "搜索完整历史") } else { l("Load older commits", "加载更早的提交") };
            ui.label_with(footer, &label, t.font(11.5), t.accent, Align::Center, Overflow::Ellipsis);
            if hit.clicked {
                app.show_paged_history();
                return;
            }
        }
        commit_graph(app, vs, ui, list);
    }
    if !docked && app.popup.is_none() {
        return;
    }
    if let (Some(d), Some(dr)) = (details, details_rect) {
        ui.vline(dr.x - 1.0, body.y, body.h, t.hairline);
        ui.clipped(dr, |ui| {
            let mut content = dr;
            detail_tabs(app, ui, content.take_top(t.s(HEADER_HEIGHT)));
            ui.clipped(content, |ui| match scoped {
                Some(id) => super::project_panel::commit_detail(app, vs, ui, id, content),
                None => details_pane(app, vs, ui, content, docked),
            });
        });
        if !docked && app.popup.is_none() {
            return;
        }
        // The details are on the right, so a drag to the left widens them.
        let mut w = d;
        let grip = Rect::new(dr.x - 4.0, body.y, 7.0, body.h);
        let split = Id::new("split-graph-details");
        let (ended, reset) = splitter_clicks(ui, split, grip, true, &mut w, min_details, max_details, -1.0 / t.scale.max(0.5));
        if reset {
            app.settings.git_graph_details_width = None;
            app.settings.save();
        } else if w != d && ui.st.is_active(split) && (ui.mouse().x - ui.press_pos().x).abs() >= 1.0 {
            app.settings.git_graph_details_width = Some(w);
        }
        if ended {
            app.settings.save();
        }
    }
    // Over both lists' edges, so a drag on the line between them resizes rather than selects. The width is kept;
    // a double-click puts back the usual one.
    if !hidden {
        let mut w = chosen;
        let grip = Rect::new(branches.right() - 3.0, body.y, 7.0, body.h);
        let split = Id::new("split-graph-branches");
        let (ended, reset) = splitter_clicks(ui, split, grip, true, &mut w, min_branches, max_branches, 1.0 / t.scale.max(0.5));
        if reset {
            app.settings.git_graph_branches_width = None;
            app.settings.save();
        } else if w != chosen && ui.st.is_active(split) && (ui.mouse().x - ui.press_pos().x).abs() >= 1.0 {
            // Only a drag that moved: a click on the line leaves the width as it was.
            app.settings.git_graph_branches_width = Some(w);
        }
        if ended {
            app.settings.save();
        }
    }
    if let Some(bar) = bar { toolbar(app, ui, bar); }
}

// Use the same inset and height for the filter, search and detail controls at every UI scale.
const HEADER_HEIGHT: f32 = 38.0;

fn header_controls(ui: &Ui, row: Rect) -> Rect {
    let pad = ui.theme.s(8.0);
    Rect::new(row.x + pad, row.y + pad, (row.w - 2.0 * pad).max(0.0), ui.theme.s(24.0))
}

fn detail_tabs(app: &mut App, ui: &mut Ui, row: Rect) {
    let t = ui.theme;
    let strip = header_controls(ui, row);
    let gap = t.s(2.0);
    let width = ((strip.w - 2.0 * gap) / 3.0).floor();
    for (index, item) in LogDetails::ALL.into_iter().enumerate() {
        let tab = Rect::new(strip.x + index as f32 * (width + gap), strip.y, width, strip.h);
        let hit = ui.interact(Id::new("log-details-tab").with(index), tab);
        let selected = app.settings.log_details == item;
        if hit.clicked && !selected {
            app.settings.log_details = item;
            app.settings.save();
            ui.request_repaint();
        }
        if selected || hit.hovered {
            ui.round(tab, t.panel_radius(), if selected { t.selection } else { t.hover });
        }
        let font = t.font_w(if width < t.s(54.0) { 10.5 } else { 11.5 }, if selected { Weight::Semibold } else { Weight::Medium });
        ui.label_with(tab, &item.title(), font, if selected { t.accent } else { t.text2 }, Align::Center, Overflow::Ellipsis);
    }
}

// MARK: - Branches

fn branch_list(app: &mut App, vs: &mut ViewState, ui: &mut Ui, platform: &mut dyn Platform, rect: Rect) {
    let t = ui.theme;
    let filter_h = t.s(HEADER_HEIGHT);
    let field = header_controls(ui, rect);
    // Down from the filter goes into the list.
    if ui.has_focus(filter_id()) && ui.take_key(Key::Down, crate::input::Modifiers::NONE) {
        ui.focus(ids::graph_branches());
    }
    let hint = if field.w < t.s(118.0) { l("Branches", "分支") } else { l("Filter branches", "筛选分支") };
    match components::filter_field(ui, platform, filter_id(), field, &mut app.git_graph.branch_filter, &hint) {
        FieldOutcome::Submit => ui.focus(ids::graph_branches()),
        FieldOutcome::Cancel => app.git_graph.branch_filter.set_text(""),
        _ => {}
    }

    let area = Rect::new(rect.x, rect.y + filter_h, rect.w, rect.h - filter_h);
    let rows = app.git_graph.branch_rows();
    let row_ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let list_id = ids::graph_branches();
    let focused = ui.has_focus(list_id);
    if components::speed_search(ui, focused, &mut app.git_graph.branch_filter) {
        ui.request_repaint();
    }
    let selectable = |i: usize| rows[i].is_selectable();
    let selected = app.git_graph.selected_branch_id.clone();
    let picked = app.git_graph.selected_branch_ids.clone();
    let mem = vs.list(Id::new("graph-branches-memory"));
    mem.scroll = app.git_graph.branch_scroll;
    // Ctrl+click picks several branches, which the graph then shows together (#73).
    let view = ListView::new(list_id, area, t.s(26.0), &row_ids, selected.as_deref()).selectable(&selectable).multi(&picked);
    // Local branches no remote has yet (#82).
    let never: Vec<bool> = rows.iter().map(|r| app.is_never_pushed(r)).collect();
    let favorites: Vec<bool> = rows.iter().map(|r| match &r.kind { BranchRowKind::Ref(reference) => app.git_graph.is_favorite(reference), _ => false }).collect();
    let show_date = rect.w >= t.s(210.0);
    let result = components::list(ui, mem, view, |ui, i, r, _, _| branch_row(ui, &rows[i], r, never[i], favorites[i], show_date));
    app.git_graph.branch_scroll = vs.list(Id::new("graph-branches-memory")).scroll;
    branch_tip(ui, vs, area, &rows, &never, &favorites);

    if let Some(Some(id)) = &result.select {
        if let Some(row) = rows.iter().find(|r| &r.id == id) {
            app.pick_branch_row(&row.clone());
        }
    }
    if let Some(set) = result.multi.clone() {
        app.pick_branch_rows(set, &rows);
    }
    if let Some(i) = result.clicked {
        if !rows[i].is_selectable() {
            app.pick_branch_row(&rows[i].clone());
        }
    }
    // A double-click on a branch checks it out (#36).
    if let Some(i) = result.double_clicked {
        if let BranchRowKind::Ref(r) = &rows[i].kind {
            app.graph_checkout(r.clone());
        }
    }
    if let Some((i, at)) = result.menu {
        let items = app.graph_branch_menu(&rows[i].clone());
        if !items.is_empty() {
            app.open_menu(at, items);
        }
    }
    if let Some((key, mods, _)) = result.key {
        if key == Key::Space && mods.none() {
            if let Some(row) = rows.iter().find(|r| Some(&r.id) == app.git_graph.selected_branch_id.as_ref()) {
                if let BranchRowKind::Ref(reference) = &row.kind { app.toggle_graph_favorite(reference); }
            }
            ui.consume();
        }
        if (key == Key::Tab || key == Key::Right) && mods.none() {
            ui.consume();
            ui.focus(ids::graph());
        }
    }
}

fn branch_row(ui: &mut Ui, row: &BranchRow, rect: Rect, never_pushed: bool, favorite: bool, show_date: bool) {
    let t = ui.theme;
    let r = rect.inset_xy(t.s(12.0), 0.0);
    let indent = t.s(row.depth as f32 * if rect.w < t.s(170.0) { 10.0 } else { 16.0 });
    let r = Rect::new(r.x + indent, r.y, (r.w - indent).max(0.0), r.h);
    let cy = r.center().y;
    match &row.kind {
        BranchRowKind::Section { title, count, expanded, .. } => {
            let s = t.s(10.0);
            let icon = if *expanded { Icon::ChevronDown } else { Icon::ChevronRight };
            ui.icon(icon, Rect::new(r.x + t.s(1.0), cy - s / 2.0, s, s), t.text3);
            let font = t.font_w(10.5, Weight::Semibold);
            let upper = title.to_uppercase();
            let x = r.x + t.s(18.0);
            let w = ui.text_width(&upper, font).ceil();
            ui.label_with(Rect::new(x, r.y, w + 1.0, r.h), &upper, font, t.text3, Align::Left, Overflow::Clip);
            ui.label(Rect::new(x + w + t.s(6.0), r.y, t.s(40.0), r.h), &count.to_string(), t.font(10.5), t.text3);
        }
        BranchRowKind::Group { title, count, expanded, .. } => {
            let arrow = if *expanded { Icon::ChevronDown } else { Icon::ChevronRight };
            ui.icon(arrow, Rect::new(r.x, cy - t.s(4.0), t.s(8.0), t.s(8.0)), t.text3);
            ui.icon(if *expanded { Icon::FolderOpen } else { Icon::Folder }, Rect::new(r.x + t.s(16.0), cy - t.s(6.0), t.s(12.0), t.s(12.0)), t.text3);
            let count = count.to_string();
            let w = ui.text_width(&count, t.font(10.5)).ceil();
            ui.label_with(Rect::new(r.x + t.s(34.0), r.y, (r.w - t.s(40.0) - w).max(0.0), r.h), title, t.font(12.5), t.text3, Align::Left, Overflow::EllipsisMiddle);
            ui.label(Rect::new(r.right() - w, r.y, w + 1.0, r.h), &count, t.font(10.5), t.text3);
        }
        BranchRowKind::Scope { title, icon, .. } => {
            let s = t.s(13.0);
            ui.icon(*icon, Rect::new(r.x + t.s(1.5), cy - s / 2.0, s, s), t.text2);
            let x = r.x + t.s(22.0);
            ui.label(Rect::new(x, r.y, r.right() - x, r.h), title, t.font_w(12.5, Weight::Medium), t.text);
        }
        BranchRowKind::Ref(gr) => {
            let s = t.s(12.0);
            let x0 = r.x + t.s(10.0);
            let (icon, color) = ref_icon(ui, gr);
            ui.icon(icon, Rect::new(x0 + t.s(2.0), cy - s / 2.0, s, s), color);
            let mut right = r.right();
            if show_date {
                let relative = branch_relative_text(gr.date);
                if !relative.is_empty() {
                    let df = t.font(10.5);
                    let dw = ui.text_width(&relative, df).ceil();
                    ui.label_with(Rect::new(right - dw, r.y, dw + 1.0, r.h), &relative, df, t.text3, Align::Left, Overflow::Clip);
                    right -= dw + t.s(6.0);
                }
            }
            if favorite {
                let size = t.s(11.0);
                ui.icon(Icon::Star, Rect::new(right - size, cy - size / 2.0, size, size), t.text2);
                right -= size + t.s(6.0);
            }
            if gr.upstream_gone {
                let gs = t.s(11.0);
                // A cloud struck through: the upstream is gone.
                let g = Rect::new(right - gs, cy - gs / 2.0, gs, gs);
                ui.icon(Icon::Cloud, g, t.text3);
                ui.painter.line(Point::new(g.x + 1.0, g.y + 1.0), Point::new(g.right() - 1.0, g.bottom() - 1.0), 1.2, t.text3);
                right -= gs + t.s(6.0);
            }
            if never_pushed {
                let mark = components::unpushed_mark(ui, Point::new(right, cy));
                right = mark.x - t.s(6.0);
            }
            let small = t.font_w(10.5, Weight::Medium);
            for text in [(gr.behind > 0).then(|| format!("↓{}", gr.behind)), (gr.ahead > 0).then(|| format!("↑{}", gr.ahead))].into_iter().flatten() {
                let w = ui.text_width(&text, small).ceil();
                ui.label_with(Rect::new(right - w, r.y, w + 1.0, r.h), &text, small, t.text2, Align::Left, Overflow::Clip);
                right -= w + t.s(6.0);
            }
            let x = x0 + t.s(22.0);
            let font = t.font_w(12.5, if gr.is_head { Weight::Semibold } else { Weight::Regular });
            let label = if row.full_name {
                gr.name.strip_prefix("refs/heads/").unwrap_or(&gr.short_name)
            } else {
                gr.short_name.rsplit('/').next().unwrap_or(&gr.short_name)
            };
            ui.label_with(Rect::new(x, r.y, (right - x - t.s(4.0)).max(0.0), r.h), label, font, t.text, Align::Left, Overflow::EllipsisMiddle);
        }
    }
}

fn ref_icon(ui: &Ui, r: &GitRef) -> (Icon, Color) {
    let t = ui.theme;
    if r.is_head {
        return (Icon::Checkmark, t.added);
    }
    let icon = match r.kind {
        RefKind::Local => Icon::Branch,
        RefKind::Remote => Icon::Cloud,
        RefKind::Tag => Icon::Tag,
    };
    (icon, t.text3)
}

fn branch_tip(ui: &mut Ui, vs: &mut ViewState, area: Rect, rows: &[BranchRow], never: &[bool], favorites: &[bool]) {
    let Some((i, rect)) = hovered_row(ui, vs, area, Id::new("graph-branches-memory"), rows.len(), ui.theme.s(26.0)) else { return };
    let BranchRowKind::Ref(r) = &rows[i].kind else { return };
    let mut lines = vec![r.short_name.clone()];
    let exact = branch_exact_text(r.date);
    if !exact.is_empty() {
        let relative = branch_relative_text(r.date);
        lines.push(if relative.is_empty() {
            lf!("Updated {exact}", "更新于 {exact}")
        } else {
            lf!("Updated {exact} ({relative})", "更新于 {exact}（{relative}）")
        });
    }
    lines.push(if favorites[i] { l("Favorite · Space or right-click to remove", "已收藏 · 按空格或右键取消") } else { l("Space or right-click to add to favorites", "按空格或右键添加到收藏") });
    if let Some(up) = &r.upstream {
        lines.push(if r.upstream_gone { lf!("Upstream {up} is gone", "上游 {up} 已不存在") } else { lf!("Tracking {up}", "跟踪 {up}") });
    }
    if never[i] {
        lines.push(l("Not pushed: on no remote yet", "未推送：还没有推送到任何远程"));
    }
    let id = ids::graph_branches().with(("row", &rows[i].id));
    let response = Response { id, rect, hovered: ui.is_hovered(id), ..Default::default() };
    ui.tooltip(&response, &lines.join("\n"));
}

/// The row under the pointer in a list drawn by `components::list`, and where it is.
pub(super) fn hovered_row(ui: &mut Ui, vs: &mut ViewState, area: Rect, memory: Id, count: usize, row_h: f32) -> Option<(usize, Rect)> {
    let m = ui.mouse();
    if !area.contains(m) {
        return None;
    }
    let pad = ui.theme.s(components::LIST_PAD);
    let offset = vs.list(memory).scroll.offset;
    let i = ((m.y - area.y + offset - pad) / row_h).floor();
    if i < 0.0 || i as usize >= count {
        return None;
    }
    let y = area.y + pad + i * row_h - offset;
    Some((i as usize, Rect::new(area.x, y, area.w, row_h)))
}

// MARK: - Search (#78)

/// Over the commits: the search box, the author menu, and the button that shows or hides the commit details (#77).
fn search_row(app: &mut App, ui: &mut Ui, platform: &mut dyn Platform, rect: Rect, details_fit: bool, scoped: Option<ProjectId>) {
    let t = ui.theme;
    let mut field = header_controls(ui, rect);
    let toggle = field.take_left(t.s(26.0));
    let hidden = app.settings.graph_branches_hidden;
    let tip = if hidden { l("Show branches", "展开分支列表") } else { l("Hide branches", "收起分支列表") };
    if icon_button(ui, Id::new("graph-branches-toggle"), toggle, Icon::PanelLeft, &tip, true, !hidden).clicked {
        app.settings.graph_branches_hidden = !hidden;
        app.settings.save();
        ui.request_repaint();
    }
    field.take_left(t.s(4.0));
    let b = field.take_right(t.s(26.0));
    field.take_right(t.s(2.0));
    let who = field.take_right(t.s(26.0));
    field.take_right(t.s(4.0));
    // Down from the search goes into the commits.
    if ui.has_focus(search_id()) && ui.take_key(Key::Down, crate::input::Modifiers::NONE) {
        ui.focus(ids::graph());
    }
    let hint = if field.w < t.s(245.0) { l("Search commits", "搜索提交") } else { l("Search message, author or hash", "搜索提交信息、作者或哈希") };
    let was = app.git_graph.is_filtering();
    let (query, picked) = if let Some(p) = scoped.and_then(|id| app.project_mut(id)) {
        p.load_log_authors();
        (&mut p.log_query, p.log_author.is_some())
    } else {
        (&mut app.git_graph.query, app.git_graph.author.is_some())
    };
    let before = query.text.clone();
    let outcome = components::filter_field_with(ui, platform, search_id(), field, query, &hint, Icon::Search);
    match outcome {
        FieldOutcome::Submit => ui.focus(ids::graph()),
        FieldOutcome::Cancel => query.set_text(""),
        _ => {}
    }
    let changed = query.text != before;
    if let Some(id) = scoped {
        if matches!(outcome, FieldOutcome::Submit) {
            app.log_search_at = Some((id, Instant::now()));
        } else if changed {
            app.log_search_at = Some((id, Instant::now() + Duration::from_millis(250)));
        }
    } else if changed {
        app.graph_filter_changed(was);
    }
    if icon_button(ui, Id::new("graph-author"), who, Icon::Person, &l("Filter by author", "按作者筛选"), true, picked).clicked {
        let at = Point::new(who.x, who.bottom() + t.s(2.0));
        if let Some(id) = scoped {
            let items = super::project_panel::log_author_menu(app, id);
            app.open_menu(at, items);
        } else {
            app.with_graph_authors(move |app| {
                let items = graph_author_menu(app);
                app.open_menu(at, items);
            });
        }
    }
    if !details_fit {
        if icon_button(ui, Id::new("graph-details"), b, Icon::ArrowMaximize, &l("Expand graph", "展开提交树"), true, false).clicked {
            app.toggle_git_graph();
        }
        return;
    }
    let shown = app.settings.git_graph_details;
    let tip = if shown { l("Hide commit details", "隐藏提交详情") } else { l("Show commit details", "显示提交详情") };
    if icon_button(ui, Id::new("graph-details"), b, Icon::PanelRight, &tip, true, shown).clicked {
        app.settings.git_graph_details = !shown;
        app.settings.save();
    }
}

/// How many authors the author menu names; the search box finds the rest.
const AUTHORS_SHOWN: usize = 30;

/// The graph's author menu (#78): everyone, me, then those who wrote the most of the scope's commits.
fn graph_author_menu(app: &App) -> Vec<MenuItem> {
    let g = &app.git_graph;
    let picked = |author: Option<&LogAuthor>| match (author, &g.author) {
        (None, None) => true,
        (Some(a), Some(b)) => a.is_same(b),
        _ => false,
    };
    let pick = |author: Option<LogAuthor>| move |app: &mut App| app.filter_graph_by(author);
    let mut items = vec![MenuItem::new(l("All Authors", "所有作者"), pick(None)).checked(picked(None))];
    if let Some(me) = app.graph_me() {
        let label = me.label().to_string();
        items.push(MenuItem::separator());
        let checked = picked(Some(&me));
        items.push(MenuItem::new(lf!("Me ({label})", "我（{label}）"), pick(Some(me))).checked(checked));
    }
    if !g.authors.is_empty() {
        items.push(MenuItem::separator());
    }
    for author in g.authors.iter().take(AUTHORS_SHOWN) {
        let (label, count) = (author.label(), author.commits);
        items.push(MenuItem::new(format!("{label}  ·  {count}"), pick(Some(author.clone()))).checked(picked(Some(author))));
    }
    if g.authors.len() > AUTHORS_SHOWN {
        let rest = g.authors.len() - AUTHORS_SHOWN;
        items.push(MenuItem::new(lf!("{rest} more: type a name in the search box", "还有 {rest} 位：在搜索框里输入名字"), |_| {}).disabled(true));
    }
    items
}

// MARK: - Details (#77)

/// On the right of the commits: the selected commit's whole message, who wrote it and when, its hash, and the files
/// it changed. A click on a file shows its diff in the Log.
fn details_pane(app: &mut App, vs: &mut ViewState, ui: &mut Ui, rect: Rect, docked: bool) {
    let t = ui.theme;
    app.load_graph_details();
    let g = &app.git_graph;
    let Some(commit) = g.selected_commit_id.as_ref().and_then(|id| g.rows.iter().find(|r| &r.commit.hash == id)).map(|r| r.commit.clone()) else {
        components::empty_state(ui, rect, Icon::DocumentText, &l("No commit selected", "未选中提交"), "");
        return;
    };
    let mode = app.settings.log_details;
    let mut area = rect;
    if mode != LogDetails::Files {
        let limit = if mode == LogDetails::All {
            (rect.h * 0.55).floor().min((rect.h - t.s(32.0)).max(0.0))
        } else {
            rect.h
        };
        let used = graph_message(app, vs, ui, &commit, rect.with_h(limit));
        if mode == LogDetails::Message { return; }
        area.take_top(used);
        ui.fill(area.take_top(1.0), t.hairline);
    }

    let files = app.git_graph.details.as_ref().filter(|d| d.hash == commit.hash).map(|d| &d.files);
    // Keep a complete file row visible even at the dock's minimum height.
    if area.h >= t.s(58.0) {
        let header = area.take_top(t.s(26.0)).inset_xy(t.s(12.0), 0.0);
        let title = l("Changed files", "改动的文件");
        let hf = t.font_w(10.5, Weight::Semibold);
        let tw = ui.text_width(&title, hf).ceil();
        ui.label_with(header.with_w(tw + 1.0), &title, hf, t.text3, Align::Left, Overflow::Clip);
        if let Some(files) = files {
            ui.label(Rect::new(header.x + tw + t.s(6.0), header.y, t.s(40.0), header.h), &files.len().to_string(), t.font(10.5), t.text3);
        }
    }
    let Some(files) = files else {
        components::spinner(ui, area.center(), t.s(6.0), t.text3);
        return;
    };
    let rows = change_tree::rows(files, true, &Default::default(), "", false);
    let row_ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let list_id = Id::new("graph-details-files");
    let mut clicks = RowClicks::default();
    let preview = app.viewer.request.as_ref().and_then(|request| match &request.source {
        crate::core::diff::Source::Commit { hash, .. } if docked && *hash == commit.hash => Some(change_tree::ChangeRow::file_id(&request.path)),
        _ => None,
    });
    let view = ListView::new(list_id, area, t.s(24.0), &row_ids, preview.as_deref());
    let result = components::list(ui, vs.list(list_id.with("memory")), view, |ui, i, r, _, _| {
        draw_change_row(ui, list_id, &rows[i], i, r, true, None, &mut clicks);
    });
    if let Some((i, rect)) = hovered_row(ui, vs, area, list_id.with("memory"), rows.len(), t.s(24.0)) {
        let id = list_id.with(("tip", i));
        let response = Response { id, rect, hovered: true, ..Default::default() };
        let tip = l("Preview changes", "预览文件变更");
        ui.tooltip(&response, &tip);
    }
    let picked = result.select.flatten().or(result.clicked.map(|i| row_ids[i].clone()));
    if let Some(file) = picked.and_then(|id| rows.iter().find(|r| r.id == id)).and_then(|r| r.file().cloned()) {
        if !docked { app.dismiss_popup(false); }
        app.preview_graph_file(&commit, &file);
    }
}

/// Return the actual height so a short message gives the remaining space to the files.
fn graph_message(app: &mut App, vs: &mut ViewState, ui: &mut Ui, commit: &Commit, rect: Rect) -> f32 {
    let t = ui.theme;
    let g = &app.git_graph;
    let loaded = g.details.as_ref().filter(|d| d.hash == commit.hash);
    let raw = loaded.map_or_else(|| commit.subject.clone(), |d| d.message.trim_end().to_string());
    let message = crate::commit_emoji::display(&raw);

    // The message, laid out to the pane's width; then who, when, the hash, and what a merge joined.
    let pad = t.s(12.0);
    let max_w = (rect.w - 2.0 * pad).max(10.0);
    let mut style = TextStyle::new(t.font(12.5));
    style.max_width = Some(max_w);
    style.overflow = Overflow::Wrap;
    let text_h = ui.text_layout(&message, style).size().h;
    let line = t.s(17.0);
    // Who, when, the hash, what a merge joined, and the branches that hold it (#82).
    let meta_lines = if commit.is_merge() { 5.0 } else { 4.0 };
    let branches = loaded.and_then(|d| d.branches.clone());
    let unpushed = g.unpushed.contains(&commit.hash);
    let face = (app.settings.author_avatars != AuthorAvatars::Off).then(|| app.author_picture(&commit.email, app.git_graph.on_github));
    let content_h = t.s(10.0) + text_h + t.s(10.0) + meta_lines * line + t.s(8.0);
    let head_h = content_h.min(rect.h).max(0.0);
    let head = Rect::new(rect.x, rect.y, rect.w, head_h);
    let scroll_id = Id::new("graph-details-scroll");
    if vs.appeared(Id::new("graph-details-of").with(commit.hash.as_str())) {
        vs.scroll(scroll_id).offset = 0.0;
    }
    let scroll = vs.scroll(scroll_id);
    scroll_area(ui, scroll_id, head, content_h, scroll);
    let offset = scroll.offset;
    let text_rect = Rect::new(rect.x + pad, rect.y + t.s(10.0) - offset, max_w, text_h);

    // The message is text to select and copy from: a read-only field, the whole of it at its scrolled place.
    let field_id = Id::new("graph-details-text");
    let mut field = std::mem::take(&mut app.git_graph.details_view);
    (field.multiline, field.read_only) = (true, true);
    if field.text != message {
        field.set_text(&message);
    }
    if ui.has_focus(field_id) && !ui.is_consumed() {
        if let Some(event @ (Event::Key { .. } | Event::Text(_) | Event::Preedit { .. })) = ui.event.clone() {
            let mut copied = CopiedText(None);
            match field.handle(&event, &mut copied) {
                FieldOutcome::Ignored => {}
                FieldOutcome::Cancel => {
                    ui.consume();
                    ui.focus(ids::graph());
                }
                _ => {
                    ui.consume();
                    ui.request_repaint();
                }
            }
            if let Some(text) = copied.0 {
                app.requests.push(PlatformRequest::Copy(text));
            }
        }
    }
    let visible = text_rect.intersect(&head);
    let hit = ui.interact(field_id, visible);
    if hit.hovered || hit.dragging {
        ui.set_cursor(CursorIcon::Text);
    }
    if hit.secondary {
        let selected = field.text[field.selection()].to_string();
        let all = raw;
        let mut items = Vec::new();
        if !selected.is_empty() {
            items.push(MenuItem::new(l("Copy", "复制"), move |app| app.requests.push(PlatformRequest::Copy(selected.clone()))));
        }
        items.push(MenuItem::new(l("Copy Commit Message", "复制提交信息"), move |app| {
            app.requests.push(PlatformRequest::Copy(all.clone()));
            app.show_toast(l("Copied the commit message", "已复制提交信息"));
        }));
        app.open_menu(ui.mouse(), items);
    }
    let hash = commit.short_hash();
    let mut copy_hash = false;
    ui.clipped(head, |ui| {
        field.draw_text(ui, field_id, text_rect, "", t.font(12.5), ui.has_focus(field_id), &hit);
        let f = t.font(11.0);
        let mut y = text_rect.bottom() + t.s(10.0);
        let who = if commit.email.is_empty() { commit.author.clone() } else { format!("{} <{}>", commit.author, commit.email) };
        let mut wx = text_rect.x;
        if let Some(picture) = &face {
            let s = t.s(15.0);
            components::author_avatar(ui, Rect::new(wx, y + (line - s) / 2.0, s, s), &commit.author, picture.as_ref());
            wx += s + t.s(5.0);
        }
        ui.label_with(Rect::new(wx, y, (text_rect.x + max_w - wx).max(0.0), line), &who, f, t.text3, Align::Left, Overflow::EllipsisMiddle);
        y += line;
        ui.label(Rect::new(text_rect.x, y, max_w, line), &date_time_text(commit.date), f, t.text3);
        y += line;
        // The hash copies the full hash.
        let long: String = commit.hash.chars().take(12).collect();
        let hash_font = t.mono(11.0);
        let hw = ui.text_width(&long, hash_font).ceil();
        let icon = t.s(10.0);
        let b = Rect::new(text_rect.x, y, hw + t.s(4.0) + icon, line);
        let r = ui.interact(Id::new("graph-copy-hash"), b.inset(-t.s(2.0)).intersect(&head));
        let color = if r.hovered { t.text2 } else { t.text3 };
        ui.label_with(Rect::new(b.x, b.y, hw + 1.0, b.h), &long, hash_font, color, Align::Left, Overflow::Clip);
        ui.icon(Icon::Copy, Rect::new(b.right() - icon, b.center().y - icon / 2.0, icon, icon), color);
        ui.tooltip(&r, &l("Copy full hash", "复制完整哈希"));
        copy_hash = r.clicked;
        y += line;
        if commit.is_merge() {
            let parents: Vec<String> = commit.parents.iter().map(|p| p.chars().take(7).collect()).collect();
            let (en, zh) = (parents.join(", "), parents.join("、"));
            ui.label(Rect::new(text_rect.x, y, max_w, line), &lf!("Merge of {en}", "合并自 {zh}"), f, t.text3);
            y += line;
        }
        let branches_rect = Rect::new(text_rect.x, y, max_w, line);
        if branches_rect.bottom() > head.y && branches_rect.y < head.bottom() {
            components::branches_line(ui, Id::new("graph-commit-branches"), branches_rect, branches.as_deref(), unpushed);
        }
    });
    app.git_graph.details_view = field;
    if copy_hash {
        app.requests.push(PlatformRequest::Copy(commit.hash.clone()));
        app.show_toast(lf!("Copied {hash}", "已复制 {hash}"));
    }
    head_h
}

// MARK: - Commit graph

fn open_commit(app: &mut App, index: usize) {
    if let Some(row) = app.git_graph.rows.get(index) {
        app.preview_graph_commit(row.commit.hash.clone());
    }
}

fn commit_graph(app: &mut App, vs: &mut ViewState, ui: &mut Ui, area: Rect) {
    let t = ui.theme;
    let g = &app.git_graph;
    if g.rows.is_empty() {
        if g.is_loading {
            components::spinner(ui, area.center(), t.s(7.0), t.text3);
        } else if g.is_filtering() && g.error.is_none() {
            let detail = if g.searched_part {
                lf!(
                    "Only the latest {SEARCH_LIMIT} commits were searched.",
                    "只搜索了最近 {SEARCH_LIMIT} 个提交。"
                )
            } else {
                String::new()
            };
            components::empty_state(ui, area, Icon::Search, &l("No matching commits", "没有匹配的提交"), &detail);
        } else {
            let title = if g.error.is_none() { l("No commits yet", "还没有提交") } else { l("Could not read the history", "无法读取提交历史") };
            components::empty_state(ui, area, Icon::Branch, &title, g.error.as_deref().unwrap_or(""));
        }
        return;
    }
    let list_id = ids::graph();
    let memory = Id::new("graph-commits-memory");
    if std::mem::take(&mut app.git_graph.reveal) {
        vs.reset_list(memory);
    }
    let g = &app.git_graph;
    let row_ids: Vec<String> = g.rows.iter().map(|r| r.commit.hash.clone()).collect();
    let selected = g.selected_commit_id.clone();
    let multi = g.selected_commit_ids.clone();
    let narrow = area.w < t.s(420.0);
    let lanes = if area.w < t.s(600.0) { log_lanes(g.lane_count, area.w, t.s(14.0)) } else { shown_lanes(g.lane_count, area.w, t.s(14.0)) };
    let mem = vs.list(memory);
    if mem.scroll.offset == 0.0 {
        mem.scroll = app.git_graph.graph_scroll;
    }
    let row_h = t.s(if narrow { 42.0 } else { 26.0 });
    let view = ListView::new(list_id, area, row_h, &row_ids, selected.as_deref()).multi(&multi);
    let rows = &app.git_graph.rows;
    let mut dates = HashMap::new();
    // The labels drawn this frame, where they are and what they stand for (#36).
    let mut chips: Vec<(Rect, Vec<RefLabel>)> = Vec::new();
    let (unpushed, on_github, avatars) = (&app.git_graph.unpushed, app.git_graph.on_github, app.settings.author_avatars);
    let result = components::list(ui, mem, view, |ui, i, r, _, _| {
        let commit = &rows[i].commit;
        let date = dates.entry(commit.date).or_insert_with(|| relative_text(commit.date)).clone();
        let avatar = (avatars != AuthorAvatars::Off).then(|| app.author_picture(&commit.email, on_github));
        chips.extend(graph_row(ui, &rows[i], lanes, r, &date, unpushed.contains(&commit.hash), avatar));
    });
    let chip_at = |at: Point| chips.iter().find(|(r, _)| r.inset_xy(-2.0, -3.0).contains(at)).map(|(_, labels)| labels.clone());
    let mem = vs.list(memory);
    app.git_graph.graph_scroll = mem.scroll;
    // The whole message, who and when, on a card (#55).
    if let Some((i, rect)) = hovered_row(ui, vs, area, memory, rows.len(), row_h) {
        let commit = rows[i].commit.clone();
        let id = list_id.with(("row", &commit.hash));
        let response = Response { id, rect, hovered: ui.is_hovered(id), ..Default::default() };
        if let Some(root) = app.git_graph.project.and_then(|p| app.project(p)).map(|p| p.url.clone()) {
            let on_github = app.git_graph.on_github;
            ui.commit_card(&response, || app.commit_card(&root, &commit, on_github));
        }
    }

    let g = &mut app.git_graph;
    if let Some(set) = result.multi.clone() {
        g.selected_commit_ids = set;
    }
    if let Some(sel) = result.select.clone() {
        if result.multi.is_none() {
            g.selected_commit_ids = sel.iter().cloned().collect();
        }
        g.selected_commit_id = sel;
    }
    if result.at_end && g.has_more && !g.is_loading {
        app.load_git_graph(false);
    }
    if let Some(i) = result.double_clicked {
        // On a label, the branch is checked out; elsewhere open the first changed file.
        match chip_at(ui.mouse()) {
            Some(labels) if labels.len() == 1 => app.graph_checkout_label(&labels[0]),
            _ => open_commit(app, i),
        }
        return;
    }
    if let Some((i, at)) = result.menu {
        // A label's menu is the branch's or tag's own; elsewhere the commit's.
        let items = match chip_at(at).map(|labels| app.graph_label_menu(&labels, at)) {
            Some(items) if !items.is_empty() => items,
            _ => app.graph_commit_menu(i),
        };
        if !items.is_empty() {
            app.open_menu(at, items);
        }
    }
    if let Some((key, mods, row)) = result.key {
        if key == Key::Enter && mods.none() {
            ui.consume();
            if let Some(i) = row { open_commit(app, i); }
        } else if (key == Key::Tab || key == Key::Left) && mods.none() {
            ui.consume();
            ui.focus(ids::graph_branches());
        }
    }
}

pub fn lanes_width(ui: &Ui, lanes: usize) -> f32 {
    lanes as f32 * ui.theme.s(14.0) + 6.0
}

/// Of the `needed` lanes, how many the graph column shows beside commits `width` wide, with lanes `lane` apart: all of
/// them that fit in a third of the width, and never fewer than 12, so a wider (or maximized) graph shows more. Lines in
/// the lanes beyond are cut off at the column's edge.
fn shown_lanes(needed: usize, width: f32, lane: f32) -> usize {
    let fit = ((width / 3.0 - 6.0) / lane).floor().max(0.0) as usize;
    needed.min(fit.max(12)).max(1)
}

/// The same for the Log's list (#94), narrower than the graph: what fits in a quarter of it, and at least 2.
pub fn log_lanes(needed: usize, width: f32, lane: f32) -> usize {
    let fit = ((width / 4.0 - 6.0) / lane).floor().max(0.0) as usize;
    needed.min(fit.max(2)).max(1)
}

/// Draws a commit's row. `unpushed`: on no remote yet (#82); `avatar`: the author's picture, or None for the letter,
/// when Settings shows one. Returns where its labels are.
pub(super) fn graph_row(ui: &mut Ui, row: &GraphRow, lanes: usize, rect: Rect, date: &str, unpushed: bool, avatar: Option<Option<ImageSource>>) -> Vec<(Rect, Vec<RefLabel>)> {
    let t = ui.theme;
    let commit = &row.commit;
    let lanes_rect = Rect::new(rect.x + t.s(8.0), rect.y, lanes_width(ui, lanes), rect.h);
    let mut right = rect.right() - t.s(14.0);

    // On narrow panes put metadata under the subject and keep the graph lines continuous.
    let compact = rect.h > t.s(30.0);
    let x = lanes_rect.right() + t.s(6.0);
    let meta = if compact { Rect::new(x, rect.y + t.s(21.0), (right - x).max(0.0), t.s(18.0)) } else { rect };
    // From the right: hash, date, author.
    let hash = commit.short_hash();
    let hw = t.s(58.0);
    ui.label_with(Rect::new(right - hw, meta.y, hw, meta.h), &hash, t.code_font().size(11.0 * t.scale), t.text3, Align::Right, Overflow::Clip);
    right -= hw + t.s(8.0);
    let dw = t.s(if compact { 56.0 } else { 70.0 }).min((right - x - t.s(8.0)).max(0.0));
    ui.label_with(Rect::new(right - dw, meta.y, dw, meta.h), date, t.font(11.5), t.text3, Align::Right, Overflow::Ellipsis);
    right -= dw + t.s(8.0);
    let aw = t.s(if rect.w < t.s(540.0) { 76.0 } else if avatar.is_some() { 120.0 } else { 104.0 });
    let mut ax = if compact { x } else { (right - aw).max(x) };
    if let Some(picture) = avatar.as_ref().filter(|_| right - ax > t.s(35.0)) {
        let s = t.s(14.0);
        components::author_avatar(ui, Rect::new(ax, meta.center().y - s / 2.0, s, s), &commit.author, picture.as_ref());
        ax += s + t.s(5.0);
    }
    ui.label_with(Rect::new(ax, meta.y, (right - ax).max(0.0), meta.h), &commit.author, t.font(11.5), t.text3, Align::Left, Overflow::Ellipsis);
    right -= aw + t.s(8.0);
    let subject = if compact {
        right = rect.right() - t.s(14.0);
        Rect::new(x, rect.y + t.s(2.0), (right - x).max(0.0), t.s(20.0))
    } else { rect };
    if unpushed {
        let mark = components::unpushed_mark(ui, Point::new(right, rect.center().y));
        right = mark.x - t.s(8.0);
    }

    // From the left: the labels and the subject.
    let chips = labels_and_subject(ui, &commit.refs, &commit.subject, Rect::new(x, subject.y, (right - x).max(0.0), subject.h), t.s(6.0));

    ui.clipped(lanes_rect, |ui| draw_lanes(ui, row, lanes_rect.x, rect, ui.theme.elevated));
    chips
}

/// One row's slice of the graph. Rows are drawn independently; their lines meet at the row edges. `background`: what
/// the row is drawn on, which hollow dots are filled with.
pub fn draw_lanes(ui: &mut Ui, row: &GraphRow, inset: f32, rect: Rect, background: Color) {
    let t = ui.theme;
    let lane = t.s(14.0);
    let x = |i: u16| inset + 3.0 + lane * (i as f32 + 0.5);
    let top = rect.y;
    let bottom = rect.bottom();
    let mid = (rect.y + rect.h / 2.0).round();
    let mut paths: Vec<(u32, VectorPath)> = Vec::new();
    for s in &row.segments {
        let (start, end) = match s.span {
            Span::Through => (Point::new(x(s.from), top), Point::new(x(s.from), bottom)),
            Span::IntoNode => (Point::new(x(s.from), top), Point::new(x(s.to), mid)),
            Span::OutOfNode => (Point::new(x(s.from), mid), Point::new(x(s.to), bottom)),
        };
        let index = match paths.iter().position(|(c, _)| *c == s.color) {
            Some(i) => i,
            None => {
                paths.push((s.color, VectorPath::new()));
                paths.len() - 1
            }
        };
        let path = &mut paths[index].1;
        path.move_to(start.x, start.y);
        if start.x == end.x {
            path.line_to(end.x, end.y);
        } else {
            // An S-bend that leaves and arrives vertically, so lanes flow into each other.
            let bend = (end.y - start.y) * 0.6;
            path.cubic_to(Point::new(start.x, start.y + bend), Point::new(end.x, end.y - bend), end);
        }
    }
    paths.sort_by_key(|(c, _)| *c);
    let at = Placement { offset: Point::new(0.0, 0.0), scale: 1.0 };
    for (color, path) in &paths {
        ui.painter.stroke_path(path, at, 1.6, t.lane(*color));
    }

    let center = Point::new(x(row.column), mid);
    let color = t.lane(row.color);
    let is_head = row.commit.refs.iter().any(|r| r == "HEAD" || r.starts_with("HEAD -> "));
    if is_head {
        // The checked-out commit: a ring around the dot.
        ui.painter.fill_ellipse(center, 5.5, 5.5, background);
        ui.painter.stroke_ellipse(center, 4.5, 4.5, 2.0, color);
        ui.painter.fill_ellipse(center, 2.5, 2.5, color);
    } else if row.commit.parents.len() > 1 {
        ui.painter.fill_ellipse(center, 3.5, 3.5, background);
        ui.painter.stroke_ellipse(center, 2.7, 2.7, 1.6, color);
    } else {
        ui.painter.fill_ellipse(center, 4.0, 4.0, color);
    }
}

// MARK: - Footer

/// Put both tool tabs on the same edge, including when the dock is closed.
pub(super) fn status(app: &mut App, ui: &mut Ui, mut rect: Rect) {
    let t = ui.theme;
    let cy = rect.center().y;
    let available = app.current_project().is_some() && !app.needs_missing_git();
    let graph = available && app.settings.graph_visible;
    let terminal = app.terminals.visible;
    let maximized = app.tools_maximized || app.terminals.maximized;
    let compact = rect.w < t.s(850.0);
    rect.take_right(t.s(6.0));
    let mut next = || {
        let slot = rect.take_right(t.s(30.0));
        Rect::new(slot.x + t.s(2.0), cy - t.s(12.0), t.s(26.0), t.s(24.0))
    };
    let (icon, tip) = if maximized {
        (Icon::ArrowMinimize, l("Restore panels", "还原布局"))
    } else {
        (Icon::ArrowMaximize, l("Maximize bottom panel", "最大化下方面板"))
    };
    if available && icon_button(ui, Id::new("bottom-maximize"), next(), icon, &app.tip(tip, "view.toolsMaximize"), graph || terminal, maximized).clicked {
        app.toggle_tools_maximized();
    }
    if available && app.has_terminal() {
        let split = !app.tabbed_dock;
        let mode = icon_button(ui, Id::new("dock-mode"), next(), Icon::SplitVertical,
            &l("Bottom panel layout", "下方面板布局"), true, split && graph && terminal);
        if mode.clicked {
            let mut items = Vec::new();
            for (value, name) in [(None, l("Adaptive", "自适应")), (Some(false), l("Tabs", "标签切换")), (Some(true), l("Side by side", "左右分屏"))] {
                items.push(MenuItem::new(name, move |app| {
                    app.settings.dock_split = value;
                    app.history_tab = app.settings.graph_visible && !app.terminal_has_focus();
                    app.settings.save();
                }).checked(app.settings.dock_split == value));
            }
            app.open_menu(ui.mouse(), items);
        }
    }
    if available {
        let graph_on = app.panel_active(crate::layout::Region::Graph);
        let terminal_on = app.panel_active(crate::layout::Region::Terminal);
        let mut label = l("Terminal", "终端");
        let count = app.terminal_tabs().len();
        if count > 0 { label.push_str(&format!(" {count}")); }
        for (key, icon, name, on) in [
            ("view.terminal", Icon::WindowConsole, label, terminal_on),
            ("view.log", Icon::BranchFork, l("History", "提交历史"), graph_on),
        ] {
            let shell = key == "view.terminal";
            if shell && !app.has_terminal() { continue; }
            let font = t.font_w(12.0, Weight::Medium);
            let w = if compact { t.s(30.0) } else { t.s(34.0) + ui.text_width(&name, font).ceil() };
            let tab = rect.take_right(w);
            let hit = ui.interact(Id::new(key), tab);
            let color = if on { t.accent } else if hit.hovered { t.text } else { t.text2 };
            if hit.hovered { ui.round(tab.inset(t.s(2.0)), t.s(4.0), t.hover); }
            if on { ui.fill(Rect::new(tab.x + t.s(5.0), tab.y, tab.w - t.s(10.0), t.s(2.0)), t.accent); }
            ui.icon(icon, Rect::new(tab.x + t.s(8.0), cy - t.s(7.0), t.s(14.0), t.s(14.0)), color);
            if !compact { ui.label(tab.inset_by(t.s(27.0), 0.0, 0.0, 0.0), &name, font, color); }
            if shell && !on && app.selected.is_some_and(|id| app.terminals.needs_attention(id)) {
                super::layout_switches::attention_dot(ui, tab);
            }
            ui.tooltip(&hit, &app.tip(name, key));
            if hit.clicked {
                if shell { app.toggle_terminal(); } else { app.toggle_graph_panel(); }
            }
        }
        rect.take_right(t.s(6.0));
        ui.vline(rect.right(), cy - t.s(7.0), t.s(14.0), t.border);
        rect.take_right(t.s(5.0));
    }
    for (key, icon, title, popup) in [
        ("help.keymap", Icon::Keyboard, l("Keymap", "快捷键"), Popup::Keymap),
        ("app.settings", Icon::Settings, l("Settings", "设置"), Popup::Settings),
    ] {
        if icon_button(ui, Id::new(key), rect.take_right(t.s(30.0)).inset_xy(t.s(2.0), t.s(3.0)), icon, &app.tip(title, key), true, false).clicked {
            app.present(popup);
        }
    }
    if available {
        rect.take_left(t.s(6.0));
        ui.clipped(rect, |ui| status_actions(app, ui, &mut rect));
        let n = app.current_project().map_or(0, |p| p.changed_files().len());
        if n > 0 && rect.w >= t.s(212.0) {
            ui.vline(rect.x, cy - t.s(7.0), t.s(14.0), t.border);
            rect.take_left(t.s(12.0));
            let label = if n == 1 { l("1 change", "1 项变更") } else { lf!("{n} changes", "{n} 项变更") };
            ui.label(rect.take_left(t.s(95.0)), &label, t.font(11.5), t.text2);
        }
        if rect.w >= t.s(270.0) && app.viewer_visible && !maximized {
            file_status(app, ui, rect.take_right(t.s(230.0)));
        }
    }
    super::sidebar::update_status(app, ui, rect);
}

fn file_status(app: &App, ui: &mut Ui, area: Rect) {
    use crate::core::text_codec::Encoding;
    let canvas = &app.viewer.canvas;
    let Some(doc) = canvas.document() else { return };
    let Some(edit) = &doc.editing else { return };
    let encoding = match edit.format.encoding {
        Encoding::Utf8 if edit.format.bom => "UTF-8 BOM",
        Encoding::Utf8 => "UTF-8",
        Encoding::Utf16LittleEndian => "UTF-16 LE",
        Encoding::Utf16BigEndian => "UTF-16 BE",
        Encoding::Gb18030 => "GB18030",
    };
    let newline = match edit.format.newline { "\r\n" => "CRLF", "\r" => "CR", _ => "LF" };
    let mut status = format!("{encoding}    {newline}   ");
    if let Some(sel) = canvas.edit_selection() {
        let p = sel.head;
        let row = p.row + 1;
        let col = doc.right.lines().get(p.row).and_then(|line| line.get(..p.column)).map_or(1, |s| s.chars().count() + 1);
        status.insert_str(0, &lf!("Ln {row}, Col {col}     ", "第 {row} 行，第 {col} 列     "));
    }
    ui.label_with(area, &status, ui.theme.font(11.5), ui.theme.text2, Align::Right, Overflow::Ellipsis);
}

fn status_actions(app: &mut App, ui: &mut Ui, rect: &mut Rect) {
    let Some(p) = app.current_project() else { return };
    let (id, ahead, behind) = (p.id, p.status.ahead, p.status.behind);
    let activity = p.activity.clone();
    let cancellable = p.activity_cancel.is_some();
    if let Some(GitActivity::Other(title)) = &activity {
        if progress(ui, rect.take_left(ui.theme.s(180.0)), title, cancellable, false) {
            app.cancel_activity(id);
        }
        return;
    }
    let t = ui.theme;
    let cy = rect.center().y;
    let font = t.font_w(11.5, Weight::Medium);
    let buttons = [
        (GitActivity::Fetch, App::fetch as fn(&mut App), Icon::ArrowClockwise, 0, l("Fetch", "获取"),
            l("Fetching", "获取中"), app.tip(l("Fetch every remote’s branches", "获取所有远程的分支"), "git.fetch")),
        (GitActivity::Pull, App::pull, Icon::ArrowDown, behind, l("Pull", "拉取"),
            l("Pulling", "拉取中"), app.tip(l("Update the branch from its upstream", "从上游更新当前分支"), "git.pull")),
        (GitActivity::Push, App::push, Icon::ArrowUp, ahead, l("Push", "推送"),
            l("Pushing", "推送中"), app.tip(l("Push the branch", "推送当前分支"), "git.push")),
    ];
    for (i, (action, run, icon, count, mut title, mut running, tip)) in buttons.into_iter().enumerate() {
        // Keep the normal padding even for a single digit. Consume the extra width
        // before placing the next button so its hit area moves with its text.
        let mut width = t.s(60.0);
        if count > 0 {
            let suffix = format!(" {count}");
            width += ui.text_width(&suffix, font).ceil();
            title.push_str(&suffix);
            running.push_str(&suffix);
        }
        if activity.as_ref() == Some(&action) {
            let last = action == GitActivity::Push;
            let stop = if cancellable && !last { t.s(20.0) } else { 0.0 };
            let needed = ui.text_width(&running, font).ceil() + t.s(24.0) + stop;
            let area = rect.take_left(needed.max(t.s(86.0)));
            if progress(ui, area, &running, cancellable, last) {
                app.cancel_activity(id);
            }
            return;
        }
        let slot = rect.take_left(width);
        if activity.is_some() { continue; }
        let r = Rect::new(slot.x, cy - t.s(11.0), slot.w, t.s(22.0));
        if status_button(ui, Id::new("status-action").with(i), r, icon, &title, &tip, count > 0) {
            run(app);
            return;
        }
    }
}

fn status_button(ui: &mut Ui, id: Id, rect: Rect, icon: Icon, title: &str, tip: &str, pending: bool) -> bool {
    let t = ui.theme;
    let font = t.font_w(11.5, Weight::Medium);
    let hit = ui.interact(id, rect.inset_xy(t.s(1.0), 0.0));
    if hit.hovered {
        ui.round(hit.rect, t.s(5.0), t.hover);
    }
    let color = if pending { t.accent } else if hit.hovered { t.text } else { t.text2 };
    ui.icon(icon, Rect::new(rect.x + t.s(5.0), rect.center().y - t.s(6.0), t.s(12.0), t.s(12.0)), color);
    let text = rect.inset_by(t.s(20.0), 0.0, t.s(2.0), 0.0);
    ui.label_with(text, title, font, color, Align::Left, Overflow::Ellipsis);
    if ui.text_width(title, font) > text.w {
        ui.tooltip(&hit, &format!("{title} · {tip}"));
    } else {
        ui.tooltip(&hit, tip);
    }
    hit.clicked
}

/// Push keeps its stop button in the neighbouring slot, before the spinner.
fn progress(ui: &mut Ui, rect: Rect, title: &str, cancellable: bool, stop_before: bool) -> bool {
    let t = ui.theme;
    let cy = rect.center().y;
    components::spinner(ui, Point::new(rect.x + t.s(11.0), cy), t.s(5.0), t.accent);
    let mut text = rect;
    text.take_left(t.s(20.0));
    let stop = if stop_before {
        Rect::new(rect.x - t.s(20.0), rect.y, t.s(20.0), rect.h)
    } else {
        text.take_right(if cancellable { t.s(20.0) } else { 0.0 })
    };
    ui.label_with(text, title, t.font_w(11.5, Weight::Medium), t.text2, Align::Left, Overflow::Ellipsis);
    let hit = ui.interact(Id::new("status-progress"), text);
    ui.tooltip(&hit, title);
    cancellable && icon_button(ui, Id::new("status-stop"), stop, Icon::Dismiss, &l("Stop", "停止"), true, false).clicked
}

fn toolbar(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = ui.theme;
    let cy = rect.center().y;
    let s = t.s(24.0);
    let button = Rect::new(rect.x + t.s(8.0), cy - s / 2.0, s, s);
    let (icon, tip) = if app.settings.git_graph_maximized { (Icon::ArrowMinimize, l("Restore", "还原")) } else { (Icon::ArrowMaximize, l("Maximize", "最大化")) };
    if icon_button(ui, Id::new("graph-maximize"), button, icon, &tip, true, false).clicked {
        app.toggle_git_graph_maximized();
    }
    let mut x = button.right() + t.s(4.0);
    ui.vline(x, cy - t.s(8.0), t.s(16.0), t.hairline);
    x += t.s(8.0);
    let x = git_actions(app, ui, rect, x);
    let g = &app.git_graph;
    let scope = g.scope_title();
    let n = g.rows.len();
    let summary = if let Some(p) = app.current_project().filter(|p| p.scoped_history()) {
        let title = p.history.as_ref().map_or_else(|| l("History", "历史"), |h| h.label());
        format!("{title} · {}", p.commits.len())
    } else if g.is_filtering() {
        // What the search found (#78): among how many, and whose.
        let mut parts = vec![scope];
        if let Some(author) = &g.author {
            parts.push(author.label().to_string());
        }
        parts.push(if g.is_capped { lf!("first {n} matches", "前 {n} 个匹配") } else { lf!("{n} matches", "{n} 个匹配") });
        if g.searched_part {
            parts.push(lf!("in the latest {SEARCH_LIMIT} commits", "在最近 {SEARCH_LIMIT} 个提交中"));
        }
        parts.join(" · ")
    } else if g.is_capped {
        lf!("{scope} · latest {n} commits", "{scope} · 最近 {n} 个提交")
    } else {
        let count = if g.has_more { format!("{n}+") } else { n.to_string() };
        lf!("{scope} · {count} commits", "{scope} · {count} 个提交")
    };
    let loading = g.is_loading;

    // The keys, right-aligned, only when the summary still fits beside them.
    let hints = [
        ("↑↓", l("Select", "选择")),
        ("Enter", l("Preview", "预览")),
        ("Tab", l("Branches ⇄ commits", "分支 ⇄ 提交")),
        ("Esc", l("Close", "关闭")),
    ];
    let f = t.font(11.0);
    let widths: Vec<(f32, f32)> = hints.iter().map(|(keys, text)| (components::key_caps_width(ui, keys, 10.0), ui.text_width(text, f).ceil())).collect();
    let hints_w: f32 = widths.iter().map(|(c, w)| c + t.s(4.0) + w).sum::<f32>() + t.s(14.0) * (hints.len() as f32 - 1.0);
    let summary_w = ui.text_width(&summary, f).ceil();
    let right = rect.right() - t.s(14.0);
    let mut summary_right = right;
    if x + summary_w + t.s(24.0) + hints_w <= right {
        let mut hx = right - hints_w;
        summary_right = hx - t.s(16.0);
        for ((keys, text), (_, w)) in hints.iter().zip(&widths) {
            let caps = components::key_caps(ui, hx, cy, keys, 10.0);
            ui.label_with(Rect::new(caps.right() + t.s(4.0), rect.y, w + 1.0, rect.h), text, f, t.text3, Align::Left, Overflow::Clip);
            hx = caps.right() + t.s(4.0) + w + t.s(14.0);
        }
    }
    let w = summary_w.min((summary_right - x).max(0.0));
    ui.label_with(Rect::new(x, rect.y, w + 1.0, rect.h), &summary, f, t.text3, Align::Left, Overflow::Ellipsis);
    if loading && summary_right - (x + w) > t.s(16.0) {
        components::spinner(ui, Point::new(x + w + t.s(12.0), cy), t.s(5.5), t.text3);
    }
}

fn git_actions(app: &mut App, ui: &mut Ui, rect: Rect, mut x: f32) -> f32 {
    let t = ui.theme;
    let cy = rect.center().y;
    let current = app.selected.filter(|id| Some(*id) == app.git_graph.project);
    if let Some(id) = current {
        let (activity, cancellable, ahead, behind) = match app.project(id) {
            Some(p) => (p.activity.clone(), p.activity_cancel.is_some(), p.status.ahead, p.status.behind),
            None => (None, false, 0, 0),
        };
        if let Some(activity) = activity {
            let activity = activity.to_string();
            components::spinner(ui, Point::new(x + t.s(6.0), cy), t.s(5.5), t.text3);
            x += t.s(16.0);
            let f = t.font(11.5);
            let w = ui.text_width(&activity, f).ceil().min(t.s(220.0));
            ui.label_with(Rect::new(x, rect.y, w + 1.0, rect.h), &activity, f, t.text2, Align::Left, Overflow::Ellipsis);
            x += w + t.s(6.0);
            if cancellable && bar_button(ui, Id::new("graph-stop"), &mut x, cy, Icon::Dismiss, &l("Stop", "停止"), &l("Stop it", "停止")) {
                app.cancel_activity(id);
            }
        } else {
            if bar_button(ui, Id::new("graph-fetch"), &mut x, cy, Icon::ArrowClockwise, &l("Fetch", "获取"), &app.tip(l("Fetch every remote’s branches", "获取所有远程的分支"), "git.fetch")) {
                app.fetch();
            }
            // A local branch picked in the list is the one pulled, without a checkout (#84).
            let target = app.graph_pull_target();
            let (pull, pull_tip) = match &target {
                Some(r) => {
                    let (name, upstream) = (r.short_name.as_str(), r.upstream.as_deref().unwrap_or_default());
                    let count = r.behind;
                    let title = if count > 0 { lf!("Pull {name} {count}", "拉取 {name} {count}") } else { lf!("Pull {name}", "拉取 {name}") };
                    (title, lf!("Bring {name} up to {upstream}, without checking it out", "把 {name} 更新到 {upstream}，不用检出"))
                }
                None => (
                    if behind > 0 { lf!("Pull {behind}", "拉取 {behind}") } else { l("Pull", "拉取") },
                    app.tip(l("Update the branch from its upstream", "从上游更新当前分支"), "git.pull"),
                ),
            };
            if bar_button(ui, Id::new("graph-pull"), &mut x, cy, Icon::ArrowDown, &pull, &pull_tip) {
                match target {
                    Some(r) => app.update_branch(r, id),
                    None => app.pull(),
                }
            }
            let push = if ahead > 0 { lf!("Push {ahead}", "推送 {ahead}") } else { l("Push", "推送") };
            if bar_button(ui, Id::new("graph-push"), &mut x, cy, Icon::ArrowUp, &push, &l("Push the branch (Ctrl+Shift+K)", "推送当前分支 (Ctrl+Shift+K)")) {
                // The push's list of commits comes up over the graph, which stays (#84).
                app.push();
            }
        }
        ui.vline(x, cy - t.s(8.0), t.s(16.0), t.hairline);
        x += t.s(8.0);
    }
    x
}

/// A small text button in the toolbar, laid out left to right. Returns whether it was clicked.
fn bar_button(ui: &mut Ui, id: Id, x: &mut f32, cy: f32, icon: Icon, title: &str, tip: &str) -> bool {
    let t = ui.theme;
    let f = t.font_w(11.5, Weight::Medium);
    let tw = ui.text_width(title, f).ceil();
    let is = t.s(10.0);
    let w = t.s(7.0) + is + t.s(4.0) + tw + t.s(7.0);
    let r = Rect::new(*x, cy - t.s(11.0), w, t.s(22.0));
    *x += w + t.s(4.0);
    let hit = ui.interact(id, r);
    if hit.hovered {
        ui.round(r, t.s(5.0), t.hover);
    }
    let color = if hit.hovered { t.text } else { t.text2 };
    ui.icon(icon, Rect::new(r.x + t.s(7.0), cy - is / 2.0, is, is), color);
    ui.label_with(Rect::new(r.x + t.s(7.0) + is + t.s(4.0), r.y, tw + 1.0, r.h), title, f, color, Align::Left, Overflow::Clip);
    ui.tooltip(&hit, tip);
    hit.clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_centres_in_the_available_window_and_maximizes_below_the_caption() {
        let window = Rect::new(0.0, 0.0, 1600.0, 1000.0);
        assert_eq!(graph_rect(window, false, 38.0, 1.0, false), Rect::new(330.0, 210.0, 940.0, 580.0));
        let small = Rect::new(40.0, 50.0, 900.0, 520.0);
        assert_eq!(graph_rect(small, false, 38.0, 1.0, false), small.inset(8.0));
        assert_eq!(graph_rect(window, true, 38.0, 1.0, false), Rect::new(8.0, 42.0, 1584.0, 950.0));
        assert_eq!(graph_rect(window, false, 38.0, 1.5, false).w, 1410.0);
        assert_eq!(graph_rect(window, false, 38.0, 1.0, true).w, 1241.0);
        for scale in [0.8, 1.0, 1.5] {
            for details in [false, true] {
                assert_eq!(graph_rect(window, false, 38.0, scale, details).center(), window.center());
            }
        }
    }

    #[test]
    fn the_commit_details_keep_their_width_within_what_the_lists_leave() {
        assert_eq!(details_width(true, None, 1241.0), Some(USUAL_DETAILS));
        assert_eq!(details_width(false, None, 1241.0), None);
        assert_eq!(details_width(true, Some(100.0), 1241.0), Some(LEAST_DETAILS));
        // As wide as dragged while the branches and the commits keep their least.
        assert_eq!(details_width(true, Some(900.0), 1241.0), Some(1241.0 - 2.0 - LEAST_BRANCHES - 400.0));
        // No room for them at all: none.
        assert_eq!(details_width(true, None, 700.0), None);
    }

    #[test]
    fn the_graph_column_shows_as_many_lanes_as_a_third_of_the_commits_holds() {
        // Room for 16 lanes in a third of the width.
        let width = 3.0 * (6.0 + 16.0 * 14.0) + 1.0;
        assert_eq!(shown_lanes(5, width, 14.0), 5);
        // The Log's list keeps them to a quarter of it (#94), but always shows 2.
        assert_eq!(log_lanes(1, 300.0, 14.0), 1);
        assert_eq!(log_lanes(9, 300.0, 14.0), 4);
        assert_eq!(log_lanes(9, 100.0, 14.0), 2);
        assert_eq!(shown_lanes(30, width, 14.0), 16);
        // Never fewer than 12, however narrow; never more than there are.
        assert_eq!(shown_lanes(30, 200.0, 14.0), 12);
        assert_eq!(shown_lanes(30, 3.0 * (6.0 + 40.0 * 14.0), 14.0), 30);
        assert_eq!(shown_lanes(0, width, 14.0), 1);
    }

    #[test]
    fn the_branch_list_keeps_its_width_within_what_the_graph_leaves() {
        assert_eq!(branches_width(None, 940.0), USUAL_BRANCHES);
        assert_eq!(branches_width(Some(320.0), 940.0), 320.0);
        assert_eq!(branches_width(Some(20.0), 940.0), LEAST_BRANCHES);
        // As wide as dragged in a maximized dropdown; back in the usual one, as much as leaves the graph its room.
        assert_eq!(branches_width(Some(900.0), 1584.0), 900.0);
        assert_eq!(branches_width(Some(900.0), 940.0), 419.0);
        // A dropdown too narrow for both still shows the least of the list.
        assert_eq!(branches_width(Some(300.0), 600.0), LEAST_BRANCHES);
    }
}
