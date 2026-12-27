//! The middle column for a group (#32): the changes of all its repositories, each under its own header, and one
//! message that commits each repository's ticked files.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::commit_panel::{composer_height, generate_button, message_box, resize_composer};
use super::components::{self, ListView, ViewState};
use super::project_panel::{change_actions, change_selection, draw_change_row, hover_tip, reveal_items, tab_button, RowClicks};
use crate::app::change_tree::{ChangeRow, RowKind};
use crate::app::edits::{can_delete, can_rollback};
use crate::app::group_changes::split;
use crate::app::project::ProjectId;
use crate::app::{ids, App, MenuItem, PlatformRequest};
use crate::core::git::{ChangeKind, FileChange};
use crate::core::lang::l;
use crate::core::lf;
use crate::geom::{Point, Rect};
use crate::icons::Icon;
use crate::input::Key;
use crate::paint::{Overflow, Weight};
use crate::platform::Platform;
use crate::text_field::FieldOutcome;
use crate::ui::{Align, Id, Ui};

pub fn group_panel(app: &mut App, vs: &mut ViewState, ui: &mut Ui, platform: &mut dyn Platform, folder: PathBuf, rect: Rect, prefix_width: f32) {
    let t = ui.theme;
    ui.fill(rect, t.panel);
    app.follow_active_selection();
    let members = app.group_projects(&folder);
    let total: usize = members.iter().filter_map(|id| app.project(*id)).map(|p| p.changed_files().len()).sum();
    let mut area = rect;
    let tabs_rect = area.take_top(t.s(38.0));
    tabs(app, ui, &folder, total, tabs_rect, prefix_width);
    ui.hline(area.x, area.y, area.w, t.hairline);
    area.take_top(1.0);
    if total > 8 || !app.group_filter.text.is_empty() {
        let row = area.take_top(t.s(36.0));
        let field = Rect::new(row.x + t.s(8.0), row.y + t.s(8.0), row.w - t.s(16.0), t.s(26.0));
        let outcome = components::filter_field(ui, platform, Id::new("group-filter"), field, &mut app.group_filter, &l("Filter files", "筛选文件"));
        if matches!(outcome, FieldOutcome::Submit | FieldOutcome::Cancel) {
            if outcome == FieldOutcome::Cancel {
                app.group_filter.set_text("");
            }
            app.focus_request = Some(ids::list());
        }
    }
    if total > 0 {
        let column_h = area.h;
        let focused = ui.has_focus(ids::commit_message());
        let h = composer_height(t, column_h, app.settings.commit_box_height, focused, &app.group_message(&folder).text, false);
        let bottom = area.take_bottom(h.min(area.h));
        commit_panel(app, ui, platform, &folder, &members, bottom, column_h);
    }
    if total == 0 {
        if members.iter().all(|id| app.project(*id).is_some_and(|p| p.has_loaded)) {
            let n = members.len();
            let detail = if n == 1 { l("1 repository in this group", "这个分组里有 1 个仓库") } else { lf!("{n} repositories in this group", "这个分组里有 {n} 个仓库") };
            components::empty_state(ui, area, Icon::CheckmarkCircle, &l("Every repository is clean", "所有仓库都很干净"), &detail);
        }
        return;
    }
    let rows = app.group_rows(&folder);
    if rows.is_empty() {
        components::empty_state(ui, area, Icon::Filter, &l("No files match", "没有匹配的文件"), "");
        return;
    }
    list(app, vs, ui, &folder, rows, area);
}

/// The top row, level with the window's title bar, as a repository's own list has it: the list's name and count, then
/// its buttons.
fn tabs(app: &mut App, ui: &mut Ui, folder: &Path, total: usize, rect: Rect, prefix_width: f32) {
    let t = ui.theme;
    let mut x = rect.x + prefix_width;
    if prefix_width == 0.0 {
        x += t.s(8.0);
        let hit = tab_button(ui, &mut x, rect.center().y, &l("Changes", "变更"), Some(total), &app.shortcut_label("view.changes"), true);
        app.panel_button(ui, &hit, crate::layout::Region::List, App::focus_list);
    }
    let right = change_actions(app, ui, None, rect, x);
    // The group's name, in what room is left.
    let name = crate::app::group_name(folder);
    let gap = t.s(8.0);
    let end = right - gap;
    if end - x > t.s(24.0) {
        let r = Rect::new(x + gap, rect.y, end - x - gap, rect.h);
        ui.label_with(r, &name, t.font(11.5), t.text3, Align::Left, Overflow::EllipsisMiddle);
        let hit = ui.interact(Id::new("group-name"), r);
        ui.tooltip(&hit, &folder.display().to_string());
    }
}

