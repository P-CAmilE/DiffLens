//! The bottom of the Changes list: what will be committed, then the message box with the Commit button in it. The
//! line above it is a divider: drag it to give the message more room or less.

use super::components::{self, ViewState};
use crate::theme::radii;
use crate::app::ai_actions::MessageTarget;
use crate::app::project::ProjectId;
use crate::app::settings::COMMIT_BOX_RANGE;
use crate::app::{ids, App, MenuItem};
use crate::core::git::FileChange;
use crate::core::lang::l;
use crate::core::lf;
use crate::core::remote::RepoOperation;
use crate::geom::{Point, Rect};
use crate::icons::Icon;
use crate::paint::{Overflow, Weight};
use crate::platform::Platform;
use crate::text_field::{FieldOutcome, TextField};
use crate::theme::Theme;
use crate::ui::{Align, Id, Ui};
use crate::widgets::{draw_checkbox, splitter, Check};

struct Summary {
    included: Vec<FileChange>,
    /// The staging-area mode (#35): what is included is what is staged.
    staging: bool,
    partial: usize,
    added: usize,
    deleted: usize,
    operation: Option<RepoOperation>,
    amend: bool,
    can_commit: bool,
    warning: Option<String>,
}

fn summary(app: &App, id: ProjectId) -> Option<Summary> {
    let p = app.project(id)?;
    let included = p.included_changes();
    let staging = p.staging();
    // Lines left out of a file do not count. In the staging-area mode (#35), the index's own counts are exact.
    let out: Vec<_> = if staging { Vec::new() } else { included.iter().filter_map(|c| p.excluded_lines.get(&c.path)).collect() };
    let partial = out.iter().filter(|s| !s.is_empty()).count();
    let out_added: usize = out.iter().map(|s| s.iter().filter(|l| !l.removed).count()).sum();
    let out_removed: usize = out.iter().map(|s| s.iter().filter(|l| l.removed).count()).sum();
    let added = included.iter().map(|c| c.additions.unwrap_or(0)).sum::<usize>().saturating_sub(out_added);
    let deleted = included.iter().map(|c| c.deletions.unwrap_or(0)).sum::<usize>().saturating_sub(out_removed);
    let operation = p.status.operation;
    let merging = operation == Some(RepoOperation::Merge);
    let amend = p.amend && operation.is_none();
    let has_message = !p.commit_message.text.trim().is_empty();
    let can_commit = (if merging { p.status.conflict_count() == 0 } else { (!included.is_empty() || amend) && operation.is_none() })
        && !p.is_committing
        && has_message;
    let warning = if amend {
        p.amend_pushed_to.first().map(|remote| {
            let head = p.status.short_head();
            lf!("{head} is already on {remote} · it can then only be pushed by force", "{head} 已推送到 {remote} · 修改后只能强制推送")
        })
    } else {
        None
    };
    Some(Summary { included, staging, partial, added, deleted, operation, amend, can_commit, warning })
}

/// The narrowest the commit box gets beside the list (#43).
pub const LEAST_WIDTH: f32 = 260.0;

/// Reserve at least two rows of changes after accounting for the summary, margins and any warning.
fn ceiling(t: &Theme, available: f32) -> f32 {
    (available - t.s(64.0)).clamp(t.s(COMMIT_BOX_RANGE.0), t.s(COMMIT_BOX_RANGE.1))
}

/// Leave the list more room between edits. A multiline draft remains readable after it loses focus.
pub(super) fn composer_height(t: &Theme, column_h: f32, editing_height: f32, focused: bool, message: &str, warning: bool) -> f32 {
    let expanded = focused || message.contains('\n');
    let height = if expanded { editing_height } else { COMMIT_BOX_RANGE.0 };
    let notice = if warning { t.s(7.0) + t.s(30.0) } else { 0.0 };
    let margins = t.s(7.0) * 2.0 + t.s(16.0) + notice + t.s(10.0);
    margins + t.s(height).min(ceiling(t, column_h - margins))
}

