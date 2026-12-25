//! The left column: the projects, and under them the file tree of the one that is selected. Also the screens shown
//! where the panels would be: the welcome screen, and the one for a machine without Git.

use super::components::{self, ViewState};
use super::file_tree;
use crate::app::project::ProjectId;
use crate::app::project_tree;
use crate::app::{self, ids, App, MenuItem, PlatformRequest, Popup};
use crate::core::lang::l;
use crate::core::lf;
use crate::geom::{Color, Point, Rect, Size};
use crate::icons::Icon;
use crate::input::{Event, Key, MouseButton};
use crate::paint::{Font, Overflow, TextStyle, Weight};
use crate::platform::{Platform, TitleRow};
use crate::text_field::FieldOutcome;
use crate::ui::{Align, Id, Response, Ui};
use crate::widgets::{badge, button, button_width, icon_button, scroll_area, ButtonKind};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const ROW_SPACING: f32 = 2.0;
const BOTTOM_PADDING: f32 = 6.0;

pub fn sidebar(app: &mut App, vs: &mut ViewState, ui: &mut Ui, platform: &mut dyn Platform, rect: Rect) {
    let t = ui.theme;
    if app.icon_thumbnailer.is_none() {
        app.icon_thumbnailer = Some(platform.thumbnailer());
    }
    ui.fill(rect, t.panel);
    if app.current_project().is_some() {
        ui.clipped(rect, |ui| file_tree::file_tree(app, vs, ui, platform, rect));
    }
}

// Each breadcrumb keeps its own hit target and popup anchor, even at icon-only widths.
fn title_font(ui: &Ui, row: Option<TitleRow>, weight: Weight) -> Font {
    row.map_or_else(|| ui.theme.font_w(12.5, weight), |r| Font::ui(r.font_size).weight(weight))
}

fn selector(ui: &mut Ui, row: Option<TitleRow>, key: &str, rect: Rect, icon: Icon, name: &str, tip: &str, open: bool) -> Response {
    let t = ui.theme;
    let hit = ui.interact(Id::new(key), rect);
    if open || hit.dragging {
        ui.round(rect, t.panel_radius(), t.pressed);
    } else if hit.hovered {
        ui.round(rect, t.panel_radius(), t.hover);
    }
    let lit = open || hit.hovered || hit.dragging;
    let secondary = icon == Icon::Layers && !lit;
    let ink = if secondary { t.text2 } else { t.text };
    let color = if icon == Icon::Branch || lit { t.accent } else { t.text2 };
    let size = t.s(14.0).min(rect.w);
    if rect.w < t.s(46.0) {
        ui.icon(icon, rect.centered(Size::new(size, size)), color);
    } else {
        let mut label = rect.inset_xy(t.s(6.0), 0.0);
        let font = title_font(ui, row, if icon == Icon::Folder { Weight::Semibold } else { Weight::Medium });
        let width = ui.text_width(name, font).ceil();
        if rect.w >= t.s(76.0) || width + size + t.s(5.0) <= label.w {
            ui.icon(icon, label.take_left(size).centered(Size::new(size, size)), color);
            label.take_left(t.s(5.0));
        }
        let arrow = t.s(10.0);
        if label.w >= width + arrow + t.s(3.0) {
            let glyph = label.take_right(arrow).centered(Size::new(arrow, arrow));
            ui.icon(Icon::ChevronDown, glyph, if lit { t.text } else { t.text3 });
            label.take_right(t.s(3.0));
        }
        if let Some(row) = row {
            let mut style = TextStyle::new(font);
            style.max_width = Some(label.w.max(1.0));
            style.overflow = Overflow::EllipsisMiddle;
            let text = ui.text_layout(name, style);
            ui.painter.text(text.as_ref(), Point::new(label.x, row.baseline - text.baseline()), ink);
        } else {
            ui.label_with(label, name, font, ink, Align::Left, Overflow::EllipsisMiddle);
        }
    }
    ui.tooltip(&hit, tip);
    hit
}

fn separator(ui: &mut Ui, rect: Rect) {
    let t = ui.theme;
    if rect.w >= t.s(6.0) {
        ui.label_with(rect, "/", t.font(13.0), t.text3.alpha(0.75), Align::Center, Overflow::Clip);
    }
}

pub(super) fn selectors(app: &mut App, vs: &mut ViewState, ui: &mut Ui, mut area: Rect, row: Option<TitleRow>) -> f32 {
    let t = ui.theme;
    let project = app.current_project();
    let current = project.map(|p| p.id);
    let root = project.map(|p| p.worktree_of.unwrap_or(p.id));
    let main = root.and_then(|id| app.project(id));
    let name = main.map_or_else(|| l("Projects", "项目"), |p| p.name.clone());
    let path = main.map_or_else(|| l("Select project", "选择项目"), |p| crate::core::ssh::display(&p.url));
    let worktree = project.filter(|p| p.worktree_of.is_some()).map_or_else(|| l("Main", "主工作区"), |p| p.name.clone());
    let branch = project.map(|p| p.branch_label()).unwrap_or_default();
    let gap = if area.w >= t.s(120.0) { t.s(8.0) } else { 0.0 };
    let font = title_font(ui, row, Weight::Medium);
    // Padding, leading icon and dropdown arrow at the current scale.
    let fixed = t.s(6.0) * 2.0 + t.s(14.0) + t.s(5.0) + t.s(3.0) + t.s(10.0) + 1.0;
    let repo_w = ui.text_width(&name, font.weight(Weight::Semibold)).ceil() + fixed;
    let mut widths = [repo_w.min(t.s(208.0)), 0.0, 0.0];
    if current.is_some() {
        widths[1] = (ui.text_width(&worktree, font).ceil() + fixed).min(t.s(156.0));
        widths[2] = (ui.text_width(&branch, font).ceil() + fixed).min(t.s(240.0));
        let budget = (area.w - gap * 2.0).max(0.0);
        // Preserve an icon for each picker before sharing the available space between names.
        let min = t.s(26.0).min(budget / 3.0);
        if budget < t.s(202.0) {
            widths[1] = min;
        }
        let ratio = ((budget - 3.0 * min) / (widths.iter().sum::<f32>() - 3.0 * min)).clamp(0.0, 1.0);
        for width in &mut widths {
            *width = (min + (*width - min) * ratio).floor();
        }
    }
    let project_rect = area.take_left(widths[0]);
    let hit = selector(ui, row, "project-picker", project_rect, Icon::Folder, &name, &path, app.tabs.list.is_some());
    if hit.clicked {
        if app.tabs.list.is_some() {
            app.tabs.list = None;
            app.end_project_search();
        } else {
            app.tabs.list = Some(project_rect);
            app.focus_request = Some(ids::project_search());
        }
    }
    let (Some(id), Some(root)) = (current, root) else { return project_rect.right() };
    if hit.secondary {
        let linked = app.projects.iter().any(|p| p.worktree_of == Some(root));
        project_menu(app, root, ui.mouse(), linked, false, true);
    }
    separator(ui, area.take_left(gap));
    let workspace = area.take_left(widths[1]);
    let tip = format!("{} · {}", l("Worktree", "工作区"), app.project(id).map(|p| crate::core::ssh::display(&p.url)).unwrap_or_default());
    let open = vs.branch_picker.as_ref().map(|p| p.is_worktree());
    if selector(ui, row, "worktree-picker", workspace, Icon::Layers, &worktree, &tip, open == Some(true)).clicked {
        app.sync_worktrees(root, false);
        super::branch_picker::open_worktrees(vs, ui, id, root, workspace);
    }
    separator(ui, area.take_left(gap));
    let area = area.take_left(widths[2]);
    let tip = format!("{} · {}", l("Switch branch", "切换分支"), branch);
    if selector(ui, row, "branch-picker", area, Icon::Branch, &branch, &tip, open == Some(false)).clicked {
        super::branch_picker::open(vs, ui, id, area);
    }
    area.right()
}

