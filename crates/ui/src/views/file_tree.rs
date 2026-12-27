//! The project's file tree. Single-child directory chains share a row and
//! indentation tightens as the tree gets deeper.

use super::components::{self, ListView, ViewState, LIST_PAD};
use crate::theme::radii;
use crate::app::edits::can_rollback;
use crate::app::file_tree::{self, TreeRow};
use crate::app::project::ProjectId;
use crate::app::{ids, App, MenuItem, PlatformRequest};
use crate::core::git::ChangeKind;
use crate::core::lang::l;
use crate::geom::Rect;
use crate::icons::Icon;
use crate::input::Key;
use crate::paint::{ColorRun, Overflow, TextRequest, TextStyle, Weight};
use crate::platform::Platform;
use crate::text_field::FieldOutcome;
use crate::ui::{Align, Id, Ui};
use crate::widgets::icon_button;

const ROW_HEIGHT: f32 = 26.0;
const LEADING: f32 = 8.0;

pub fn file_tree(app: &mut App, vs: &mut ViewState, ui: &mut Ui, platform: &mut dyn Platform, rect: Rect) {
    let Some(id) = app.selected else { return };
    let t = ui.theme;
    let mut area = rect;

    // The filter and its buttons.
    let top = super::workspace::files_header(app, ui, area.take_top(t.s(38.0)));
    ui.hline(area.x, area.y, area.w, t.hairline);
    area.take_top(1.0);
    let filter = Id::new("tree-filter");
    let Some(p) = app.project_mut(id) else { return };
    let was_filtering = !p.tree_filter.text.is_empty();
    // Prefer four evenly spaced buttons to a text field too short to edit.
    // While typing, give the field the room occupied by the tree actions.
    let size = t.s(24.0);
    let gap = t.s(6.0);
    let step = size + gap;
    let wide = top.w >= 3.0 * step + t.s(96.0);
    let searching = ui.has_focus(filter) || was_filtering;
    let compact = top.w < 4.0 * step + t.s(2.0) || (!wide && searching);
    let field_only = compact && searching && top.w < step + t.s(78.0);
    let collapse = Rect::new(top.right() - gap - size, top.y + t.s(7.0), size, size);
    let locate = collapse.offset(-step, 0.0);
    let ignored = locate.offset(-step, 0.0);
    let end = if field_only { top.right() } else if compact { collapse.x } else { ignored.x };
    let outcome = if wide || searching {
        let field = Rect::new(top.x + t.s(4.0), top.y + t.s(6.0), (end - gap - top.x - t.s(4.0)).max(0.0), t.s(26.0));
        let hint = if field.w < t.s(98.0) { l("Find", "查找") } else { l("Filter files", "筛选文件") };
        components::filter_field(ui, platform, filter, field, &mut p.tree_filter, &hint)
    } else {
        let search = Rect::new(end - step, collapse.y, size, size);
        if icon_button(ui, Id::new("tree-search"), search, Icon::Search, &l("Filter files", "筛选文件"), true, false).clicked {
            app.focus_request = Some(filter);
        }
        FieldOutcome::Ignored
    };
    if outcome == FieldOutcome::Changed {
        filter_changed(app, id, was_filtering);
    } else if matches!(outcome, FieldOutcome::Submit | FieldOutcome::Cancel) {
        if outcome == FieldOutcome::Cancel {
            if let Some(p) = app.project_mut(id) {
                p.tree_filter.set_text("");
            }
            filter_changed(app, id, was_filtering);
        }
        app.focus_request = Some(ids::tree());
    }

    if vs.appeared(Id::new("file-tree").with(id)) {
        if let Some(p) = app.project_mut(id) {
            p.load_tree();
        }
    }
    let Some(p) = app.project(id) else { return };
    let loaded = p.tree_index().is_some();
    let loading = p.is_loading_tree;
    let filtering = !p.tree_filter.text.trim().is_empty();
    let rows = if loaded { p.tree_rows() } else { Vec::new() };
    let any_open = rows.iter().any(|row| row.is_directory && row.expanded);
    let can_expand = !filtering && rows.iter().any(|row| row.is_directory);
    let (expansion_icon, expansion_tip) = if any_open {
        (Icon::ArrowCollapseAll, l("Collapse All", "全部折叠"))
    } else {
        (Icon::ArrowExpandAll, l("Expand All", "全部展开"))
    };
    let showing = app.settings.show_ignored_files;
    let follow = app.settings.follow_file;
    let follow_item = || MenuItem::new(l("Always Select Opened File", "始终定位打开的文件"), |app| {
        app.settings.follow_file = !app.settings.follow_file;
        app.settings.save();
    }).checked(follow);
    if compact && !field_only {
        if icon_button(ui, Id::new("tree-options"), collapse, Icon::MoreHorizontal, &l("File Tree Options", "目录选项"), true, false).clicked {
            app.open_menu(ui.mouse(), vec![
                MenuItem::new(l("Select Opened File", "定位当前文件"), App::locate_in_tree),
                follow_item(),
                MenuItem::new(l("Show Ignored Files", "显示被忽略的文件"), App::toggle_ignored_files).checked(showing),
                MenuItem::new(expansion_tip, move |app| set_expansion(app, id, !any_open)).disabled(!can_expand),
            ]);
        }
    } else if !compact {
        if icon_button(ui, Id::new("tree-ignored"), ignored, Icon::Eye, &l("Show Ignored Files", "显示被忽略的文件"), true, showing).clicked {
            app.toggle_ignored_files();
        }
        let r = icon_button(ui, Id::new("tree-locate"), locate, Icon::Target, &l("Select Opened File (Alt+F1)", "定位当前文件 (Alt+F1)"), true, follow);
        if r.clicked {
            app.locate_in_tree();
        }
        if r.secondary {
            app.open_menu(ui.mouse(), vec![follow_item()]);
        }
        if icon_button(ui, Id::new("tree-collapse"), collapse, expansion_icon, &expansion_tip, can_expand, false).clicked {
            set_expansion(app, id, !any_open);
            ui.request_repaint();
        }
    }
    if !loaded {
        if loading {
            components::spinner(ui, area.center(), t.s(8.0), t.text3);
        }
        return;
    }
    let Some(p) = app.project(id) else { return };
    if rows.is_empty() {
        let (icon, title) = if filtering { (Icon::Filter, l("No files match", "没有匹配的文件")) } else { (Icon::Folder, l("No files", "没有文件")) };
        components::empty_state(ui, area, icon, &title, "");
        return;
    }
    let list_key = ids::tree().with(("memory", id));
    let row_h = t.s(ROW_HEIGHT);
    let deepest = rows.iter().map(|r| r.depth).max().unwrap_or(0).max(1) as f32;
    let indent = t.s(12.0).min((area.w * 0.3 / deepest).floor().max(5.0));
    let selected = p.tree_selected_id.clone();
    let guide = if filtering { None } else { active_guide(&rows, selected.as_deref()) };
    let on_screen = app.viewer.request.as_ref().filter(|r| r.root == p.url).map(|r| TreeRow::file_id(&r.path));
    let flash = p.tree_flash.as_ref().map(|(f, _)| f.clone());
    let center = p.tree_reveal;
    let row_ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let focused = ui.has_focus(ids::tree());

    // Typing in the tree filters it (speed search).
    let mut filter_text_changed = false;
    if let Some(p) = app.project_mut(id) {
        filter_text_changed = components::speed_search(ui, focused, &mut p.tree_filter);
    }
    if filter_text_changed {
        filter_changed(app, id, was_filtering);
        return;
    }

    let view = ListView::new(ids::tree(), area, row_h, &row_ids, selected.as_deref()).center(center).draggable();
    let result = components::list(ui, vs.list(list_key), view, |ui, i, rect, selected, _focused| {
        if selected {
            ui.round(Rect::new(rect.x, rect.y + t.s(4.0), t.s(2.0), rect.h - t.s(8.0)), radii::HAIRLINE, t.accent);
        }
        let row = &rows[i];
        let guide_level = guide.as_ref().and_then(|(level, prefix)| (row.depth > *level && row.path.starts_with(prefix.as_str())).then_some(*level));
        draw_row(ui, row, rect, indent, filtering, guide_level, flash.as_deref() == Some(row.id.as_str()), on_screen.as_deref() == Some(row.id.as_str()));
        // The whole path, as on the Mac: a filtered row's name can be cut short (#90).
        let row_id = ids::tree().with(("row", &row.id));
        let hover = crate::ui::Response { id: row_id, rect, hovered: ui.is_hovered(row_id), ..Default::default() };
        ui.tooltip(&hover, &row_tooltip(row));
    });
    if center {
        if let Some(p) = app.project_mut(id) {
            p.tree_reveal = false;
        }
    }

    if let Some(Some(sel)) = result.select.clone() {
        if let Some(p) = app.project_mut(id) {
            p.tree_selected_id = Some(sel);
        }
        app.tree_selection_changed(id);
    }
    if let Some(i) = result.clicked {
        if rows[i].is_directory {
            toggle(app, id, &rows[i]);
        }
    }
    // A drag starts inside the tree, where it moves the row into the folder it is let go on (#81); once it leaves the
    // tree it goes on to other apps as the file.
    if let Some(i) = result.drag {
        app.tree_drag = Some(file_tree::TreeDrag { project: id, path: rows[i].path.clone(), is_directory: rows[i].is_directory });
    }
    if let Some(drag) = app.tree_drag.clone().filter(|d| d.project == id) {
        let mouse = ui.mouse();
        let offset = vs.list(list_key).scroll.offset;
        let pad = t.s(LIST_PAD);
        let row_at = |y: f32| -> Option<usize> {
            let i = ((y - area.y + offset - pad) / row_h).floor();
            (i >= 0.0 && (i as usize) < rows.len()).then_some(i as usize)
        };
        let over = if area.contains(mouse) { row_at(mouse.y) } else { None };
        if result.dragging.is_some() && !area.contains(mouse) {
            app.tree_drag = None;
            app.drag_out(id, vec![drag.path.clone()]);
        } else if result.dragging.is_some() {
            // The folder it would land in, lit up.
            if let Some(row) = over.map(|i| &rows[i]).filter(|row| file_tree::drop_destination(&drag.path, row).is_some()) {
                let folder = if row.is_directory { row.path.clone() } else { row.parent_path().to_string() };
                if let Some(at) = rows.iter().position(|r| r.is_directory && r.path == folder) {
                    let rect = Rect::new(area.x, area.y + pad + at as f32 * row_h - offset, area.w, row_h).inset_xy(t.s(6.0), 0.0);
                    ui.clipped(area, |ui| ui.round(rect, t.radii.row, t.accent.alpha(0.22)));
                }
            }
        } else {
            app.tree_drag = None;
            let released = matches!(ui.event, Some(crate::input::Event::MouseUp { button: crate::input::MouseButton::Left, .. }));
            if let Some(destination) = over.filter(|_| released).and_then(|i| file_tree::drop_destination(&drag.path, &rows[i])) {
                app.move_in_tree(drag.path, drag.is_directory, destination, id);
            }
        }
    }
    if let Some(i) = result.double_clicked {
        if !rows[i].is_directory {
            // Its tab is kept open (#120), unless the program chosen in Settings takes the file.
            app.open_from_tree(id, &rows[i].path, true);
        }
    }
    if let Some((i, at)) = result.menu {
        let items = row_menu(app, id, &rows[i]);
        app.open_menu(at, items);
    }
    if let Some((key, mods, index)) = result.key {
        // F2 or Shift+F6 renames, Delete deletes (#81).
        let row = index.map(|i| &rows[i]).filter(|r| !matches!(r.change.as_ref().map(|c| c.kind), Some(ChangeKind::Deleted)));
        let rename = (key == Key::F(2) && mods.none()) || (key == Key::F(6) && mods.shift && !mods.ctrl && !mods.alt);
        if rename || (key == Key::Delete && mods.none()) {
            if let Some(row) = row {
                if rename {
                    app.rename_in_tree(row.path.clone(), row.is_directory, id);
                } else {
                    app.delete_from_tree(row.path.clone(), row.is_directory, id);
                }
            }
            ui.consume();
        } else if mods.none() && handle_key(app, id, key, index.map(|i| &rows[i]), &rows, filtering) {
            ui.consume();
        }
    }
}