fn list(app: &mut App, vs: &mut ViewState, ui: &mut Ui, folder: &Path, rows: Vec<ChangeRow>, area: Rect) {
    let t = ui.theme;
    let ticks = app.group_inclusions(&rows, folder);
    let row_ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let selected = app.group_selection.clone();
    let multi = app.group_selected_ids.clone();
    let flat = app.settings.flat_list;
    let staging = app.settings.use_staging_area;
    let mut clicks = RowClicks::default();
    let row_h = t.s(24.0);
    let list_id = ids::list();
    let memory = list_id.with("group-changes");
    let view = ListView::new(list_id, area, row_h, &row_ids, selected.as_deref()).multi(&multi).draggable();
    let result = components::list(ui, vs.list(memory), view, |ui, i, r, selected, _| {
        change_selection(ui, r, selected);
        draw_change_row(ui, list_id, &rows[i], i, r, flat, Some((ticks[i], staging)), &mut clicks);
    });
    hover_tip(ui, vs, area, row_h, &rows, memory, !staging);

    if let Some(set) = result.multi.clone() {
        app.group_selected_ids = set;
    }
    if let Some(i) = clicks.chevron {
        app.toggle_group_row(&rows[i]);
    }
    if let Some(i) = clicks.tick {
        let parts = app.group_files_for(&HashSet::from([rows[i].id.clone()]), folder);
        app.toggle_group_inclusion(parts);
    }
    if let Some(sel) = result.select.clone() {
        if sel != app.group_selection {
            app.pick_in_group(sel);
        }
    }
    if let Some(i) = result.drag {
        app.drag_group_rows(&rows[i].id, folder);
    }
    if let Some(i) = result.double_clicked {
        if rows[i].file().is_some() {
            app.pin_preview();
            app.focus_viewer();
        } else {
            app.toggle_group_row(&rows[i]);
        }
    }
    if let Some((i, at)) = result.menu {
        let items = row_menu(app, folder, &rows[i]);
        app.open_menu(at, items);
    }
    if let Some((key, mods, index)) = result.key {
        if !mods.none() {
            return;
        }
        let row = index.map(|i| rows[i].clone());
        let handled = match key {
            Key::Escape => {
                let had = !app.group_filter.text.is_empty();
                if had {
                    app.group_filter.set_text("");
                }
                had
            }
            // Backspace and Delete: new files go to the Recycle Bin.
            Key::Backspace => {
                let parts = app.group_selected_files();
                app.delete_in_group(parts);
                true
            }
            // Space ticks or unticks the selection.
            Key::Space => {
                let parts = app.group_selected_files();
                app.toggle_group_inclusion(parts);
                true
            }
            // ← folds, or moves to the row above.
            Key::Left => {
                if let Some(row) = row {
                    if row.file().is_none() && row.expanded {
                        app.set_group_row(&row, false);
                    } else if let Some(i) = rows.iter().position(|r| r.id == row.id) {
                        if let Some(parent) = rows[..i].iter().rev().find(|r| r.depth < row.depth) {
                            app.group_selected_ids = [parent.id.clone()].into_iter().collect();
                            app.pick_in_group(Some(parent.id.clone()));
                        }
                    }
                }
                true
            }
            Key::Right => {
                if let Some(row) = row {
                    app.set_group_row(&row, true);
                }
                true
            }
            Key::Enter => {
                match row {
                    Some(r) if r.file().is_none() => app.toggle_group_row(&r),
                    _ => app.focus_viewer(),
                }
                true
            }
            _ => false,
        };
        if handled {
            ui.consume();
        }
    }
}