/// The button that adds a project; right-click for one over SSH.
pub(super) fn add_button(app: &mut App, ui: &mut Ui, b: Rect) {
    let tip = app.tip(l("Add Project", "添加项目"), "project.add") + &l(" · right-click for SSH", " · 右键可通过 SSH 添加");
    let add = icon_button(ui, Id::new("add-project"), b, Icon::Add, &tip, true, false);
    if add.clicked {
        app.present_add_project();
    }
    if add.secondary {
        let items = vec![
            MenuItem::new(l("Add Project…", "添加项目…"), |app| app.present_add_project()).shortcut("Ctrl+N"),
            MenuItem::new(l("Add Repository over SSH…", "通过 SSH 添加仓库…"), |app| app.present_add_ssh_project()),
        ];
        app.open_menu(ui.mouse(), items);
    }
}

/// The search over the projects: by name, and for a repository inside another by its path from there. Up and Down
/// select the projects found in turn, Enter picks one and ends the search, Escape ends it.
pub(super) fn search_field(app: &mut App, ui: &mut Ui, platform: &mut dyn Platform, rect: Rect) {
    let id = ids::project_search();
    if ui.has_focus(id) && !ui.is_consumed() {
        let step = match ui.key() {
            Some((Key::Down, mods)) if mods.none() => Some(1),
            Some((Key::Up, mods)) if mods.none() => Some(-1),
            Some((Key::PageDown, mods)) if mods.none() => Some(10),
            Some((Key::PageUp, mods)) if mods.none() => Some(-10),
            _ => None,
        };
        if let Some(step) = step {
            ui.consume();
            app.step_project_found(step);
        }
    }
    let Some(field) = app.project_search.as_mut() else { return };
    match components::filter_field_with(ui, platform, id, rect, field, &l("Search projects", "搜索项目"), Icon::Search) {
        FieldOutcome::Submit => app.pick_project_found(),
        FieldOutcome::Cancel => app.end_project_search(),
        _ => {}
    }
}

/// The divider between the projects in use and those set aside as less used (#64).
const DIVIDER_HEIGHT: f32 = 26.0;