/// A row's path from the project's folder, and whether Git leaves it out.
fn row_tooltip(row: &TreeRow) -> String {
    if row.ignored {
        format!("{} — {}", row.path, l("ignored by Git", "已被 Git 忽略"))
    } else {
        row.path.clone()
    }
}

fn filter_changed(app: &mut App, id: ProjectId, was_filtering: bool) {
    let Some(p) = app.project_mut(id) else { return };
    p.update_tree_filter();
    // Leaving the filter: show the chosen file where it lives.
    if p.tree_filter.text.is_empty() && was_filtering {
        if let Some(path) = p.tree_selected_id.clone().and_then(|s| s.strip_prefix("f:").map(str::to_string)) {
            p.reveal_in_tree(&path, false);
        }
    }
}

/// The guide line to accent: the one that runs down from the selected row's parent.
fn active_guide(rows: &[TreeRow], selected: Option<&str>) -> Option<(usize, String)> {
    let row = rows.iter().find(|r| Some(r.id.as_str()) == selected)?;
    if row.depth == 0 {
        return None;
    }
    Some((row.depth - 1, format!("{}/", row.parent_path())))
}

/// Shows a file and hands it the keyboard.
fn open(app: &mut App, id: ProjectId, row: &TreeRow) {
    app.open_from_tree(id, &row.path, false);
}