fn row_menu(app: &mut App, folder: &Path, row: &ChangeRow) -> Vec<MenuItem> {
    let mut items = Vec::new();
    let targets = app.group_edit_targets(&row.id, folder);
    let project = split(&row.id).map(|(id, _)| id);
    if let (Some(file), Some(id)) = (row.file(), project) {
        let r = row.id.clone();
        items.push(
            MenuItem::new(l("Show Diff", "查看差异"), move |app| {
                app.pick_in_group(Some(r));
                app.focus_viewer();
            })
            .shortcut("Ctrl+D"),
        );
        if !matches!(file.kind, ChangeKind::Untracked | ChangeKind::Added | ChangeKind::Conflicted) {
            let path = file.path.clone();
            items.push(MenuItem::new(l("Show History", "查看历史"), move |app| app.show_history_of_path(&path, id)));
        }
        items.push(MenuItem::separator());
        add_edit_items(targets, &mut items);
        reveal_items(app, id, &file.path, &mut items);
        return items;
    }
    add_edit_items(targets, &mut items);
    let r = row.clone();
    items.push(MenuItem::new(if row.expanded { l("Collapse", "折叠") } else { l("Expand", "展开") }, move |app| app.toggle_group_row(&r)));
    let f = folder.to_path_buf();
    items.push(MenuItem::new(l("Expand All", "全部展开"), move |app| app.expand_all_in_group(&f)));
    if let (RowKind::Repository { .. }, Some(id)) = (&row.kind, project) {
        items.push(MenuItem::separator());
        items.push(MenuItem::new(l("Show in Its Own List", "在它自己的列表中查看"), move |app| app.select(id)));
        if let Some(url) = app.project(id).map(|p| p.url.clone()).filter(|u| !crate::core::ssh::is_remote(u)) {
            items.push(MenuItem::new(l("Reveal in File Explorer", "在资源管理器中显示"), move |app| app.requests.push(PlatformRequest::Reveal(url))));
        }
    }
    items
}

/// "Rollback…" and "Delete…" for whatever the menu applies to, in each repository.
fn add_edit_items(targets: Vec<(ProjectId, Vec<FileChange>)>, items: &mut Vec<MenuItem>) {
    let rollback: Vec<(ProjectId, Vec<FileChange>)> =
        targets.iter().map(|(id, f)| (*id, f.iter().filter(|c| can_rollback(c)).cloned().collect::<Vec<_>>())).filter(|(_, f)| !f.is_empty()).collect();
    let delete: Vec<(ProjectId, Vec<FileChange>)> =
        targets.iter().map(|(id, f)| (*id, f.iter().filter(|c| can_delete(c)).cloned().collect::<Vec<_>>())).filter(|(_, f)| !f.is_empty()).collect();
    let (rolled, deleted): (usize, usize) = (rollback.iter().map(|(_, f)| f.len()).sum(), delete.iter().map(|(_, f)| f.len()).sum());
    if rolled > 0 {
        let title = if rolled == 1 { l("Rollback…", "回滚…") } else { lf!("Rollback {rolled} Files…", "回滚 {rolled} 个文件…") };
        items.push(MenuItem::new(title, move |app| app.rollback_in_group(rollback)).shortcut("Ctrl+Alt+Z"));
    }
    if deleted > 0 {
        let title = if deleted == 1 { l("Delete…", "删除…") } else { lf!("Delete {deleted} Files…", "删除 {deleted} 个文件…") };
        items.push(MenuItem::new(title, move |app| app.delete_in_group(delete)).shortcut("Delete"));
    }
    if rolled > 0 || deleted > 0 {
        items.push(MenuItem::separator());
    }
}

// MARK: - Commit