/// The projects' list: all of them, or with the projects as tabs (#64) only those in the tab `tab` (its key), which
/// neither searches, nor shows the divider, nor drags.
pub(super) fn projects(app: &mut App, vs: &mut ViewState, ui: &mut Ui, rect: Rect, tab: Option<&str>) {
    let t = ui.theme;
    let row_h = t.s(40.0);
    let divider_h = t.s(DIVIDER_HEIGHT);
    let all = match tab {
        Some(key) => app.tab_lines(key),
        None => app.project_lines(),
    };
    let query = if tab.is_some() { String::new() } else { app.project_query() };
    let searching = !query.is_empty();
    let found = if query.is_empty() { HashSet::new() } else { app.project_matches(&query) };
    let lines = if query.is_empty() { all.clone() } else { app.project_lines_matching(&found) };
    // Room for the arrows only when something can be folded, so a plain list looks as it always did.
    let nested = all.iter().any(|line| match line {
        project_tree::Line::Project(r) => r.has_children || r.depth > 0,
        project_tree::Line::Group { .. } => true,
    });
    // Below the divider, the less used (#64); it shows once something is there, or while a drag could put it there.
    // While searching nothing folds, and nothing is dragged.
    if searching {
        app.project_drag = None;
    }
    let (kept, aside) = if tab.is_some() { (lines, Vec::new()) } else { app.project_sections(lines) };
    let aside_count = aside.iter().filter(|l| project_tree::top_level(l)).count();
    // A drag belongs to the whole list, not to a tab's.
    let drag_here = tab.is_none() && app.project_drag.is_some();
    let divider = !aside.is_empty() || drag_here;
    let folded = app.settings.inactive_folded && !searching;
    let first_aside = aside.first().map(|line| first_root(app, line));
    let item = |line: &project_tree::Line, aside: bool| -> Shown {
        let top = project_tree::top_level(line).then(|| (block_roots(app, line), app.line_path(line)));
        let kind = match line {
            project_tree::Line::Group { index, members } => Item::Group(app.settings.groups[*index].clone(), members.clone()),
            project_tree::Line::Project(r) => {
                let id = app.projects[r.index].id;
                let group = app.group_of_project(id).map(|g| app.settings.groups[g].clone());
                Item::Project(id, *r, r.parent.map(|p| app.projects[p].id), group)
            }
        };
        Shown { kind, aside, top, key: app.line_key(line) }
    };
    let mut items: Vec<Shown> = kept.iter().map(|l| item(l, false)).collect();
    if divider {
        items.push(Shown { kind: Item::Divider, aside: false, top: None, key: String::new() });
    }
    if !folded {
        items.extend(aside.iter().map(|l| item(l, true)));
    }
    // The rows picked with Ctrl or Shift (#121), of those shown.
    let shown_keys: Vec<String> = items.iter().filter(|s| !matches!(s.kind, Item::Divider)).map(|s| s.key.clone()).collect();
    let picked = app.project_picks.picked(&shown_keys);
    let picks = Picks { shown: &shown_keys, picked: &picked };
    // Each item's top in the list, and the list's height.
    let mut tops = Vec::with_capacity(items.len());
    let mut y = 0.0;
    for shown in &items {
        tops.push(y);
        y += if matches!(shown.kind, Item::Divider) { divider_h } else { row_h } + ROW_SPACING;
    }
    let content = (y - ROW_SPACING + BOTTOM_PADDING).max(0.0);
    let divider_top = items.iter().position(|s| matches!(s.kind, Item::Divider)).map(|i| tops[i]);

    let salt = if tab.is_some() { "tab" } else { "all" };
    let scroll = vs.scroll(Id::new("projects").with(salt));
    if tab.is_none() && std::mem::take(&mut app.reveal_selected_project) {
        // The selected project in sight, as a search that ended leaves the whole list.
        let at = items.iter().position(|s| matches!(s.kind, Item::Project(id, ..) if Some(id) == app.selected));
        if let Some(i) = at {
            scroll.offset = scroll.offset.min(tops[i]).max(tops[i] + row_h + BOTTOM_PADDING - rect.h);
        }
    }
    let mouse = ui.mouse();
    if drag_here {
        // Near an edge the list scrolls along.
        let edge = t.s(24.0);
        let most = (content - rect.h).max(0.0);
        if mouse.y < rect.y + edge && scroll.offset > 0.0 {
            scroll.offset = (scroll.offset - t.s(8.0)).max(0.0);
            ui.request_repaint();
        } else if mouse.y > rect.bottom() - edge && scroll.offset < most {
            scroll.offset = (scroll.offset + t.s(8.0)).min(most);
            ui.request_repaint();
        }
    }
    ui.block(Id::new("projects-back").with(salt), rect);
    scroll_area(ui, Id::new("projects-scroll").with(salt), rect, content, scroll);
    let offset = scroll.offset;

    // Where a drop would go: below the divider or above it, before the block whose middle is past the pointer.
    let mut drop_line: Option<f32> = None;
    let mut drop_on_divider = false;
    if let Some(drag) = app.project_drag.as_mut().filter(|_| drag_here) {
        let at = mouse.y - rect.y + offset;
        let below = divider_top.is_some_and(|d| at >= d);
        let slots: Vec<(ProjectId, f32)> = items
            .iter()
            .zip(&tops)
            .filter(|(s, _)| s.aside == below && s.top.is_some())
            .map(|(s, top)| (s.top.as_ref().map(|(roots, _)| roots[0]).unwrap_or_default(), *top))
            .collect();
        drag.aside = below;
        if below && folded {
            drag.before = first_aside;
            drop_on_divider = true;
        } else {
            let next = slots.iter().find(|(_, top)| top + row_h / 2.0 > at);
            drag.before = next.map(|(id, _)| *id);
            let end = if below { y } else { divider_top.unwrap_or(y) };
            let line_y = next.map_or(end, |(_, top)| *top) - ROW_SPACING / 2.0;
            if below && slots.is_empty() {
                drop_on_divider = true;
            } else {
                drop_line = Some(rect.y + line_y - offset);
            }
        }
    }

    let dragged = app.project_drag.as_ref().filter(|_| drag_here).map(|d| d.row);
    ui.clipped(rect, |ui| {
        for (shown, top) in items.into_iter().zip(tops) {
            let y = rect.y + top - offset;
            let h = if matches!(shown.kind, Item::Divider) { divider_h } else { row_h };
            let row = Rect::new(rect.x + t.s(8.0), y, rect.w - t.s(16.0), h);
            if row.bottom() < rect.y || row.y > rect.bottom() {
                continue;
            }
            let r = match shown.kind {
                // While searching nothing folds; the group is there for the projects found in it.
                Item::Group(folder, members) => group_row(app, ui, &folder, &members, row, query.is_empty(), picks),
                Item::Project(id, tree, parent, group) => {
                    // While searching nothing folds, so there are no arrows; a project shown only because one found
                    // is inside it is dimmed.
                    let (tree, dim) =
                        if query.is_empty() { (tree, false) } else { (project_tree::Row { has_children: false, ..tree }, !found.contains(&tree.index)) };
                    project_row(app, ui, id, row, tree, nested, parent, group, dim, picks)
                }
                Item::Divider => {
                    divider_row(app, ui, row, aside_count, folded, drop_on_divider, !searching);
                    continue;
                }
            };
            if dragged == Some(r.id) {
                ui.round(row, t.s(8.0), t.sidebar.alpha(0.55));
            }
            // A top-level row that is pulled along starts a drag.
            if let (Some((roots, path)), None, false, None) = (shown.top, dragged, searching, tab) {
                if r.dragging && (ui.mouse().y - ui.press_pos().y).abs() >= t.s(5.0) {
                    app.project_drag = Some(app::ProjectDrag { row: r.id, roots, path, before: None, aside: shown.aside });
                }
            }
        }
        if let Some(line_y) = drop_line {
            ui.round(Rect::new(rect.x + t.s(10.0), line_y - 1.0, rect.w - t.s(20.0), 2.0), 1.0, t.accent);
        }
    });
    if drag_here {
        let released = matches!(ui.event, Some(Event::MouseUp { button: MouseButton::Left, .. })) || !ui.st.buttons[0];
        if released {
            if let Some(drag) = app.project_drag.take() {
                if app.is_set_aside(&drag.path) != drag.aside {
                    app.set_aside(drag.path.clone(), drag.aside);
                }
                app.move_projects_before(&drag.roots, drag.before);
            }
        }
    }
    if !query.is_empty() && kept.is_empty() && aside.is_empty() {
        let text = l("No projects match", "没有匹配的项目");
        ui.label_with(Rect::new(rect.x, rect.y + t.s(12.0), rect.w, t.s(18.0)), &text, t.font(12.0), t.text3, Align::Center, Overflow::Ellipsis);
    }
}

enum Item {
    Group(PathBuf, Vec<usize>),
    Project(ProjectId, project_tree::Row, Option<ProjectId>, Option<PathBuf>),
    Divider,
}

/// An item of the list as shown: below the divider or not, and for a top-level row what a drag of it moves.
struct Shown {
    kind: Item,
    aside: bool,
    top: Option<(Vec<ProjectId>, PathBuf)>,
    /// What the row goes by among the rows picked (`App::line_key`).
    key: String,
}

/// Every row of the list (their keys), and those picked together (#121).
#[derive(Clone, Copy)]
struct Picks<'a> {
    shown: &'a [String],
    picked: &'a HashSet<String>,
}

impl Picks<'_> {
    /// Whether a row looks selected: one of those picked, or with none the one on screen.
    fn lit(&self, key: &str, on_screen: bool) -> bool {
        if self.picked.is_empty() { on_screen } else { self.picked.contains(key) }
    }
}

/// The top-level projects a block moves with: the project, or its group's.
fn block_roots(app: &App, line: &project_tree::Line) -> Vec<ProjectId> {
    match line {
        project_tree::Line::Group { members, .. } => members.iter().map(|i| app.projects[*i].id).collect(),
        project_tree::Line::Project(r) => vec![app.projects[r.index].id],
    }
}

fn first_root(app: &App, line: &project_tree::Line) -> ProjectId {
    block_roots(app, line).first().copied().unwrap_or_default()
}