pub fn height(app: &App, ui: &Ui, id: ProjectId, column_h: f32) -> f32 {
    let Some(p) = app.project(id) else { return 0.0 };
    let warning = p.amend && p.status.operation.is_none() && !p.amend_pushed_to.is_empty();
    composer_height(ui.theme, column_h, app.settings.commit_box_height, ui.has_focus(ids::commit_message()), &p.commit_message.text, warning)
}

/// Drag from the visible edge, even when collapsed. Only a drag changes the saved editing height.
pub(super) fn resize_composer(app: &mut App, ui: &mut Ui, rect: Rect, box_h: f32, column_h: f32) {
    let t = ui.theme;
    let mut h = box_h;
    let grip = Rect::new(rect.x, rect.y - 3.0, rect.w, 7.0);
    let id = Id::new("split-commit");
    if ui.is_hovered(id) || ui.st.is_active(id) {
        ui.round(Rect::new(rect.center().x - t.s(16.0), rect.y - 1.0, t.s(32.0), 3.0), radii::GRIP, t.text2);
    }
    let max = ceiling(t, column_h - (rect.h - box_h));
    let end = splitter(ui, id, grip, false, &mut h, t.s(COMMIT_BOX_RANGE.0), max, -1.0);
    if (h - box_h).abs() >= 0.5 {
        app.settings.commit_box_height = h / t.scale;
        ui.focus(ids::commit_message());
        ui.request_repaint();
    }
    if end {
        app.settings.save();
    }
}

/// The project and group editors use the same text field and bottom-aligned action row.
pub(super) fn message_box(ui: &mut Ui, platform: &mut dyn Platform, b: Rect, field: &mut TextField, placeholder: &str) -> (Rect, FieldOutcome) {
    let t = ui.theme;
    let id = ids::commit_message();
    let back = ui.interact(Id::new("commit-box"), b);
    let buttons = Rect::new(b.x + t.s(6.0), b.bottom() - t.s(32.0), b.w - t.s(12.0), t.s(26.0));
    let text_rect = Rect::new(b.x + t.s(10.0), b.y + t.s(7.0), b.w - t.s(20.0), (buttons.y - b.y - t.s(10.0)).max(0.0));
    let r = ui.interact(id, text_rect);
    if back.pressed || r.pressed {
        ui.focus(id);
        ui.request_repaint();
    }
    let editing = ui.has_focus(id);
    ui.round(b, t.radii.card, t.chip);
    let (stroke, color) = if editing { (1.5, t.accent) } else { (1.0, t.text3.alpha(0.32)) };
    ui.painter.stroke_round_rect(b.inset(stroke / 2.0), t.radii.card, stroke, color);
    if r.hovered || r.dragging {
        ui.set_cursor(crate::paint::CursorIcon::Text);
    }
    field.multiline = true;
    let outcome = components::field_input(ui, platform, id, field);
    field.draw_text(ui, id, text_rect, placeholder, t.font(12.5), editing, &r);
    (buttons, outcome)
}