fn set_expansion(app: &mut App, id: ProjectId, expand: bool) {
    let Some(p) = app.project_mut(id) else { return };
    if expand {
        if let Some(index) = p.tree_index() { p.tree_expanded = index.directory_paths(); }
    } else {
        p.tree_expanded.clear();
    }
}

fn toggle(app: &mut App, id: ProjectId, row: &TreeRow) {
    if !row.is_directory {
        return;
    }
    if let Some(p) = app.project_mut(id) {
        if !p.tree_expanded.remove(&row.path) {
            p.tree_expanded.insert(row.path.clone());
        }
    }
}

fn handle_key(app: &mut App, id: ProjectId, key: Key, row: Option<&TreeRow>, rows: &[TreeRow], filtering: bool) -> bool {
    match key {
        // Close the folder, or step out to the one above.
        Key::Left => {
            let Some(row) = row.filter(|_| !filtering) else { return true };
            if row.is_directory && row.expanded {
                if let Some(p) = app.project_mut(id) {
                    p.tree_expanded.remove(&row.path);
                }
            } else if let Some(index) = rows.iter().position(|r| r.id == row.id) {
                if let Some(parent) = rows[..index].iter().rev().find(|r| r.depth < row.depth) {
                    if let Some(p) = app.project_mut(id) {
                        p.tree_selected_id = Some(parent.id.clone());
                    }
                }
            }
            true
        }
        // Open the folder, or step into it.
        Key::Right => {
            let Some(row) = row.filter(|r| r.is_directory && !filtering) else { return true };
            if !row.expanded {
                if let Some(p) = app.project_mut(id) {
                    p.tree_expanded.insert(row.path.clone());
                }
            } else if let Some(index) = rows.iter().position(|r| r.id == row.id) {
                if let Some(next) = rows.get(index + 1) {
                    if let Some(p) = app.project_mut(id) {
                        p.tree_selected_id = Some(next.id.clone());
                    }
                }
            }
            true
        }
        Key::Enter => {
            match row {
                Some(r) if r.is_directory => toggle(app, id, r),
                Some(r) => open(app, id, r),
                None => {}
            }
            true
        }
        _ => false,
    }
}