/// The divider (#64): a click folds the less used away or shows them; projects are dragged across it.
fn divider_row(app: &mut App, ui: &mut Ui, row: Rect, count: usize, folded: bool, drop_here: bool, can_fold: bool) {
    let t = ui.theme;
    let r = ui.interact(Id::new("projects-divider"), row);
    if drop_here {
        ui.round(row, t.s(6.0), t.accent.alpha(0.16));
    } else if r.hovered && count > 0 {
        ui.round(row, t.s(6.0), t.hover);
    }
    let left = row.x + t.s(8.0);
    let gutter = Rect::new(left - t.s(5.0), row.y, t.s(16.0), row.h);
    let s = t.s(10.0);
    if count > 0 {
        let icon = if folded { Icon::ChevronRight } else { Icon::ChevronDown };
        ui.icon(icon, Rect::new(gutter.center().x - s / 2.0, gutter.center().y - s / 2.0, s, s), if r.hovered { t.text } else { t.text3 });
    }
    let label = if count == 0 { l("Drop here to set it aside as less used", "拖到这里，放进不常用") } else { lf!("Less Used · {count}", "不常用 · {count}") };
    let font = t.font_w(11.0, Weight::Medium);
    let text_x = gutter.right() + t.s(3.0);
    let mut right = row.right() - t.s(8.0);
    let changes = if folded { app.set_aside_changes() } else { 0 };
    if changes > 0 {
        let b = badge(ui, right, row.center().y, &changes.to_string(), t.chip, t.text2);
        right = b.x - t.s(6.0);
    }
    let w = ui.text_width(&label, font).min((right - text_x).max(0.0));
    ui.label_with(Rect::new(text_x, row.center().y - t.s(8.0), w, t.s(16.0)), &label, font, if drop_here { t.accent } else { t.text2 }, Align::Left, Overflow::Ellipsis);
    let line_x = text_x + w + t.s(8.0);
    if right > line_x {
        ui.hline(line_x, row.center().y, right - line_x, t.hairline);
    }
    if count > 0 {
        let tip = if folded {
            l("Show the less used projects · drag projects across the line to move them", "展开不常用的项目 · 把项目拖过这条线即可移进移出")
        } else {
            l("Fold the less used projects away · drag projects across the line to move them", "收起不常用的项目 · 把项目拖过这条线即可移进移出")
        };
        ui.tooltip(&r, &tip);
    }
    if r.clicked && can_fold && count > 0 {
        app.toggle_inactive_folded();
    }
    if r.secondary && count > 0 {
        let items = vec![
            MenuItem::new(if folded { l("Expand", "展开") } else { l("Collapse", "收起") }, |app| app.toggle_inactive_folded()),
            MenuItem::new(l("Move All Out of Less Used", "全部移出不常用"), |app| app.bring_all_back()),
        ];
        app.open_menu(ui.mouse(), items);
    }
}

/// A plain folder the user added, with its repositories under it (#32): it folds them away, and counts their changes.
fn group_row(app: &mut App, ui: &mut Ui, folder: &Path, members: &[usize], row: Rect, can_fold: bool, picks: Picks) -> Response {
    let t = ui.theme;
    let collapsed = can_fold && app.is_group_collapsed(folder);
    let inside = app.projects_in_group(members);
    let changes: usize = inside.iter().filter_map(|id| app.project(*id)).map(|p| p.changed_files().len()).sum();
    let repositories = inside.iter().filter_map(|id| app.project(*id)).filter(|p| p.worktree_of.is_none()).count();
    let key = project_tree::key(folder);
    let selected = app.group_in_view().is_some_and(|g| project_tree::key(&g) == key);
    let r = ui.interact(Id::new("group-row").with(&key), row);
    if picks.lit(&key, selected) {
        ui.round(row, t.s(8.0), t.selection);
    } else if r.hovered {
        ui.round(row, t.s(8.0), t.hover);
    }
    let left = row.x + t.s(8.0);
    let gutter = Rect::new(left - t.s(5.0), row.y, t.s(16.0), row.h);
    // The arrow folds the repositories away in the sidebar; a click elsewhere shows all their changes.
    let mut arrow_hit = false;
    if can_fold {
        let hit = ui.interact(Id::new("group-fold").with(&key), gutter);
        let s = t.s(10.0);
        let icon = if collapsed { Icon::ChevronRight } else { Icon::ChevronDown };
        ui.icon(icon, Rect::new(gutter.center().x - s / 2.0, gutter.center().y - s / 2.0, s, s), if hit.hovered { t.text } else { t.text3 });
        ui.tooltip(&hit, &if collapsed { l("Expand", "展开") } else { l("Collapse", "折叠") });
        arrow_hit = hit.hovered;
        if hit.clicked {
            app.toggle_group_collapsed(folder.to_path_buf());
        }
    }
    let text_x = if row.w < t.s(129.0) {
        gutter.right() + t.s(3.0)
    } else {
        let avatar = t.s(24.0);
        let mark = Rect::new(gutter.right() + t.s(3.0), row.center().y - avatar / 2.0, avatar, avatar);
        ui.round(mark, avatar * 0.28, t.chip);
        ui.icon(if collapsed { Icon::Folder } else { Icon::FolderOpen }, mark.inset(t.s(5.0)), t.text2);
        mark.right() + t.s(9.0)
    };
    let mut right = row.right() - t.s(8.0);
    if changes > 0 {
        let (fill, color) = if selected { (t.accent, t.on_accent) } else { (t.chip, t.text2) };
        let b = badge(ui, right, row.center().y, &changes.to_string(), fill, color);
        right = b.x - t.s(4.0);
    }
    let name = app::group_name(folder);
    ui.label(Rect::new(text_x, row.y + t.s(4.0), (right - text_x).max(0.0), t.s(17.0)), &name, t.font_w(13.0, Weight::Medium), t.text);
    let count = if repositories == 1 { l("1 repository", "1 个仓库") } else { lf!("{repositories} repositories", "{repositories} 个仓库") };
    ui.label_with(Rect::new(text_x, row.y + t.s(21.0), (right - text_x).max(0.0), t.s(16.0)), &count, t.font(11.0), t.text2, Align::Left, Overflow::Ellipsis);
    if !can_fold {
        ui.round(row, t.s(8.0), t.sidebar.alpha(0.5));
    }
    let mut tip = folder.display().to_string();
    if changes > 0 {
        tip.push('\n');
        tip.push_str(&lf!("{changes} changes in its repositories", "其中各仓库共有 {changes} 处改动"));
    }
    if !arrow_hit {
        ui.tooltip(&r, &tip);
    }
    // The release that ends a drag of it is not a click.
    let dragged = app.project_drag.as_ref().is_some_and(|d| d.row == r.id);
    if r.clicked && !arrow_hit && !dragged {
        app.click_project_row(&key, picks.shown, ui.mods());
        if app.tabs.list.is_some() && ui.mods().none() {
            app.end_project_search();
        }
    }
    if r.secondary && !picked_menu(app, &key, picks, ui.mouse()) {
        group_menu(app, folder.to_path_buf(), members.to_vec(), ui.mouse());
    }
    r
}

/// A right-click inside several picked rows (#121): they go together. False when the row isn't one of them, or none of
/// them can go: the row's own menu opens then.
fn picked_menu(app: &mut App, key: &str, picks: Picks, at: Point) -> bool {
    if !picks.picked.contains(key) {
        return false;
    }
    let n = app.removable_projects(picks.picked).len();
    if n == 0 {
        return false;
    }
    let title = if n == 1 {
        l("Remove 1 Project from DiffLens…", "从 DiffLens 中移除 1 个项目…")
    } else {
        lf!("Remove {n} Projects from DiffLens…", "从 DiffLens 中移除 {n} 个项目…")
    };
    let keys = picks.picked.clone();
    app.open_menu(at, vec![MenuItem::new(title, move |app| app.remove_picked_projects(keys))]);
    true
}