/// The commit box in `rect`, under the list (`column_h` being the list's whole height); or with `across` the list's whole
/// width, at its right, as tall as it (#43).
#[allow(clippy::too_many_arguments)]
pub fn commit_panel(app: &mut App, _vs: &mut ViewState, ui: &mut Ui, platform: &mut dyn Platform, id: ProjectId, rect: Rect, column_h: f32, across: Option<f32>) {
    let t = ui.theme;
    let Some(s) = summary(app, id) else { return };
    let Some(p) = app.project(id) else { return };
    let changes = p.changed_files().len();
    let head = p.status.short_head();
    let is_initial = p.status.is_initial;
    let raw_amend = p.amend;
    let committing = p.is_committing;
    let conflicts = p.status.conflict_count();
    let has_message = !p.commit_message.text.trim().is_empty();
    let last = p.last_commit.as_ref().map(|c| (c.hash.chars().take(7).collect::<String>(), c.amended.is_some()));

    if across.is_some() {
        ui.vline(rect.x, rect.y, rect.h, t.hairline);
    } else {
        ui.hline(rect.x, rect.y, rect.w, t.hairline);
    }
    let inner = rect.inset_by(t.s(10.0), t.s(7.0), t.s(10.0), t.s(10.0));
    let mut y = inner.y;

    // What goes in.
    let n = s.included.len();
    let partial = s.partial;
    let in_part = if partial == 0 { String::new() } else { lf!(" · {partial} in part", " · {partial} 个部分提交") };
    let text = if s.operation == Some(RepoOperation::Merge) {
        if s.staging {
            l("Finishing the merge: what is staged", "完成合并：提交暂存区里的内容")
        } else {
            l("Finishing the merge: what it brought, plus the ticked files", "完成合并：合并带来的改动，加上勾选的文件")
        }
    } else if s.amend {
        if n == 0 {
            lf!("Amending {head}: new message only", "修改 {head}：只改提交说明")
        } else if s.staging {
            if n == 1 {
                lf!("Amending {head}, adding 1 staged file", "修改 {head}，加入 1 个已暂存的文件")
            } else {
                lf!("Amending {head}, adding {n} staged files", "修改 {head}，加入 {n} 个已暂存的文件")
            }
        } else {
            lf!("Amending {head}, adding {n} of {changes} files", "修改 {head}，加入 {n} / {changes} 个文件") + &in_part
        }
    } else if s.staging {
        // "3 files staged": what Commit takes in the staging-area mode (#35).
        match n {
            0 => l("Nothing staged · tick files to stage them", "暂存区是空的 · 勾选文件即可暂存"),
            1 => l("1 file staged to commit", "已暂存 1 个文件，将提交"),
            _ => lf!("{n} files staged to commit", "已暂存 {n} 个文件，将提交"),
        }
    } else {
        lf!("{n} / {changes} selected", "已选 {n} / {changes} 个文件") + &in_part
    };
    let line = Rect::new(inner.x, y, inner.w, t.s(16.0));
    let stats = components::stat_badge(ui, line.right(), line.center().y, Some(s.added), Some(s.deleted), 11.0);
    ui.label(Rect::new(line.x, line.y, (stats - t.s(8.0) - line.x).max(0.0), line.h), &text, t.font(11.0), t.text2);
    y += line.h + t.s(7.0);
    if let Some(warning) = &s.warning {
        let icon = t.s(12.0);
        ui.icon(Icon::Warning, Rect::new(inner.x, y + t.s(2.0), icon, icon), t.warning);
        let mut style = crate::paint::TextStyle::new(t.font(11.0));
        style.max_width = Some((inner.w - icon - t.s(6.0)).max(10.0));
        style.overflow = Overflow::Wrap;
        let layout = ui.text_layout(warning, style);
        ui.clipped(Rect::new(inner.x, y, inner.w, t.s(30.0)), |ui| {
            ui.draw_layout(&layout, Rect::new(inner.x + icon + t.s(6.0), y, layout.size().w, layout.size().h), t.warning, Align::Left);
        });
        y += t.s(30.0) + t.s(7.0);
    }

    let b = Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0));
    let Some(p) = app.project_mut(id) else { return };
    let (buttons, outcome) = message_box(ui, platform, b, &mut p.commit_message, &l("Commit message", "提交说明"));
    match outcome {
        FieldOutcome::Submit => app.commit_current(false),
        FieldOutcome::Cancel => app.focus_list(),
        _ => {}
    }

    let title = if s.operation == Some(RepoOperation::Merge) {
        l("Commit Merge", "提交合并")
    } else if s.amend {
        lf!("Amend ({n})", "修改提交 ({n})")
    } else {
        lf!("Commit ({n})", "提交 ({n})")
    };
    let font = t.font_w(12.0, Weight::Semibold);
    let spin = if committing { t.s(18.0) } else { 0.0 };
    let tw = ui.text_width(&title, font).ceil();
    let chevron_w = t.s(22.0);
    let amend_shown = s.operation.is_none() && (!is_initial || raw_amend);
    let amend_label = if buttons.w < t.s(245.0) { l("Amend", "修改") } else { l("Amend", "修改上次提交") };
    let amend_font = t.font(11.5);
    let amend_full = t.s(20.0) + ui.text_width(&amend_label, amend_font).ceil();
    let amend_min = if amend_shown { t.s(28.0) } else { 0.0 };
    let ai_min = if s.operation.is_none() { t.s(30.0) } else { 0.0 };
    let w = (t.s(16.0) + spin + tw).min((buttons.w - chevron_w - amend_min - ai_min).max(0.0));
    let pill = Rect::new(buttons.right() - w - chevron_w, buttons.y, w + chevron_w, buttons.h);
    let named = amend_shown && amend_full + t.s(4.0) + ai_min <= pill.x - buttons.x;
    let left = if named { amend_full + t.s(4.0) } else { amend_min };
    let ai_w = if ai_min > 0.0 && pill.x - buttons.x - left >= t.s(50.0) { t.s(50.0) } else { ai_min };
    // Amend and taking back the last commit on the left, Commit on the right.
    let mut x = buttons.x;
    let cy = buttons.center().y;
    if amend_shown {
        let label = amend_label;
        let font = amend_font;
        let w = if named { amend_full } else { t.s(24.0) };
        let area = Rect::new(x, buttons.y, w, buttons.h);
        let r = ui.interact(Id::new("amend"), area);
        draw_checkbox(ui, Rect::new(x + t.s(1.0), buttons.y, t.s(16.0), buttons.h), if raw_amend { Check::On } else { Check::Off }, true, r.hovered);
        if named {
            ui.label_with(Rect::new(x + t.s(20.0), buttons.y, w - t.s(20.0) + 1.0, buttons.h), &label, font, t.text2, Align::Left, Overflow::Clip);
        }
        let tip = l(
            "Replace the last commit with this one: its changes plus the ticked files, with this message",
            "用这次提交替换上一次提交：保留它的改动，加上勾选的文件，并使用这里的提交说明",
        );
        // Without its name, the tip says what it is.
        ui.tooltip(&r, &if named { tip } else { format!("{label} · {tip}") });
        if r.clicked {
            app.set_amend(!raw_amend, id);
        }
        x += w + t.s(8.0);
    }

    let cb = Rect::new(pill.x, buttons.y, w, buttons.h);
    let chevron = Rect::new(cb.right(), buttons.y, chevron_w, buttons.h);
    // Where the buttons on the right begin (the AI button sits left of Commit): Undo must stop short of them.
    let free_right = cb.x - t.s(4.0) - ai_w;
    // In a narrow column Undo shrinks to its arrow, and gives way altogether before it would run under the buttons.
    let undo_label = last.as_ref().map(|(hash, _)| lf!("Undo {hash}", "撤销 {hash}"));
    let undo_font = t.font(11.5);
    let undo_icon = t.s(11.0);
    let undo_text_w = undo_label.as_ref().map_or(0.0, |label| ui.text_width(label, undo_font).ceil());
    let undo_full = t.s(6.0) + undo_icon + t.s(4.0) + undo_text_w + t.s(6.0);
    let undo_short = t.s(6.0) + undo_icon + t.s(6.0);
    let undo_w = if x + undo_full <= free_right { Some(undo_full) } else if x + undo_short <= free_right { Some(undo_short) } else { None };
    if let (Some((_, amended)), Some(label), Some(w)) = (&last, &undo_label, undo_w) {
        let font = undo_font;
        let icon = undo_icon;
        let area = Rect::new(x, buttons.y, w, buttons.h);
        let r = ui.interact(Id::new("undo-commit"), area);
        if r.hovered {
            ui.round(area, t.radii.control, t.hover);
        }
        ui.icon(Icon::ArrowUndo, Rect::new(x + t.s(6.0), cy - icon / 2.0, icon, icon), t.text2);
        if w == undo_full {
            ui.label_with(Rect::new(x + t.s(6.0) + icon + t.s(4.0), buttons.y, undo_text_w + 1.0, buttons.h), label, font, t.text2, Align::Left, Overflow::Clip);
        }
        let tip = if *amended {
            l("Undo the amend; the replaced commit comes back", "撤销这次修改，被替换的提交会恢复")
        } else {
            l("Undo the commit just made; its changes come back to the list", "撤销刚才的提交，改动会回到列表里")
        };
        // Shrunk to its arrow, the tip says which commit.
        let tip = if w == undo_full { tip } else { format!("{label} · {tip}") };
        ui.tooltip(&r, &tip);
        if r.clicked {
            app.undo_last_commit();
            return;
        }
    }

    if s.operation.is_none() {
        let ai = Rect::new(cb.x - ai_w, buttons.y, ai_w - t.s(4.0), buttons.h);
        generate_button(ui, app, MessageTarget::Project(id), ai);
    }
    let r = ui.interact(Id::new("commit-button"), cb);
    let more = ui.interact(Id::new("commit-more"), chevron);
    let ink = if s.can_commit { t.on_accent } else { t.text2 };
    ui.round(pill, t.radii.row, t.accent.alpha(if s.can_commit { 1.0 } else { 0.14 }));
    // Each half lightens on its own under the pointer.
    for (half, hovered) in [(cb, r.hovered), (chevron, more.hovered)] {
        if s.can_commit && hovered {
            ui.push_clip(half);
            ui.round(pill, t.radii.row, t.on_accent.alpha(0.12));
            ui.pop_clip();
        }
    }
    ui.fill(Rect::new(chevron.x, cy - t.s(7.0), 1.0, t.s(14.0)), ink.alpha(0.35));
    let icon = t.s(11.0);
    ui.icon(Icon::ChevronDown, Rect::new(chevron.center().x - icon / 2.0, cy - icon / 2.0, icon, icon), ink);
    ui.tooltip(&more, &l("More ways to commit", "更多提交方式"));
    if more.clicked && s.can_commit {
        app.open_menu_from(pill, vec![MenuItem::new(l("Commit and Push…", "提交并推送…"), |app| app.commit_current(true)).shortcut(app.shortcut_label("git.commitPush"))]);
    }
    let mut bx = cb.x + t.s(5.0);
    if committing {
        components::spinner(ui, Point::new(bx + t.s(6.0), cy), t.s(6.0), ink);
        bx += spin;
    }
    ui.label_with(Rect::new(bx, cb.y, (cb.right() - bx - t.s(5.0)).max(0.0), cb.h), &title, font, ink, Align::Center, Overflow::Ellipsis);
    let tip = if let Some(operation) = s.operation {
        if operation != RepoOperation::Merge {
            let command = operation.command();
            lf!("A {command} is in progress · Continue it above the list", "正在进行 {command} · 请用列表上方的“继续”")
        } else if conflicts > 0 {
            l("Resolve the conflicts first", "请先解决冲突")
        } else if !has_message {
            l("Write a commit message first", "先写提交说明")
        } else {
            l("Commit the merge", "提交合并")
        }
    } else if n == 0 && !s.amend {
        crate::app::staging_actions::nothing_to_commit_hint(s.staging)
    } else if !has_message {
        l("Write a commit message first", "先写提交说明")
    } else if s.amend {
        l("Replace the last commit", "替换上一次提交")
    } else if s.staging {
        l("Commit what is staged", "提交暂存区里的内容")
    } else {
        l("Commit the ticked files", "提交勾选的文件")
    };
    ui.tooltip(&r, &tip);
    if r.clicked && s.can_commit {
        app.commit_current(false);
    }

    // Beside the list, the line at its left sets its width, and it keeps the list a few hundred points.
    if let Some(row_w) = across {
        let most = (row_w - 300.0).max(LEAST_WIDTH);
        let mut w = rect.w;
        let grip = Rect::new(rect.x - 3.0, rect.y, 7.0, rect.h);
        if splitter(ui, Id::new("split-commit-width"), grip, true, &mut w, LEAST_WIDTH, most, -1.0) {
            app.settings.save();
        }
        if (w - rect.w).abs() >= 0.5 {
            app.settings.commit_box_width = w;
        }
        return;
    }
    resize_composer(app, ui, rect, b.h, column_h);
}

