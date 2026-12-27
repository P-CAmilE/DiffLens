//! Searchable title bar selectors. Their filters never affect the commit graph.

use super::components::{self, ViewState};
use crate::app::project::ProjectId;
use crate::app::App;
use crate::core::fuzzy;
use crate::core::history::{GitRef, RefKind};
use crate::core::lang::l;
use crate::geom::Rect;
use crate::icons::Icon;
use crate::input::{Key, Modifiers};
use crate::paint::{Overflow, Weight};
use crate::platform::Platform;
use crate::text_field::{FieldOutcome, TextField};
use crate::ui::{layer, Align, Id, Ui};
use crate::widgets::{scroll_area, Scroll};

#[derive(Clone, Copy)]
enum Row {
    Section(usize, usize),
    Choice(usize),
}

#[derive(PartialEq)]
struct Worktree {
    id: ProjectId,
    title: String,
    branch: String,
    path: String,
}

pub(super) struct Picker {
    root: Option<ProjectId>,
    worktrees: Vec<Worktree>,
    project: ProjectId,
    anchor: Rect,
    previous_focus: Option<Id>,
    field: TextField,
    refs: Vec<GitRef>,
    rows: Vec<Row>,
    folded: [bool; 2],
    search_folded: [bool; 2],
    selected: Option<usize>,
    scroll: Scroll,
}

fn search_id() -> Id {
    Id::new("branch-picker-search")
}

pub(super) fn open(vs: &mut ViewState, ui: &mut Ui, project: ProjectId, anchor: Rect) {
    vs.branch_picker = Some(Picker::new(project, anchor, ui.st.focus));
    ui.focus(search_id());
    ui.request_repaint();
}

pub(super) fn open_worktrees(vs: &mut ViewState, ui: &mut Ui, project: ProjectId, root: ProjectId, anchor: Rect) {
    let mut picker = Picker::new(project, anchor, ui.st.focus);
    picker.root = Some(root);
    vs.branch_picker = Some(picker);
    ui.focus(search_id());
    ui.request_repaint();
}

fn score(query: &str, name: &str) -> Option<i64> {
    if query.is_empty() {
        return Some(0);
    }
    // For non-ASCII queries require whole characters, not a sequence of unrelated UTF-8 bytes.
    if !query.is_ascii() {
        let lower = name.to_lowercase();
        let mut chars = lower.chars();
        if !query.chars().all(|c| chars.any(|candidate| candidate == c)) {
            return None;
        }
        return fuzzy::match_path(query.as_bytes(), &lower, false).map(|m| m.score);
    }
    fuzzy::match_path(query.as_bytes(), name, false).map(|m| m.score)
}

impl Picker {
    pub(super) fn is_worktree(&self) -> bool {
        self.root.is_some()
    }

    fn new(project: ProjectId, anchor: Rect, previous_focus: Option<Id>) -> Self {
        Self {
            project,
            anchor,
            previous_focus,
            root: None,
            worktrees: Vec::new(),
            field: TextField::default(),
            refs: Vec::new(),
            rows: Vec::new(),
            folded: [false, true],
            search_folded: [false; 2],
            selected: None,
            scroll: Scroll::default(),
        }
    }

    fn folds(&mut self) -> &mut [bool; 2] {
        if self.field.text.trim().is_empty() {
            &mut self.folded
        } else {
            &mut self.search_folded
        }
    }

    fn rebuild(&mut self) {
        let folded = *self.folds();
        let query: String = self
            .field
            .text
            .to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        self.rows.clear();
        self.selected = None;
        if self.root.is_some() {
            let mut matches: Vec<_> = self
                .worktrees
                .iter()
                .enumerate()
                .filter_map(|(i, tree)| {
                    let best = [&tree.title, &tree.branch, &tree.path]
                        .into_iter()
                        .filter_map(|s| score(&query, s))
                        .max()?;
                    Some((i, best))
                })
                .collect();
            matches.sort_by_key(|&(_, s)| std::cmp::Reverse(s));
            self.rows.extend(matches.into_iter().map(|(i, _)| Row::Choice(i)));
            self.selected = if query.is_empty() {
                self.worktrees.iter().position(|tree| tree.id == self.project)
            } else {
                (!self.rows.is_empty()).then_some(0)
            };
            return;
        }
        let mut best = i64::MIN;
        for (group, kind) in [RefKind::Local, RefKind::Remote].into_iter().enumerate() {
            let mut matches: Vec<_> = self
                .refs
                .iter()
                .enumerate()
                .filter(|(_, r)| r.kind == kind)
                .filter_map(|(i, r)| score(&query, &r.short_name).map(|s| (i, s)))
                .collect();
            if matches.is_empty() {
                continue;
            }
            self.rows.push(Row::Section(group, matches.len()));
            if folded[group] {
                continue;
            }
            if !query.is_empty() {
                matches.sort_by_key(|&(_, s)| std::cmp::Reverse(s));
            }
            for (index, score) in matches {
                if score > best {
                    self.selected = Some(self.rows.len());
                    best = score;
                }
                self.rows.push(Row::Choice(index));
            }
        }
    }