pub(super) fn group_menu(app: &mut App, folder: PathBuf, members: Vec<usize>, at: Point) {
    let collapsed = app.is_group_collapsed(&folder);
    let path = folder.display().to_string();
    let show = folder.clone();
    let aside = app.is_set_aside(&folder);
    let set = folder.clone();
    let (a, b, c, d, e, f) = (folder.clone(), folder.clone(), folder.clone(), folder.clone(), folder.clone(), folder);
    let items = vec![
        MenuItem::new(l("Show Changes of All Repositories", "查看所有仓库的改动"), move |app| app.select_group(show)),
        MenuItem::new(if collapsed { l("Expand", "展开") } else { l("Collapse", "折叠") }, move |app| app.toggle_group_collapsed(a)),
        MenuItem::new(if aside { l("Move Out of Less Used", "移出不常用") } else { l("Move to Less Used", "移到不常用") }, move |app| app.set_aside(set, !aside)),
        MenuItem::new(l("Reveal in File Explorer", "在资源管理器中显示"), move |app| app.requests.push(PlatformRequest::Reveal(b))),
        MenuItem::new(l("Copy Path", "复制路径"), move |app| app.copy_text(path)),
        MenuItem::new(l("Refresh", "刷新"), move |app| app.refresh_group(c)),
        MenuItem::separator(),
        MenuItem::new(l("Open Terminal Here", "在这里打开终端"), move |app| app.open_terminal_in_group(f)),
        MenuItem::separator(),
        MenuItem::new(l("Ungroup", "取消分组"), move |app| app.ungroup(d)),
        MenuItem::new(l("Remove from DiffLens…", "从 DiffLens 中移除…"), move |app| app.remove_group(e, members)),
    ];
    app.open_menu(at, items);
}

#[allow(clippy::too_many_arguments)]
fn project_row(
    app: &mut App,
    ui: &mut Ui,
    id: ProjectId,
    row: Rect,
    tree: project_tree::Row,
    nested: bool,
    parent: Option<ProjectId>,
    group: Option<PathBuf>,
    dim: bool,
    picks: Picks,
) -> Response {
    let t = ui.theme;
    // While a group's changes are on screen the group is what is selected, not the repository the diff is from.
    let selected = app.selected == Some(id) && app.group_in_view().is_none();
    let collapsed = app.is_collapsed(id);
    let hidden = app.hidden_changes(id);
    // Under its parent a repository goes by its path from there, and so it does in a group.
    let parent_key = parent.and_then(|p| app.project(p)).map(|p| project_tree::key(&p.url)).or(group.map(|g| project_tree::key(&g)));
    // Its own icon, looked for once the row first shows.
    let thumbnailer = app.icon_thumbnailer.clone().flatten();
    if let Some(p) = app.project_mut(id).filter(|p| p.worktree_of.is_none()) {
        p.look_for_icon(thumbnailer, false);
        if !p.icon_pictures.is_empty() {
            p.take_icon(ui.backend);
        }
    }
    let Some(p) = app.project(id) else { return ui.interact(Id::new("project-row").with(id), Rect::default()) };
    let avatar_name = p.name.clone();
    let icon = p.icon.clone();
    let url = p.url.clone();
    let (worktree, derived) = (p.worktree_of.is_some(), p.is_derived);
    // Under its parent a repository goes by its path from there ("services/core"); a work tree by its folder's
    // name, wherever that folder is.
    let name = match &parent_key {
        Some(parent) if !worktree && project_tree::key(&p.url).starts_with(&(parent.clone() + "/")) => {
            let full = p.url.to_string_lossy().replace('\\', "/");
            full.trim_end_matches('/').chars().skip(parent.chars().count() + 1).collect::<String>()
        }
        _ => p.name.clone(),
    };
    let remote = crate::core::ssh::location(&p.url).map(|at| at.target.label());
    let mut path = crate::core::ssh::display(&p.url);
    if worktree {
        path = format!("{} · {path}", l("Worktree", "Worktree"));
    }
    let error = p.error_message.clone();
    let count = p.changed_files().len() + hidden;
    if hidden > 0 {
        path.push('\n');
        path.push_str(&lf!("{hidden} changes folded away under it", "折叠起来的项目里有 {hidden} 处改动"));
    }
    let r = ui.interact(Id::new("project-row").with(id), row);
    let key = project_tree::key(&url);
    let fill = if picks.lit(&key, selected) {
        t.selection
    } else if r.hovered {
        t.hover
    } else {
        Color::TRANSPARENT
    };
    if fill.a > 0.0 {
        ui.round(row, t.s(8.0), fill);
    }
    // The arrow that folds the repositories inside, and the room each level takes.
    let mut left = row.x + t.s(8.0);
    let mut arrow_hit = false;
    if nested {
        let gutter = Rect::new(left + tree.depth as f32 * t.s(14.0) - t.s(5.0), row.y, t.s(16.0), row.h);
        if tree.has_children {
            let hit = ui.interact(Id::new("project-fold").with(id), gutter);
            let s = t.s(10.0);
            let icon = if collapsed { Icon::ChevronRight } else { Icon::ChevronDown };
            ui.icon(icon, Rect::new(gutter.center().x - s / 2.0, gutter.center().y - s / 2.0, s, s), if hit.hovered { t.text } else { t.text3 });
            ui.tooltip(&hit, &if collapsed { l("Expand", "展开") } else { l("Collapse", "折叠") });
            arrow_hit = hit.hovered;
            if hit.clicked {
                app.toggle_collapsed(id);
            }
        }
        left = gutter.right() + t.s(3.0);
    }
    let text_x = if row.w < t.s(129.0) {
        left
    } else {
        let avatar = t.s(24.0);
        let mark = Rect::new(left, row.center().y - avatar / 2.0, avatar, avatar);
        if worktree {
            // A work tree of the repository above, not a repository of its own: a quiet mark, no monogram.
            ui.round(mark, avatar * 0.28, t.chip);
            ui.icon(Icon::Copy, mark.inset(t.s(6.0)), t.text2);
        } else if let Some((image, size)) = &icon {
            components::project_icon(ui, mark, image, *size);
        } else {
            components::avatar(ui, mark, &avatar_name);
        }
        mark.right() + t.s(9.0)
    };
    let mut right = row.right() - t.s(8.0);

    // What sits at the end of the row: a warning, or how many files changed.
    if let Some(message) = &error {
        let s = t.s(13.0);
        let w = Rect::new(right - s, row.center().y - s / 2.0, s, s);
        ui.icon(Icon::Warning, w, Color::hex(0xF0A030));
        let hover = ui.interact(Id::new("project-error").with(id), w.inset(-t.s(3.0)));
        ui.tooltip(&hover, message);
        right = w.x - t.s(4.0);
    } else if count > 0 && right - text_x > t.s(78.0) {
        let (fill, color) = if selected { (t.accent, t.on_accent) } else { (t.chip, t.text2) };
        let b = badge(ui, right, row.center().y, &count.to_string(), fill, color);
        right = b.x - t.s(4.0);
    }
    // A terminal is open here; orange once it rings for attention (an agent waiting on you).
    if app.terminals.has_sessions(id) {
        let waiting = app.terminals.needs_attention(id);
        let s = t.s(14.0);
        let icon = Rect::new(right - s, row.center().y - s / 2.0, s, s);
        let color = if waiting { Color::hex(if t.dark { 0xFF9F0A } else { 0xFF9500 }) } else { t.text3 };
        ui.icon(Icon::WindowConsole, icon, color);
        let hover = ui.interact(Id::new("project-terminal").with(id), icon.inset(-t.s(3.0)));
        let tip = if waiting { l("A terminal here wants attention", "这里有终端在等你") } else { l("Has open terminals", "有打开的终端") };
        ui.tooltip(&hover, &tip);
        if hover.clicked {
            app.select(id);
        }
        right = icon.x - t.s(4.0);
    }
    // On another computer (#13).
    if let Some(host) = &remote {
        let s = t.s(13.0);
        let icon = Rect::new(right - s, row.center().y - s / 2.0, s, s);
        ui.icon(Icon::Globe, icon, t.text3);
        let hover = ui.interact(Id::new("project-remote").with(id), icon.inset(-t.s(3.0)));
        ui.tooltip(&hover, &lf!("On {host}, over SSH", "在 {host} 上，通过 SSH"));
        right = icon.x - t.s(4.0);
    }
    let name_rect = Rect::new(text_x, row.y + t.s(4.0), (right - text_x).max(0.0), t.s(17.0));
    ui.label(name_rect, &name, t.font_w(13.0, Weight::Medium), t.text);
    let branch_rect = Rect::new(text_x, row.y + t.s(21.0), (right - text_x).max(0.0), t.s(16.0));
    let label_hit = branch_label(app, ui, id, branch_rect);

    if dim {
        // Faded into the sidebar, as the Mac version shows it at half strength.
        ui.round(row, t.s(8.0), t.sidebar.alpha(0.5));
    }
    ui.tooltip(&r, &path);
    // The release that ends a drag of it is not a click.
    let dragged = app.project_drag.as_ref().is_some_and(|d| d.row == r.id);
    if r.clicked && !label_hit && !arrow_hit && !dragged {
        app.click_project_row(&key, picks.shown, ui.mods());
        if app.tabs.list.is_some() && ui.mods().none() {
            app.end_project_search();
        }
    }
    if r.secondary && !picked_menu(app, &key, picks, ui.mouse()) {
        project_menu(app, id, ui.mouse(), tree.has_children, derived, tree.depth == 0);
    }
    r
}