/// What "Add to .gitignore" would leave out for a row: an untracked file, or a folder that holds nothing but untracked
/// files; nothing for anything git tracks or already ignores.
fn ignore_targets(app: &App, id: ProjectId, row: &TreeRow) -> Vec<(String, bool)> {
    let Some(p) = app.project(id) else { return Vec::new() };
    if row.ignored {
        return Vec::new();
    }
    if !row.is_directory {
        let untracked = row.change.as_ref().is_some_and(|c| c.kind == ChangeKind::Untracked);
        return if untracked { vec![(row.path.clone(), false)] } else { Vec::new() };
    }
    if row.changed_below == 0 {
        return Vec::new();
    }
    let untracked: std::collections::HashSet<&str> = p.changes().iter().filter(|c| c.kind == ChangeKind::Untracked).map(|c| c.path.as_str()).collect();
    match p.tree_index() {
        Some(index) if index.holds_only(&row.path, &untracked) => vec![(row.path.clone(), true)],
        _ => Vec::new(),
    }
}

/// Whether "Stop Tracking and Add to .gitignore" is offered for a row: a file git tracks, or a folder holding one; not
/// what git already ignores, nor `.gitignore` itself.
fn tracks_files(app: &App, id: ProjectId, row: &TreeRow) -> bool {
    let Some(p) = app.project(id) else { return false };
    if row.ignored || row.path == ".gitignore" {
        return false;
    }
    if !row.is_directory {
        return !matches!(row.change.as_ref().map(|c| c.kind), Some(ChangeKind::Untracked | ChangeKind::Deleted));
    }
    // A deleted file is not there to stop tracking: one taken out already is a deletion too.
    let gone: std::collections::HashSet<&str> =
        p.changes().iter().filter(|c| matches!(c.kind, ChangeKind::Untracked | ChangeKind::Deleted)).map(|c| c.path.as_str()).collect();
    p.tree_index().is_some_and(|index| index.holds_other_than(&row.path, &gone))
}