    fn step(&mut self, down: bool) {
        let n = self.rows.len();
        let start = self.selected.unwrap_or_default();
        for delta in 1..=n {
            let i = if down { (start + delta) % n } else { (start + n - delta) % n };
            if matches!(self.rows[i], Row::Choice(_)) {
                self.selected = Some(i);
                break;
            }
        }
    }
}

enum Action {
    Close,
    Switch(usize),
    New,
}

pub(super) fn show(app: &mut App, vs: &mut ViewState, ui: &mut Ui, platform: &mut dyn Platform) {
    let Some(mut picker) = vs.branch_picker.take() else { return };
    if app.popup.is_some() || app.menu.is_some() || app.selected != Some(picker.project) {
        if ui.has_focus(search_id()) {
            ui.st.focus = picker.previous_focus;
        }
        return;
    }
    if let Some(root) = picker.root {
        // Discovery can finish after the selector opens.
        let trees: Vec<_> = app
            .projects
            .iter()
            .filter(|p| p.id == root || p.worktree_of == Some(root))
            .map(|p| Worktree {
                id: p.id,
                title: if p.id == root {
                    l("Main worktree", "主工作区")
                } else {
                    p.name.clone()
                },
                branch: p.branch_label(),
                path: crate::core::ssh::display(&p.url),
            })
            .collect();
        if trees != picker.worktrees {
            picker.worktrees = trees;
            picker.rebuild();
        }
    } else if picker.refs != app.git_graph.refs {
        picker.refs.clone_from(&app.git_graph.refs);
        picker.rebuild();
    }
    let action = ui.with_layer(layer::MENU, |ui| panel(&mut picker, ui, platform));
    let Some(action) = action else {
        vs.branch_picker = Some(picker);
        return;
    };
    ui.st.focus = picker.previous_focus;
    ui.request_repaint();
    match action {
        Action::Close => {}
        Action::Switch(index) if picker.root.is_some() => app.select(picker.worktrees[index].id),
        Action::New if picker.root.is_some() => app.new_worktree(picker.root.unwrap()),
        Action::Switch(index) => app.checkout(picker.refs[index].clone(), picker.project),
        Action::New => app.new_branch(),
    }
}