/// The branch under a project's name. A click opens that project's branches and commit graph.
/// Returns whether the pointer is on it (so the row's own click leaves it alone).
fn branch_label(app: &mut App, ui: &mut Ui, id: ProjectId, rect: Rect) -> bool {
    let t = ui.theme;
    let Some(p) = app.project(id) else { return false };
    let label = p.branch_label();
    let activity = p.activity.clone();
    let (ahead, behind) = (p.status.ahead, p.status.behind);
    let operation = p.status.operation.map(|o| o.title());
    let upstream = p.status.upstream.clone();
    let open = app.popup == Some(Popup::GitGraph) && app.git_graph.project == Some(id);

    // Measure first: the highlight hugs the content.
    let font = t.font(11.0);
    let small = t.font_w(10.5, Weight::Medium);
    let icon = t.s(11.0);
    let gap = t.s(3.0);
    let mut extras: Vec<(String, Color)> = Vec::new();
    if activity.is_none() {
        if ahead > 0 {
            extras.push((format!("↑{ahead}"), Color::TRANSPARENT));
        }
        if behind > 0 {
            extras.push((format!("↓{behind}"), Color::TRANSPARENT));
        }
    }
    if let Some(op) = &operation {
        extras.push((op.clone(), Color::hex(0xF0A030)));
    }
    let extras_w: f32 = extras.iter().map(|(s, _)| ui.text_width(s, small).ceil() + gap).sum();
    let spinner_w = if activity.is_some() { t.s(10.0) + gap } else { 0.0 };
    let chevron = t.s(9.0);
    let fixed = icon + gap + spinner_w + extras_w + chevron;
    let name_w = ui.text_width(&label, font).ceil().min((rect.w - fixed - t.s(8.0)).max(t.s(20.0)));
    let content_w = fixed + name_w;
    let hit = Rect::new(rect.x - t.s(4.0), rect.y, content_w + t.s(8.0), rect.h);
    let r = ui.interact(Id::new("branch-label").with(id), hit);
    let lit = r.hovered || open;
    if lit {
        ui.round(hit.inset_xy(0.0, t.s(0.5)), t.s(4.0), t.text.alpha(0.1));
    }
    let color = if lit { t.text } else { t.text2 };
    let cy = rect.center().y;
    let mut x = rect.x;
    ui.icon(Icon::Branch, Rect::new(x, cy - icon / 2.0, icon, icon), color);
    x += icon + gap;
    ui.label_with(Rect::new(x, rect.y, name_w + 1.0, rect.h), &label, font, color, Align::Left, Overflow::EllipsisMiddle);
    x += name_w + gap;
    if activity.is_some() {
        components::spinner(ui, Point::new(x + t.s(5.0), cy), t.s(5.0), color);
        x += spinner_w;
    }
    for (text, c) in &extras {
        let w = ui.text_width(text, small).ceil();
        let c = if c.a > 0.0 { *c } else { color };
        ui.label_with(Rect::new(x, rect.y, w + 1.0, rect.h), text, small, c, Align::Left, Overflow::Clip);
        x += w + gap;
    }
    if lit {
        ui.icon(Icon::ChevronDown, Rect::new(x, cy - chevron / 2.0, chevron, chevron), color);
    }

    let mut tip: Vec<String> = Vec::new();
    if let Some(a) = &activity {
        tip.push(a.to_string());
    }
    if let Some(u) = upstream {
        tip.push(lf!("Tracking {u}", "跟踪 {u}"));
    }
    tip.push(app.tip(l("Branches and commit graph", "分支与提交树"), "git.graph"));
    ui.tooltip(&r, &tip.join("\n"));
    if r.clicked {
        app.toggle_git_graph_for(id);
    }
    r.hovered
}

pub(super) fn project_menu(app: &mut App, id: ProjectId, at: Point, has_children: bool, derived: bool, top_level: bool) {
    let Some(p) = app.project(id) else { return };
    let url = p.url.clone();
    let (up, down) = (app.can_move_project(id, -1), app.can_move_project(id, 1));
    let collapsed = app.is_collapsed(id);
    let aside = app.is_set_aside(&url);
    let set = url.clone();
    let path = url.to_string_lossy().to_string();
    let remote = crate::core::ssh::is_remote(&url);
    let path = if remote { crate::core::ssh::display(&url) } else { path };
    let mut items = Vec::new();
    // On another computer (#13): no editor or file manager here can open it.
    if !remote {
        items.push(app.open_project_in_editor_item(id));
        items.push(MenuItem::new(l("Reveal in File Explorer", "在资源管理器中显示"), move |app| app.requests.push(PlatformRequest::Reveal(url))));
    }
    items.push(MenuItem::new(l("Copy Path", "复制路径"), move |app| app.copy_text(path)));
    items.push(MenuItem::new(l("Refresh", "刷新"), move |app| app.refresh_and_discover(id)));
    items.push(MenuItem::separator());
    items.push(MenuItem::new(l("Open Terminal Here", "在这里打开终端"), move |app| app.open_terminal_in_project(id)));
    items.extend(app.run_script_item(id, at));
    // Worktrees of a repository here (#104).
    if !remote {
        items.push(MenuItem::separator());
        items.push(MenuItem::new(l("New Worktree…", "新建 worktree…"), move |app| app.new_worktree(id)));
        if app.project(id).is_some_and(|p| p.worktree_of.is_some()) {
            items.push(MenuItem::new(l("Remove Worktree", "删除 worktree"), move |app| app.remove_worktree(id)));
        }
    }
    items.push(MenuItem::separator());
    if has_children {
        let title = if collapsed { l("Expand", "展开") } else { l("Collapse", "折叠") };
        items.push(MenuItem::new(title, move |app| app.toggle_collapsed(id)));
    }
    // A work tree git lists follows git: nothing to order or to remove here.
    if !derived {
        items.extend([
            MenuItem::new(l("Move Up", "上移"), move |app| app.move_project(id, -1)).disabled(!up),
            MenuItem::new(l("Move Down", "下移"), move |app| app.move_project(id, 1)).disabled(!down),
        ]);
        // Below the sidebar's divider, or back (#64): a project at the top level, as a group's go with their group.
        if top_level {
            let title = if aside { l("Move Out of Less Used", "移出不常用") } else { l("Move to Less Used", "移到不常用") };
            items.push(MenuItem::new(title, move |app| app.set_aside(set, !aside)));
        }
        items.extend([
            MenuItem::separator(),
            MenuItem::new(l("Remove from DiffLens", "从 DiffLens 中移除"), move |app| app.remove_project(id)),
        ]);
    }
    app.open_menu(at, items);
}