/// The bottom of a group's list: what will be committed where, then the message box with the Commit button in it.
fn commit_panel(app: &mut App, ui: &mut Ui, platform: &mut dyn Platform, folder: &Path, members: &[ProjectId], rect: Rect, column_h: f32) {
    let t = ui.theme;
    let mut included = 0;
    let mut total = 0;
    let mut repositories = 0;
    let mut partial = 0;
    let (mut added, mut deleted) = (0usize, 0usize);
    for p in members.iter().filter_map(|id| app.project(*id)) {
        total += p.changed_files().len();
        let picked = p.included_changes();
        if picked.is_empty() {
            continue;
        }
        repositories += 1;
        included += picked.len();
        // In the staging-area mode (#35) lines left out are the index's business: its counts are exact.
        let out: Vec<_> = if p.staging() { Vec::new() } else { picked.iter().filter_map(|c| p.excluded_lines.get(&c.path)).collect() };
        partial += out.iter().filter(|s| !s.is_empty()).count();
        let out_added: usize = out.iter().map(|s| s.iter().filter(|l| !l.removed).count()).sum();
        let out_removed: usize = out.iter().map(|s| s.iter().filter(|l| l.removed).count()).sum();
        added += picked.iter().map(|c| c.additions.unwrap_or(0)).sum::<usize>().saturating_sub(out_added);
        deleted += picked.iter().map(|c| c.deletions.unwrap_or(0)).sum::<usize>().saturating_sub(out_removed);
    }
    let committing = app.is_group_committing;
    let has_message = !app.group_message(folder).text.trim().is_empty();
    let can_commit = included > 0 && !committing && has_message;

    ui.hline(rect.x, rect.y, rect.w, t.hairline);
    let inner = rect.inset_by(t.s(10.0), t.s(7.0), t.s(10.0), t.s(10.0));
    let mut y = inner.y;
    let staging = app.settings.use_staging_area;
    let mut text = if staging {
        lf!("{included} staged files to commit", "已暂存 {included} 个文件，将提交")
    } else {
        lf!("{included} / {total} selected", "已选 {included} / {total} 个文件")
    };
    if repositories > 1 {
        text += &lf!(" · {repositories} repositories", " · {repositories} 个仓库");
    }
    if partial > 0 {
        text += &lf!(" · {partial} in part", " · {partial} 个部分提交");
    }
    let line = Rect::new(inner.x, y, inner.w, t.s(16.0));
    let stats = components::stat_badge(ui, line.right(), line.center().y, Some(added), Some(deleted), 11.0);
    ui.label(Rect::new(line.x, line.y, (stats - t.s(8.0) - line.x).max(0.0), line.h), &text, t.font(11.0), t.text2);
    y += line.h + t.s(7.0);

    let b = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0));
    let placeholder = l("Commit message, for every repository", "提交说明，各仓库共用");
    let (buttons, outcome) = message_box(ui, platform, b, app.group_message(folder), &placeholder);
    match outcome {
        FieldOutcome::Submit => app.commit_group(),
        FieldOutcome::Cancel => app.focus_list(),
        _ => {}
    }

    let font = t.font_w(12.0, Weight::Semibold);
    let spin = if committing { t.s(18.0) } else { 0.0 };
    let mut title = lf!("Commit ({included})", "提交 ({included})");
    if repositories > 1 {
        let full = lf!("Commit to {repositories} Repos ({included})", "提交到 {repositories} 个仓库 ({included})");
        if ui.text_width(&full, font).ceil() + spin + t.s(72.0) <= buttons.w {
            title = full;
        }
    }
    let tw = ui.text_width(&title, font).ceil();
    let w = (t.s(22.0) + spin + tw).min((buttons.w - t.s(30.0)).max(0.0));
    let cy = buttons.center().y;
    let cb = Rect::new(buttons.right() - w, buttons.y, w, buttons.h);
    let ai_w = (buttons.w - w - t.s(4.0)).min(t.s(46.0));
    let ai = Rect::new(cb.x - ai_w - t.s(4.0), buttons.y, ai_w, buttons.h);
    generate_button(ui, app, crate::app::ai_actions::MessageTarget::Group(folder.to_path_buf()), ai);
    let r = ui.interact(Id::new("group-commit-button"), cb);
    let fill = t.accent.alpha(if can_commit { if r.hovered { 0.88 } else { 1.0 } } else { 0.14 });
    let ink = if can_commit { t.on_accent } else { t.text2 };
    ui.round(cb, t.radii.row, fill);
    let mut bx = cb.x + t.s(5.0);
    if committing {
        components::spinner(ui, Point::new(bx + t.s(6.0), cy), t.s(6.0), ink);
        bx += spin;
    }
    ui.label_with(Rect::new(bx, cb.y, (cb.right() - bx - t.s(5.0)).max(0.0), cb.h), &title, font, ink, Align::Center, Overflow::Ellipsis);
    let tip = if included == 0 {
        crate::app::staging_actions::nothing_to_commit_hint(staging)
    } else if !has_message {
        l("Write a commit message first", "先写提交说明")
    } else if staging {
        l("Commit what is staged, in each repository", "在各个仓库里提交暂存区里的内容")
    } else {
        l("Commit the ticked files, in each repository they are in", "在各自的仓库里提交勾选的文件")
    };
    ui.tooltip(&r, &tip);
    if r.clicked && can_commit {
        app.commit_group();
    }

    resize_composer(app, ui, rect, b.h, column_h);
}