/// Whether a folder holds a file git knows, so has commits to list: one of only new files has none.
fn folder_has_history(app: &App, id: ProjectId, row: &TreeRow) -> bool {
    let Some(p) = app.project(id) else { return false };
    if row.ignored {
        return false;
    }
    let new: std::collections::HashSet<&str> =
        p.changes().iter().filter(|c| matches!(c.kind, ChangeKind::Untracked | ChangeKind::Added)).map(|c| c.path.as_str()).collect();
    p.tree_index().is_some_and(|index| index.holds_other_than(&row.path, &new))
}

fn row_menu(app: &mut App, id: ProjectId, row: &TreeRow) -> Vec<MenuItem> {
    let Some(p) = app.project(id) else { return Vec::new() };
    let full = crate::core::diff::join_repo_path(&p.url, &row.path);
    let mut items = Vec::new();
    let file_items = |items: &mut Vec<MenuItem>| {
        items.push(MenuItem::separator());
        let (path, dir) = (row.path.clone(), row.is_directory);
        items.push(MenuItem::new(l("Rename…", "重命名…"), move |app| app.rename_in_tree(path, dir, id)).shortcut("F2"));
        let path = row.path.clone();
        items.push(MenuItem::new(l("Delete…", "删除…"), move |app| app.delete_from_tree(path, dir, id)).shortcut("Delete"));
    };
    if row.is_directory {
        let r = row.clone();
        items.push(MenuItem::new(if row.expanded { l("Collapse", "折叠") } else { l("Expand", "展开") }, move |app| toggle(app, id, &r)));
        items.push(MenuItem::new(l("Expand All", "全部展开"), move |app| set_expansion(app, id, true)));
        items.push(MenuItem::new(l("Collapse All", "全部折叠"), move |app| set_expansion(app, id, false)));
        let history = folder_has_history(app, id, row);
        if history || app.has_terminal() {
            items.push(MenuItem::separator());
        }
        if history {
            let path = row.path.clone();
            items.push(MenuItem::new(l("Show History", "查看历史"), move |app| app.show_folder_history(&path, id)));
        }
        if app.has_terminal() {
            let dir = full.clone();
            items.push(MenuItem::new(l("Open Terminal Here", "在这里打开终端"), move |app| {
                app.open_terminal(id, Some(dir));
            }));
        }
        file_items(&mut items);
    } else {
        let r = row.clone();
        items.push(MenuItem::new(l("Open", "打开"), move |app| open(app, id, &r)));
        let root = p.url.clone();
        let remote = crate::core::ssh::is_remote(&root);
        if !remote {
            items.push(app.open_in_editor_item(&root, &row.path));
        }
        if !row.ignored && !matches!(row.change.as_ref().map(|c| c.kind), Some(ChangeKind::Untracked | ChangeKind::Added)) {
            let path = row.path.clone();
            items.push(MenuItem::new(l("Show History", "查看历史"), move |app| app.show_history_of_path(&path, id)));
        }
        if app.has_terminal() {
            let path = row.path.clone();
            items.push(MenuItem::new(l("Insert Path into Terminal", "把路径插入终端"), move |app| app.insert_path_in_terminal(&path, id)));
        }
        if let Some(change) = row.change.as_ref().filter(|c| !remote && can_rollback(c)) {
            items.push(MenuItem::separator());
            let c = change.clone();
            items.push(MenuItem::new(l("Rollback…", "回滚…"), move |app| app.rollback(vec![c], id, true)));
        }
        if !matches!(row.change.as_ref().map(|c| c.kind), Some(ChangeKind::Deleted)) {
            file_items(&mut items);
        }
    }
    let ignore = app.ignore_menu_items(ignore_targets(app, id, row), id);
    if !ignore.is_empty() {
        items.push(MenuItem::separator());
        items.extend(ignore);
    } else if tracks_files(app, id, row) {
        items.push(MenuItem::separator());
        let (path, dir) = (row.path.clone(), row.is_directory);
        items.push(MenuItem::new(l("Stop Tracking and Add to .gitignore…", "停止跟踪并添加到 .gitignore…"), move |app| app.untrack(path, dir, id)));
    }
    items.push(MenuItem::separator());
    let remote = crate::core::ssh::is_remote(&full);
    if !remote {
        items.push(MenuItem::new(l("Reveal in File Explorer", "在资源管理器中显示"), move |app| app.requests.push(PlatformRequest::Reveal(full))));
    }
    let path = row.path.clone();
    items.push(MenuItem::new(l("Copy Path", "复制路径"), move |app| app.copy_text(path)));
    // The whole project, whichever row was clicked.
    if !remote {
        items.push(MenuItem::separator());
        items.push(app.open_project_in_editor_item(id));
    }
    items
}