pub(super) fn update_status(app: &mut App, ui: &mut Ui, rect: Rect) {
    let t = ui.theme;
    // A newer release: a quiet pill until it is installed or skipped (just the arrow when the sidebar is narrow);
    // while it downloads, how far it has got, then Restart to finish it (#67).
    use crate::app::update::Install;
    let pill = match &app.update.install {
        Some(install @ Install::Downloading { version, .. }) => {
            Some((install.progress_text(), lf!("Downloading DiffLens {version}…", "正在下载 DiffLens {version}…"), install.fraction().or(Some(0.0))))
        }
        Some(Install::Ready { version, .. }) => Some((l("Restart", "重启"), lf!("Restart to update to DiffLens {version}", "重启以更新到 DiffLens {version}"), None)),
        None => app.update_offered().map(|release| {
            let v = &release.version;
            (l("Update", "更新"), lf!("DiffLens {v} is available", "DiffLens {v} 已发布"), None)
        }),
    };
    if let Some((text, tip, fraction)) = pill {
        let font = t.font_w(11.0, Weight::Semibold);
        let glyph = t.s(12.0);
        let full = t.s(8.0) + glyph + t.s(4.0) + ui.text_width(&text, font).ceil() + t.s(9.0);
        let right = rect.right() - t.s(6.0);
        if right < rect.x + t.s(32.0) { return; }
        let w = if right - full >= rect.x + t.s(8.0) { full } else { t.s(26.0) };
        let r = Rect::new(right - w, rect.center().y - t.s(11.0), w, t.s(22.0));
        let hit = ui.interact(Id::new("footer-update"), r);
        ui.round(r, t.s(11.0), t.accent.alpha(if hit.hovered { 0.24 } else { 0.14 }));
        if let Some(f) = fraction {
            ui.push_clip(Rect::new(r.x, r.y, r.w * f, r.h));
            ui.round(r, t.s(11.0), t.accent.alpha(0.22));
            ui.pop_clip();
        }
        let gx = if w == full { r.x + t.s(8.0) } else { r.center().x - glyph / 2.0 };
        ui.icon(Icon::ArrowDownload, Rect::new(gx, r.center().y - glyph / 2.0, glyph, glyph), t.accent);
        if w == full {
            ui.label_with(Rect::new(gx + glyph + t.s(4.0), r.y, r.right() - gx - glyph - t.s(4.0), r.h), &text, font, t.accent, Align::Left, Overflow::Clip);
        }
        ui.tooltip(&hit, &tip);
        if hit.clicked {
            app.show_update_dialog();
        }
    }
}

fn welcome_icon(app: &mut App, ui: &mut Ui, platform: &mut dyn Platform, glyph: Rect) {
    let pixels = (glyph.w * ui.painter.scale()).round() as u32;
    if app.app_icon.as_ref().is_none_or(|(p, _)| *p != pixels) {
        app.app_icon = platform.app_icon(pixels).map(|png| (pixels, crate::paint::ImageSource::new(png)));
    }
    if let Some((_, icon)) = &app.app_icon {
        ui.painter.image(icon, glyph);
    } else {
        ui.icon(Icon::Branch, glyph.inset(glyph.w * 0.12), ui.theme.accent);
    }
}

fn welcome_action(ui: &mut Ui, id: &str, bounds: Rect, icon: Icon, title: &str, shortcut: Option<&str>) -> bool {
    let t = ui.theme;
    let hit = ui.interact(Id::new(id), bounds);
    let primary = shortcut.is_some();
    let fill = if primary { t.accent } else { t.elevated };
    let ink = if primary { t.on_accent } else { t.text };
    let fill = if hit.dragging { t.pressed.over(fill) } else if hit.hovered { t.hover.over(fill) } else { fill };
    ui.round(bounds, t.s(7.0), fill);
    if !primary {
        ui.painter.stroke_round_rect(bounds.inset(0.5), t.s(7.0), 1.0, t.hairline.lerp(t.text3, 0.25));
    }
    let font = if primary { t.font_w(14.0, Weight::Semibold) } else { t.font_w(12.5, Weight::Medium) };
    let size = t.s(if primary { 18.0 } else { 16.0 });
    let gap = t.s(7.0);
    let width = ui.text_width(title, font).ceil() + size + gap;
    let mut content = bounds.inset_xy(t.s(8.0), 0.0);
    let caps = shortcut.unwrap_or_default();
    let cap_w = components::key_caps_width(ui, caps, 11.0);
    let extra = if cap_w > 0.0 && width + gap * 2.0 + cap_w <= content.w { gap * 2.0 + cap_w } else { 0.0 };
    content = content.centered(Size::new((width + extra).min(content.w), content.h));
    if extra > 0.0 {
        let cap = content.take_right(cap_w).centered(Size::new(cap_w, t.s(19.0)));
        ui.round(cap, t.s(4.0), ink.alpha(0.16));
        ui.label_with(cap, caps, t.font_w(11.0, Weight::Medium), ink, Align::Center, Overflow::Clip);
        content.take_right(gap * 2.0);
    }
    let glyph = content.take_left(size);
    ui.icon(icon, glyph.centered(Size::new(size, size)), if primary || hit.hovered { ink } else { t.text2 });
    content.take_left(gap);
    ui.label(content, title, font, ink);
    hit.clicked
}

fn recent_project(ui: &mut Ui, row: Rect, path: &Path) -> bool {
    let t = ui.theme;
    let hit = ui.interact(Id::new("welcome-recent").with(path), row);
    if hit.hovered || hit.dragging {
        ui.round(row, t.s(6.0), if hit.dragging { t.pressed } else { t.hover });
    }
    let mut text = row.inset_xy(t.s(8.0), 0.0);
    let glyph = text.take_left(t.s(16.0));
    ui.icon(Icon::Folder, glyph.centered(Size::new(glyph.w, glyph.w)), if hit.hovered { t.accent } else { t.text2 });
    text.take_left(t.s(8.0));
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    let font = t.font_w(13.0, Weight::Medium);
    let w = (ui.text_width(&name, font).ceil() + 1.0).min(text.w * 0.5);
    ui.label(text.take_left(w), &name, font, t.text);
    text.take_left(t.s(12.0));
    if let Some(parent) = path.parent() {
        ui.label_with(text, &parent.to_string_lossy(), t.font(12.0), t.text2, Align::Right, Overflow::EllipsisMiddle);
    }
    ui.tooltip(&hit, &path.to_string_lossy());
    hit.clicked
}