fn panel(p: &mut Picker, ui: &mut Ui, platform: &mut dyn Platform) -> Option<Action> {
    let t = ui.theme;
    let back = ui.block(Id::new("branch-picker-back"), ui.bounds());
    if back.pressed || back.secondary || back.middle || ui.take_key(Key::Escape, Modifiers::NONE) {
        return Some(Action::Close);
    }
    let bounds = ui.bounds().inset(t.s(8.0));
    let top = p.anchor.bottom() + t.s(4.0);
    let row_h = t.s(26.0);
    let header = t.s(42.0);
    let footer = t.s(36.0);
    let gap = t.s(6.0);
    let height = (p.rows.len().max(1) as f32 * row_h + header + footer + gap)
        .min(t.s(420.0))
        .min(bounds.bottom() - top);
    let mut area = Rect::new(p.anchor.x, top, t.s(306.0), height)
        .clamped_into(&bounds)
        .snapped(ui.painter.scale());
    components::popup_panel(ui, area);
    ui.block(Id::new("branch-picker-panel"), area);
    let search = area.take_top(header).inset(t.s(8.0));
    let new = area.take_bottom(footer);
    area.take_bottom(gap);
    let down = ui.take_key(Key::Down, Modifiers::NONE);
    let up = ui.take_key(Key::Up, Modifiers::NONE);
    let response = components::filter_field_with(
        ui,
        platform,
        search_id(),
        search,
        &mut p.field,
        &if p.root.is_some() {
            l("Search worktrees or branches", "搜索工作区或分支")
        } else {
            l("Search branches", "搜索分支")
        },
        Icon::Search,
    );
    if response == FieldOutcome::Changed {
        p.search_folded = [false; 2];
        p.scroll = Scroll::default();
        p.rebuild();
        ui.request_repaint();
    }
    if up || down {
        p.step(down);
        ui.request_repaint();
    }
    if let Some(i) = p.selected {
        if up || down || response == FieldOutcome::Changed {
            p.scroll.reveal(i as f32 * row_h, row_h, area.h);
        }
        if response == FieldOutcome::Submit {
            if let Row::Choice(index) = p.rows[i] {
                return Some(Action::Switch(index));
            }
        }
    }

    let mut action = None;
    let mut toggle = None;
    let folds = *p.folds();
    let content = p.rows.len() as f32 * row_h;
    scroll_area(ui, Id::new("branch-picker-scroll"), area, content, &mut p.scroll);
    let rows = area.inset_by(gap, 0.0, gap + crate::widgets::scrollbar_gutter(ui, area, content), 0.0);
    ui.clipped(area, |ui| {
        if p.rows.is_empty() {
            let text = if p.root.is_some() {
                l("No matching worktrees", "没有匹配的工作区")
            } else if p.field.text.trim().is_empty() {
                l("No branches", "暂无分支")
            } else {
                l("No matching branches", "没有匹配的分支")
            };
            ui.label_with(area, &text, t.font(12.0), t.text3, Align::Center, Overflow::Ellipsis);
        }
        let first = (p.scroll.offset / row_h) as usize;
        for (i, row) in p.rows.iter().enumerate().skip(first) {
            let y = area.y + i as f32 * row_h - p.scroll.offset;
            if y >= area.bottom() {
                break;
            }
            let r = Rect::new(rows.x, y, rows.w, row_h);
            let icon = Rect::new(r.x + t.s(6.0), r.center().y - t.s(7.0), t.s(14.0), t.s(14.0));
            let text = r.inset_by(t.s(26.0), 0.0, t.s(6.0), 0.0);
            match *row {
                Row::Section(group, count) => {
                    let hit = ui.interact(Id::new("branch-picker-group").with(group), r);
                    if hit.hovered {
                        ui.round(r, t.radii.control, t.hover);
                    }
                    ui.icon(
                        if folds[group] { Icon::ChevronRight } else { Icon::ChevronDown },
                        icon,
                        t.text3,
                    );
                    let title = if group == 0 {
                        l("Local Branches", "本地分支")
                    } else {
                        l("Remote Branches", "远程分支")
                    };
                    ui.label_with(
                        text,
                        &format!("{title}  {count}"),
                        t.font_w(11.5, Weight::Semibold),
                        t.text2,
                        Align::Left,
                        Overflow::Ellipsis,
                    );
                    if hit.clicked {
                        toggle = Some((group, i, count));
                    }
                }
                Row::Choice(index) if p.root.is_some() => {
                    let tree = &p.worktrees[index];
                    let hit = ui.interact(Id::new("worktree").with(tree.id), r);
                    if hit.hovered {
                        ui.round(r, t.radii.control, t.hover);
                    } else if p.selected == Some(i) {
                        ui.round(r, t.radii.control, t.selection);
                    }
                    let active = tree.id == p.project;
                    ui.icon(
                        if active { Icon::Checkmark } else { Icon::Layers },
                        icon,
                        if active { t.accent } else { t.text3 },
                    );
                    let mut name = text;
                    let branch = name.take_right(text.w * 0.43);
                    name.take_right(t.s(6.0));
                    ui.label_with(name, &tree.title, t.font(12.5), t.text, Align::Left, Overflow::EllipsisMiddle);
                    ui.label_with(
                        branch,
                        &tree.branch,
                        t.font(11.5),
                        t.text2,
                        Align::Right,
                        Overflow::EllipsisMiddle,
                    );
                    ui.tooltip(&hit, &tree.path);
                    if hit.clicked {
                        action = Some(Action::Switch(index));
                    }
                }
                Row::Choice(index) => {
                    let branch = &p.refs[index];
                    let hit = ui.interact(Id::new("branch-picker-item").with(&branch.name), r);
                    if hit.hovered {
                        ui.round(r, t.radii.control, t.hover);
                    } else if p.selected == Some(i) {
                        ui.round(r, t.radii.control, t.selection);
                    }
                    let glyph = if branch.is_head {
                        Icon::Checkmark
                    } else if branch.kind == RefKind::Remote {
                        Icon::Cloud
                    } else {
                        Icon::Branch
                    };
                    ui.icon(glyph, icon, if branch.is_head { t.accent } else { t.text3 });
                    ui.label_with(
                        text,
                        &branch.short_name,
                        t.font(12.5),
                        t.text,
                        Align::Left,
                        Overflow::EllipsisMiddle,
                    );
                    ui.tooltip(&hit, &branch.short_name);
                    if hit.clicked {
                        action = Some(Action::Switch(index));
                    }
                }
            }
        }
    });
    if let Some((group, index, count)) = toggle {
        p.folds()[group] ^= true;
        p.rebuild();
        if !p.folds()[group] {
            // Keep the header and the first few branches in view when opening a long list.
            p.scroll
                .reveal(index as f32 * row_h, (row_h * (1 + count.min(3)) as f32).min(area.h), area.h);
        }
        ui.focus(search_id());
        ui.request_repaint();
    }
    let label = if p.root.is_some() {
        l("New Worktree…", "新建工作区…")
    } else {
        l("New Branch…", "新建分支…")
    };
    if add_row(ui, new, &label).clicked {
        return Some(Action::New);
    }
    action
}