#[allow(clippy::too_many_arguments)]
fn draw_row(ui: &mut Ui, row: &TreeRow, rect: Rect, indent: f32, filtering: bool, guide_level: Option<usize>, flashing: bool, on_screen: bool) {
    let t = ui.theme;
    let leading = t.s(LEADING);
    if flashing {
        ui.round(rect.inset_xy(t.s(6.0), 0.0), t.radii.row, t.accent.alpha(0.32));
    }
    // Hairlines that run down from each open folder's chevron.
    if row.depth > 0 {
        let origin = rect.x + leading + t.s(12.0) / 2.0;
        for level in 0..row.depth {
            let x = (origin + level as f32 * indent).round();
            let color = if Some(level) == guide_level { t.accent.alpha(0.8) } else { t.text3.alpha(0.28) };
            ui.vline(x, rect.y, rect.h, color);
        }
    }
    let x = rect.x + leading + row.depth as f32 * indent;
    let right = rect.right() - t.s(12.0);
    let cy = rect.center().y;
    let slot = t.s(12.0);
    if row.is_directory {
        let s = t.s(10.0);
        ui.icon(if row.expanded { Icon::ChevronDown } else { Icon::ChevronRight }, Rect::new(x + (slot - s) / 2.0, cy - s / 2.0, s, s), t.text3);
        let mut end = right;
        if row.changed_below > 0 {
            let color = t.status(Some(ChangeKind::Modified));
            let font = t.font_w(10.0, Weight::Semibold);
            let text = row.changed_below.to_string();
            let w = ui.text_width(&text, font).ceil() + t.s(10.0);
            let h = t.s(15.0);
            let b = Rect::new(right - w, cy - h / 2.0, w, h);
            ui.round(b, radii::pill(h), color.alpha(0.14));
            ui.label_with(b, &text, font, color, Align::Center, Overflow::Clip);
            end = b.x - t.s(4.0);
        }
        // "app/src/main" keeps its last folder at full strength and lets the rest recede. An ignored folder takes the
        // scheme's colour for ignored files.
        let name_x = x + slot + t.s(5.0);
        let lead = row.name.rfind('/').map_or(0, |i| i + 1);
        let mut style = TextStyle::new(t.font_w(12.5, Weight::Medium));
        style.max_width = Some((end - name_x).max(1.0));
        style.overflow = Overflow::EllipsisMiddle;
        let runs = if lead > 0 { vec![ColorRun { range: 0..lead as u32, color: t.text3 }] } else { Vec::new() };
        let layout = ui.layout(TextRequest { text: std::sync::Arc::from(row.name.as_str()), style, runs, bold_ranges: Vec::new() });
        ui.draw_layout(&layout, Rect::new(name_x, rect.y, end - name_x, rect.h), if row.ignored { t.ignored } else { t.text }, Align::Left);
        return;
    }
    components::file_icon(ui, Rect::new(x, rect.y, slot, rect.h), &row.path, 11.5);
    let mut end = right;
    if let Some(change) = &row.change {
        let font = t.font_w(10.5, Weight::Bold);
        ui.label_with(Rect::new(right - slot, rect.y, slot, rect.h), change.kind.letter(), font, t.status(Some(change.kind)), Align::Center, Overflow::Clip);
        end = right - slot - t.s(4.0);
    }
    let name_x = x + slot + t.s(5.0);
    let font = t.font_w(12.5, if on_screen { Weight::Semibold } else { Weight::Regular });
    let base = if row.ignored { t.ignored } else { t.status(row.change.as_ref().map(|c| c.kind)) };
    let offset = row.path.len() - row.name.len();
    let name_w = ui.text_width(&row.name, font).ceil().min((end - name_x).max(0.0));
    let layout = components::fuzzy_label(ui, Rect::new(name_x, rect.y, name_w + 1.0, rect.h), &row.name, &row.positions, offset, base, font, Overflow::EllipsisMiddle);
    if row.change.as_ref().is_some_and(|c| c.kind == ChangeKind::Deleted) {
        let w = layout.size().w;
        ui.hline(name_x, cy, w, t.status(Some(ChangeKind::Deleted)).alpha(0.7));
    }
    if filtering {
        let directory = row.path.rfind('/').map(|i| &row.path[..i]).unwrap_or("");
        if !directory.is_empty() {
            let dx = name_x + name_w + t.s(5.0);
            if end - dx > t.s(20.0) {
                // Keeps both ends: the module a file belongs to and the folder it sits in.
                components::fuzzy_label(ui, Rect::new(dx, rect.y, end - dx, rect.h), directory, &row.positions, 0, t.text3, t.font(11.0), Overflow::EllipsisMiddle);
            }
        }
    }
}