/// The primary actions stay in view at large interface sizes, with recent repositories in the remaining space.
pub fn welcome(app: &mut App, ui: &mut Ui, platform: &mut dyn Platform, area: Rect) {
    let t = ui.theme;
    let compact = area.h < t.s(320.0);
    let glyph = if area.h < t.s(236.0) { 0.0 } else if compact { t.s(46.0) } else { t.s(74.0) };
    let brand_h = if glyph > 0.0 { glyph + t.s(14.0) } else { 0.0 };
    let heading_h = if compact { t.s(52.0) } else { t.s(86.0) };
    let actions_h = t.s(122.0);
    let base_h = brand_h + heading_h + actions_h;
    let recent_header = t.s(50.0);
    let row_h = t.s(34.0);
    let available_rows = ((area.h - base_h - recent_header - t.s(24.0)) / row_h) as usize;
    let count = app.settings.recent_projects.len().min(3).min(available_rows);
    let height = base_h + if count > 0 { recent_header + count as f32 * row_h } else { 0.0 };
    let width = t.s(332.0).min((area.w - t.s(24.0)).max(0.0));
    let mut body = area.centered(Size::new(width, height)).snapped(ui.painter.scale());
    if glyph > 0.0 {
        welcome_icon(app, ui, platform, body.take_top(glyph).centered(Size::new(glyph, glyph)));
        body.take_top(t.s(14.0));
    }
    let mut heading = body.take_top(heading_h);
    ui.label_with(heading.take_top(t.s(36.0)), "DiffLens", t.font_w(28.0, Weight::Semibold), t.text, Align::Center, Overflow::Clip);
    if !compact {
        heading.take_top(t.s(4.0));
        let detail = l("Review changes and explore Git history", "查看代码变更与提交历史");
        ui.label_with(heading.take_top(t.s(22.0)), &detail, t.font(13.0), t.text2, Align::Center, Overflow::Ellipsis);
    }
    let mut actions = body.take_top(actions_h);
    let open = l("Open Local Repository", "打开本地仓库");
    let shortcut = app.shortcut_label("project.add");
    if welcome_action(ui, "welcome-add", actions.take_top(t.s(42.0)), Icon::FolderOpen, &open, Some(&shortcut)) {
        app.present_add_project();
    }
    actions.take_top(t.s(10.0));
    let mut pair = actions.take_top(t.s(36.0));
    let gap = t.s(10.0);
    let clone = pair.take_left(((pair.w - gap) / 2.0).floor());
    pair.take_left(gap);
    let clone_title = if app.cloning { l("Cloning…", "正在克隆…") } else { l("Clone Repository", "克隆仓库") };
    if welcome_action(ui, "welcome-clone", clone, Icon::ArrowDownload, &clone_title, None) {
        app.present_clone();
    }
    if welcome_action(ui, "welcome-add-ssh", pair, Icon::Globe, &l("Connect via SSH", "通过 SSH 连接"), None) {
        app.present_add_ssh_project();
    }
    let drop = l("Or drop a repository folder anywhere in this window", "也可以将仓库文件夹拖到此窗口");
    ui.label_with(actions.take_bottom(t.s(20.0)), &drop, t.font(12.0), t.text2, Align::Center, Overflow::Ellipsis);

    if count > 0 {
        let mut header = body.take_top(recent_header);
        let title = header.take_bottom(t.s(26.0)).inset_xy(t.s(8.0), 0.0);
        components::section_label(ui, title.x, title.center().y, title.w, &l("Recent Repositories", "最近打开的仓库"));
        for path in app.settings.recent_projects.iter().take(count) {
            if recent_project(ui, body.take_top(row_h), path) {
                if path.is_dir() {
                    app.add_projects(vec![path.clone()]);
                } else {
                    app.show_toast(l("Repository folder is unavailable", "仓库文件夹不可用"));
                }
                break;
            }
        }
    }
}

/// Shown instead of a project's panels (or the welcome) when it needs Git and none is found. Repositories inside WSL
/// work without it, with the distro's own git (#112): with WSL there, the page says so and offers to add one.
pub fn git_missing(app: &mut App, ui: &mut Ui, platform: &mut dyn Platform, area: Rect) {
    let t = ui.theme;
    let distros = app.wsl_distros.get_or_insert_with(|| platform.wsl_distros()).clone();
    let button_h = t.s(32.0);
    let link_h = if distros.is_empty() { 0.0 } else { t.s(14.0) + t.s(20.0) };
    let detail = if distros.is_empty() {
        l(
            "Install Git from git-scm.com, then check again.",
            "请从 git-scm.com 安装 Git，装好后再检查一次。",
        )
    } else {
        l(
            "Folders on Windows need Git for Windows: install it from git-scm.com (the default options are fine), then check again. Repositories inside WSL work without it, with the distro's own git.",
            "Windows 里的文件夹要用 Git for Windows：请从 git-scm.com 安装（默认选项即可），装好后再检查一次。WSL 里的仓库不用装，用的是发行版自己的 git。",
        )
    };
    let (glyph, y) = super::notice_layout(ui, area, &l("DiffLens needs Git", "DiffLens 需要 Git"), &detail, button_h + link_h);
    ui.icon(Icon::Cube, glyph.inset(t.s(4.0)), t.text3);
    let download = l("Download Git", "下载 Git");
    let again = l("Check Again", "重新检查");
    let w1 = button_width(ui, &download) + t.s(8.0);
    let w2 = button_width(ui, &again) + t.s(8.0);
    let gap = t.s(10.0);
    let x = area.center().x - (w1 + gap + w2) / 2.0;
    if button(ui, Id::new("git-download"), Rect::new(x, y, w1, button_h), &download, ButtonKind::Primary, true).clicked {
        app.requests.push(PlatformRequest::OpenUrl("https://git-scm.com/downloads".into()));
    }
    if button(ui, Id::new("git-again"), Rect::new(x + w1 + gap, y, w2, button_h), &again, ButtonKind::Secondary, true).clicked {
        app.check_git_again();
    }
    // The picker opens on the default distro's files, which hold its repositories.
    if let Some(distro) = distros.first() {
        let link = l("Add a Repository in WSL…", "添加 WSL 里的仓库…");
        let font = t.font(12.0);
        let lw = ui.text_width(&link, font).ceil() + t.s(8.0);
        let lr = Rect::new(area.center().x - lw / 2.0, y + button_h + t.s(14.0), lw, t.s(20.0));
        let hit = ui.interact(Id::new("git-add-wsl"), lr);
        if hit.hovered {
            ui.round(lr, t.s(5.0), t.hover);
        }
        ui.label_with(lr, &link, font, t.accent, Align::Center, Overflow::Clip);
        if hit.clicked {
            app.present_add_wsl_project(distro);
        }
    }
}