pub(super) fn add_row(ui: &mut Ui, new: Rect, label: &str) -> crate::ui::Response {
    let t = ui.theme;
    ui.hline(new.x, new.y, new.w, t.hairline);
    let hit = ui.interact(Id::new("picker-new").with(label), new.inset(t.s(5.0)));
    if hit.hovered {
        ui.round(hit.rect, t.radii.control, t.hover);
    }
    ui.icon(
        Icon::Add,
        Rect::new(new.x + t.s(12.0), new.center().y - t.s(7.0), t.s(14.0), t.s(14.0)),
        t.accent,
    );
    ui.label(new.inset_xy(t.s(32.0), 0.0), label, t.font(12.0), t.text);
    hit
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(name: &str, kind: RefKind) -> GitRef {
        GitRef {
            name: name.into(),
            short_name: name.into(),
            kind,
            target: String::new(),
            upstream: None,
            ahead: 0,
            behind: 0,
            upstream_gone: false,
            is_head: false,
            date: 0,
        }
    }

    fn visible(p: &Picker) -> Vec<&str> {
        p.rows
            .iter()
            .filter_map(|row| match row {
                Row::Choice(i) => Some(p.refs[*i].short_name.as_str()),
                Row::Section(..) => None,
            })
            .collect()
    }

    #[test]
    fn search_includes_collapsed_groups_and_preserves_browse_folds() {
        let mut p = Picker::new(1, Rect::default(), None);
        p.refs = vec![
            branch("topic", RefKind::Local),
            branch("origin/topic", RefKind::Remote),
            branch("topic-tag", RefKind::Tag),
        ];
        p.rebuild();
        assert_eq!(visible(&p), ["topic"]);
        *p.folds() = [true, false];
        p.rebuild();
        assert_eq!(visible(&p), ["origin/topic"]);
        p.field.set_text("TpC");
        p.rebuild();
        assert_eq!(visible(&p), ["topic", "origin/topic"]);
        p.step(true);
        assert_eq!(p.selected, Some(3));
        p.step(true);
        assert_eq!(p.selected, Some(1));
        p.folds()[1] = true;
        p.rebuild();
        assert_eq!(visible(&p), ["topic"]);
        p.field.set_text("");
        p.rebuild();
        assert_eq!(visible(&p), ["origin/topic"]);
    }

    #[test]
    fn fuzzy_search_matches_whole_characters_and_handles_empty_results() {
        let mut p = Picker::new(1, Rect::default(), None);
        p.refs = vec![branch("origin/修复搜索", RefKind::Remote)];
        p.field.set_text("修 索");
        p.rebuild();
        assert_eq!(visible(&p), ["origin/修复搜索"]);
        p.field.set_text("索修");
        p.rebuild();
        p.step(false);
        assert!(p.rows.is_empty());
        assert_eq!(p.selected, None);
    }
}