/// The AI command writes a message for the selected changes. While running, clicking the spinner stops it.
pub(super) fn generate_button(ui: &mut Ui, app: &mut App, target: MessageTarget, area: Rect) {
    let t = ui.theme;
    let r = ui.interact(Id::new("ai-generate"), area);
    let running = app.is_generating_message(&target);
    ui.round(area, t.radii.row, t.accent.alpha(if r.hovered { 0.16 } else { 0.08 }));
    let mut c = area.center();
    let wide = area.w >= t.s(44.0);
    if wide {
        c.x = area.x + t.s(13.0);
        let label = Rect::new(area.x + t.s(22.0), area.y, area.w - t.s(24.0), area.h);
        ui.label_with(label, "AI", t.font_w(11.0, Weight::Semibold), t.accent, Align::Center, Overflow::Clip);
    }
    if !wide && !running {
        ui.label_with(area, "AI", t.font_w(11.0, Weight::Semibold), t.accent, Align::Center, Overflow::Clip);
    } else if running && !r.hovered {
        components::spinner(ui, c, t.s(6.0), t.text2);
    } else {
        let icon = t.s(if running { 11.0 } else { 14.0 });
        let (glyph, color) = if running { (Icon::Dismiss, t.text2) } else { (Icon::TextGrammarWand, t.accent) };
        ui.icon(glyph, Rect::new(c.x - icon / 2.0, c.y - icon / 2.0, icon, icon), color);
    }
    let name = app.ai_name();
    let tip = if running {
        lf!("Stop {name}", "停止 {name}")
    } else if app.settings.ai_tool().is_none() {
        l("Generate the commit message with AI: set it up first", "用 AI 生成提交说明：先设置 AI")
    } else {
        lf!("Generate the commit message with {name}", "用 {name} 生成提交说明")
    };
    ui.tooltip(&r, &app.tip(tip, "git.generateMessage"));
    if r.clicked {
        app.generate_commit_message();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_message_expands_for_focus_and_multiline_drafts() {
        let t = Theme::new(crate::theme_file::standard(), false, 13.0, 13.0);
        let height = |focused, text| composer_height(&t, 400.0, 140.0, focused, text, false);
        assert_eq!(height(false, ""), 104.0);
        assert_eq!(height(false, "Subject"), 104.0);
        assert_eq!(height(true, ""), 180.0);
        assert_eq!(height(false, "Subject\n\nBody"), 180.0);
    }

    #[test]
    fn resized_message_keeps_room_for_the_list_and_scales_with_the_ui() {
        let t = Theme::new(crate::theme_file::standard(), true, 13.0, 13.0);
        assert_eq!(composer_height(&t, 500.0, 220.0, true, "", false), 260.0);
        assert_eq!(composer_height(&t, 500.0, 220.0, true, "", true), 297.0);
        assert_eq!(composer_height(&t, 240.0, 220.0, true, "", true), 176.0);
        let large = Theme::new(crate::theme_file::standard(), true, 26.0, 13.0);
        assert_eq!(composer_height(&large, 1000.0, 220.0, true, "", false), 520.0);
    }
}
