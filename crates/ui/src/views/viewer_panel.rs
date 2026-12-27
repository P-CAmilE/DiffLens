//! The right column: the diff or file viewer, with its header, the conflict bar, the find bar and the pane titles.

use std::sync::Arc;

use super::components::{self, ViewState};
use crate::theme::radii;
use crate::app::project::{ProjectId, ProjectTab};
use crate::app::viewer::ViewerEvent;
use crate::app::{ids, App, ClipboardCommand, MenuItem};
use crate::canvas::CanvasAction;
use crate::core::diff::{Content, Source};
use crate::core::lang::l;
use crate::core::lf;
use crate::core::remote::ConflictBase;
use crate::core::util::{date_time_text, relative_text};
use crate::geom::{Color, Point, Rect, Size};
use crate::icons::Icon;
use crate::input::{Event, Key};
use crate::markdown::view::MdAction;
use crate::markdown::MarkdownMode;
use crate::paint::{ImageSource, Overflow, TextStyle, Weight};
use crate::platform::Platform;
use crate::text_field::FieldOutcome;
use crate::ui::{Align, Id, Ui};
use crate::widgets::icon_button;

/// The decoded-image handles of the image on screen, kept while it stays.
#[derive(Default)]
pub struct ImageCache {
    key: (usize, usize),
    old: Option<ImageSource>,
    new: Option<ImageSource>,
}

pub fn viewer_panel(app: &mut App, vs: &mut ViewState, ui: &mut Ui, platform: &mut dyn Platform, rect: Rect) {
    // A file opened on its own shows with no project too, where the welcome would be.
    let id = app.selected;
    if id.is_none() && !app.viewer.loose {
        return;
    }
    let t = ui.theme;
    ui.fill(rect, t.window);
    let mut area = rect;
    let tabbed = app.tabbed_project().filter(|p| Some(*p) == id);
    if let Some(pid) = tabbed {
        let tabs = area.take_top(t.s(36.0));
        tab_strip(app, ui, pid, tabs.inset_xy(t.s(8.0), 0.0));
        ui.hline(tabs.x, tabs.bottom() - 1.0, tabs.w, t.hairline);
    }
    let header = area.take_top(t.s(38.0));
    ui.clipped(header, |ui| viewer_header(app, ui, id, header, tabbed.is_some()));
    ui.hline(area.x, area.y, area.w, t.hairline);
    area.take_top(1.0);
    // A terminal dragged up over the viewer may leave it only its header (#99): what is under the header is cut off
    // where the viewer ends, not drawn into the header.
    ui.clipped(area, |ui| viewer_body(app, vs, ui, platform, id, area));
}

/// What is under the viewer's header: the bars, then the file or the comparison.
fn viewer_body(app: &mut App, vs: &mut ViewState, ui: &mut Ui, platform: &mut dyn Platform, id: Option<ProjectId>, mut area: Rect) {
    let t = ui.theme;
    let url = id.and_then(|id| app.project(id)).map(|p| p.url.clone());
    let conflict_path = app
        .viewer
        .request
        .as_ref()
        .filter(|r| app.viewer.shows_conflicts() && Some(&r.root) == url.as_ref())
        .map(|r| r.path.clone());
    if let (Some(path), Some(id)) = (conflict_path, id) {
        let bar = area.take_top(t.s(36.0));
        conflict_bar(app, ui, id, &path, bar);
    }
    if app.viewer.find_visible {
        let bar = area.take_top(t.s(34.0));
        find_bar(app, ui, platform, bar);
    }
    // The canvas.
    let focused = ui.has_focus(ids::canvas());
    if app.viewer.request.is_none() {
        empty_state(app, ui, id, area);
        return;
    }
    let content = app.viewer.document().map(|d| match &d.content {
        Content::Text => 0,
        Content::Image { .. } => 1,
        Content::Message { .. } => 2,
    });
    match content {
        Some(0) => text_content(app, ui, platform, area),
        Some(1) => {
            let r = ui.interact(ids::canvas(), area);
            if r.pressed {
                ui.focus(ids::canvas());
            }
            image_diff(app, vs, ui, area);
            if focused && ui.take_key(Key::Escape, crate::input::Modifiers::NONE) {
                app.viewer.events.push(ViewerEvent::Exit);
            }
        }
        Some(_) => {
            let r = ui.interact(ids::canvas(), area);
            if r.pressed {
                ui.focus(ids::canvas());
            }
            if let Some(Content::Message { title, detail }) = app.viewer.document().map(|d| d.content.clone()) {
                components::empty_state(ui, area, Icon::Document, &title, &detail);
            }
            if focused && ui.take_key(Key::Escape, crate::input::Modifiers::NONE) {
                app.viewer.events.push(ViewerEvent::Exit);
            }
        }
        None => {
            if app.viewer.is_loading {
                components::spinner(ui, area.center(), t.s(8.0), t.text3);
            }
        }
    }
}

/// The text of a file or of a comparison: the code view, and for Markdown (#42) what it reads as, in the code's
/// place or beside it.
fn text_content(app: &mut App, ui: &mut Ui, platform: &mut dyn Platform, area: Rect) {
    let t = ui.theme;
    app.viewer.prepare_markdown(t);
    let mode = app.viewer.markdown_mode.filter(|_| app.viewer.markdown.is_some()).unwrap_or(MarkdownMode::Source);
    // The keyboard is in a view that shows.
    if mode == MarkdownMode::Rendered && ui.has_focus(ids::canvas()) {
        ui.focus(ids::markdown());
    } else if mode == MarkdownMode::Source && ui.has_focus(ids::markdown()) {
        ui.focus(ids::canvas());
    }
    let (mut code_area, rendered_area) = match mode {
        MarkdownMode::Source => (Some(area), None),
        MarkdownMode::Rendered => (None, Some(area)),
        MarkdownMode::Split => {
            let width = (area.w / 2.0).round();
            (Some(Rect::new(area.x, area.y, area.w - width, area.h)), Some(Rect::new(area.right() - width, area.y, width, area.h)))
        }
    };

    if let Some(command) = app.pending_clipboard.take() {
        let clipboard = platform.clipboard();
        let taken = match app.viewer.markdown.as_deref_mut().filter(|_| ui.has_focus(ids::markdown())) {
            Some(view) => {
                match command {
                    ClipboardCommand::Copy => view.copy(clipboard),
                    ClipboardCommand::Cut => view.cut(&mut app.viewer.canvas, clipboard),
                    ClipboardCommand::Paste => view.paste(&mut app.viewer.canvas, clipboard),
                }
                true
            }
            None => false,
        };
        if !taken {
            match command {
                ClipboardCommand::Copy => app.viewer.canvas.copy(clipboard),
                ClipboardCommand::Cut => app.viewer.canvas.cut(ui, clipboard),
                ClipboardCommand::Paste => app.viewer.canvas.paste(clipboard),
            }
        }
    }

    let mut actions = Vec::new();
    if let Some(code) = code_area.as_mut() {
        let titles = app.viewer.document().filter(|d| !d.is_plain_file).map(|d| (d.left_title.clone(), d.right_title.clone()));
        if let Some((left, right)) = titles {
            let bar = code.take_top(t.s(22.0));
            // The canvas below is as wide as the bar: the titles follow the line between the sides wherever it was dragged.
            let half = app.viewer.canvas.pane_width_in(bar.w);
            pane_titles(ui, bar, &left, &right, app.viewer.unified, half);
        }
        let focused = ui.has_focus(ids::canvas());
        if focused {
            app.viewer.canvas.handle_input(ui, platform.clipboard());
        }
        // Turning the wheel on past an end moves to the file beyond it (PR #50): named as a turn reaches an end.
        app.viewer.canvas.set_pulls_into_files(app.settings.scroll_into_next_file);
        if matches!(ui.event, Some(crate::input::Event::Wheel { .. })) && app.viewer.canvas.wheel_may_pull() {
            app.viewer.canvas.neighbour_files = (app.peek_file(-1), app.peek_file(1));
        }
        actions = app.viewer.canvas.show(ui, ids::canvas(), *code, focused);
    }
    if let Some(mut rect) = rendered_area {
        if mode == MarkdownMode::Split {
            ui.vline(rect.x, rect.y, rect.h, t.hairline);
            rect.take_left(1.0);
        }
        app.viewer.markdown_follows_canvas();
        // A commit's version shows the commit's pictures; pictures on the web come only when Settings says so.
        let web = app.picture_fetcher(&*platform);
        let revision = app.viewer.picture_revision();
        if let Some(view) = app.viewer.markdown.as_deref_mut() {
            view.set_picture_sources(revision, web, Some(platform.waker()));
        }
        let viewer = &mut app.viewer;
        let told = match viewer.markdown.as_deref_mut() {
            Some(view) => view.show(ui, ids::markdown(), rect, &mut viewer.canvas, platform.clipboard()),
            None => Vec::new(),
        };
        // What was done to the text there was done through the canvas, which tells of it too.
        actions.extend(viewer.canvas.take_actions());
        for action in told {
            match action {
                MdAction::Edited => actions.push(CanvasAction::Edited),
                MdAction::Exit => actions.push(CanvasAction::Exit),
                MdAction::Zoom(delta) => actions.push(CanvasAction::Zoom(delta)),
                MdAction::Scrolled => {
                    viewer.canvas_follows_markdown();
                    ui.request_repaint();
                }
                MdAction::OpenLink(link) => viewer.open_markdown_link(&link),
                MdAction::ContextMenu { at, link } => viewer.markdown_menu(at, link),
            }
        }
    }

    // One edit is one thing to save and to compare, however many told of it.
    let mut edited = false;
    actions.retain(|action| !matches!(action, CanvasAction::Edited) || !std::mem::replace(&mut edited, true));
    for action in &actions {
        if let CanvasAction::DividerMoved(split) = action {
            app.settings.diff_split = *split;
            app.settings.save();
        }
    }
    let mut size = app.settings.font_size;
    if app.viewer.handle_canvas_actions(actions, &mut size) {
        app.settings.font_size = size;
        app.settings.save();
    }
    if let Some(code) = code_area {
        if let Some(note) = app.viewer.document().and_then(|d| d.note.clone()) {
            note_capsule(ui, code, &note);
        }
        if let Some((entry, anchor)) = app.viewer.canvas.annotation_hover.clone() {
            annotation_card(ui, code, &entry, anchor, (app.settings.font_size * 1.5).round());
        }
    }
}

// MARK: - Header

/// The less frequent switches are always in More. Pinned ones are duplicated on the bar when space permits.
struct ViewerTool {
    key: &'static str,
    command: &'static str,
    id: &'static str,
    icon: Icon,
    title: String,
    active: bool,
    enabled: bool,
    toggle: fn(&mut App),
}

impl ViewerTool {
    fn pinned(&self, app: &App) -> bool {
        app.settings.pinned_diff_tools.iter().any(|key| key == self.key)
    }
}

fn viewer_tools(app: &App, diff: bool) -> Vec<ViewerTool> {
    if !app.viewer.is_text_document() || app.viewer.markdown_mode == Some(MarkdownMode::Rendered) {
        return Vec::new();
    }
    let mut tools = vec![
        ViewerTool {
            key: "annotate", command: "git.annotate", id: "viewer-annotate", icon: Icon::Person,
            title: l("Annotate with Git Blame", "逐行追溯 (Blame)"), active: app.viewer.annotating,
            enabled: app.viewer.annotating || app.viewer.can_annotate(), toggle: |app| app.viewer.toggle_annotate(),
        },
        ViewerTool {
            key: "wrap", command: "view.wrap", id: "viewer-wrap", icon: Icon::TextWrap,
            title: l("Soft-Wrap Lines", "自动换行"), active: app.settings.wrap_lines, enabled: true, toggle: App::toggle_wrap,
        },
    ];
    if diff {
        tools.extend([
            ViewerTool {
                key: "whitespace", command: "view.whitespace", id: "viewer-ws", icon: Icon::TextWholeWord,
                title: l("Ignore Whitespace", "忽略空白差异"), active: app.settings.ignore_whitespace, enabled: true, toggle: App::toggle_whitespace,
            },
            ViewerTool {
                key: "fold", command: "view.fold", id: "viewer-fold", icon: Icon::ArrowMinimizeVertical,
                title: l("Collapse Unchanged Lines", "折叠未变更的行"), active: app.settings.fold_unchanged, enabled: true, toggle: App::toggle_folding,
            },
        ]);
    }
    tools
}

fn toggle_find(app: &mut App) {
    if app.viewer.find_visible {
        app.viewer.hide_find();
    } else {
        app.viewer.show_find();
        app.focus_request = Some(ids::find_field());
    }
}

fn more_menu(app: &mut App, anchor: Rect, tools: &[ViewerTool], mut items: Vec<MenuItem>) {
    items.push(MenuItem::separator());
    for tool in tools {
        items.push(MenuItem::new(&tool.title, tool.toggle).checked(tool.active).disabled(!tool.enabled).shortcut(app.shortcut_label(tool.command)));
    }
    if !tools.is_empty() {
        let pins: Vec<_> = tools.iter().map(|tool| {
            let key = tool.key;
            MenuItem::new(&tool.title, move |app| {
                let pinned = &mut app.settings.pinned_diff_tools;
                if pinned.iter().any(|name| name == key) {
                    pinned.retain(|name| name != key);
                } else {
                    pinned.push(key.to_string());
                }
                app.settings.save();
            }).checked(tool.pinned(app))
        }).collect();
        items.push(MenuItem::separator());
        items.push(MenuItem::new(l("Pin Tools to Toolbar…", "固定工具到工具栏…"), move |app| app.open_menu_from(anchor, pins)));
    }
    items.push(MenuItem::separator());
    if app.viewer.hunk_count() > 0 {
        items.push(MenuItem::new(l("Copy Current Change", "复制当前这处变更"), App::copy_current_change).shortcut(app.shortcut_label("file.copyChange")));
    }
    items.push(MenuItem::new(l("Copy Path", "复制路径"), |app| app.copy_path(false)).shortcut(app.shortcut_label("file.copyPath")));
    items.push(MenuItem::new(l("Close File", "关闭文件"), App::close_viewer_file).shortcut(app.shortcut_label("view.closeFile")));
    app.open_menu_from(anchor, items);
}

fn viewer_header(app: &mut App, ui: &mut Ui, id: Option<ProjectId>, mut rect: Rect, tabbed: bool) {
    let t = ui.theme;
    if app.combined_sidebar && app.maximized_panel().is_none() && (ui.bounds().w < 900.0 || app.navigation_collapsed) {
        let toggle = rect.take_left(t.s(32.0)).inset_xy(t.s(3.0), t.s(7.0));
        let tip = if app.navigation_collapsed { l("Show sidebar", "显示侧栏") } else { l("Hide sidebar", "收起侧栏") };
        if icon_button(ui, Id::new("navigation-toggle"), toggle, Icon::PanelLeft, &tip, true, !app.navigation_collapsed).clicked {
            app.toggle_navigation();
        }
    }
    if app.viewer.request.is_none() {
        if let Some(p) = id.and_then(|id| app.project(id)) {
            let font = t.font_w(13.0, Weight::Medium);
            let mut title = rect.inset_xy(t.s(14.0), 0.0);
            title.w = title.w.min(ui.text_width(&p.name, font).ceil() + t.s(2.0));
            ui.label(title, &p.name, font, t.text2);
            let hit = ui.interact(Id::new("viewer-project"), title);
            ui.tooltip(&hit, &zoom_tip());
            viewer_title(app, ui, &hit);
        }
        return;
    }
    let is_text = app.viewer.is_text_document();
    let diff = is_text && app.viewer.document().is_some_and(|d| !d.is_plain_file);
    let markdown = app.viewer.markdown_mode;
    let compare = diff && markdown != Some(MarkdownMode::Rendered);
    let mut overflow = Vec::new();

    // Keep the filename and navigation usable before spending space on labels and pinned tools.
    let mut bar = rect.inset_xy(t.s(8.0), 0.0);
    let step = t.s(28.0);
    let next = |bar: &mut Rect| bar.take_right(step).centered(Size::new(t.s(26.0), t.s(24.0)));
    if !tabbed && bar.w > t.s(230.0) {
        let close = next(&mut bar);
        let hit = ui.interact(Id::new("viewer-close"), close);
        if hit.hovered {
            ui.round(close, t.radii.control, t.hover);
        }
        let g = t.s(10.0);
        ui.icon(Icon::Dismiss, close.centered(Size::new(g, g)), if hit.hovered { t.text } else { t.text2 });
        ui.tooltip(&hit, &app.tip(l("Close File", "关闭文件"), "view.closeFile"));
        if hit.clicked {
            app.close_viewer_file();
            return;
        }
    }
    let more = next(&mut bar);
    let open = icon_button(ui, Id::new("viewer-more"), more, Icon::MoreHorizontal, &l("More Actions", "更多操作"), true, false).clicked;
    let tools = if open || !app.settings.pinned_diff_tools.is_empty() { viewer_tools(app, diff) } else { Vec::new() };
    if app.viewer.is_blaming {
        components::spinner(ui, Point::new(more.right() - t.s(3.0), more.bottom() - t.s(3.0)), t.s(4.0), t.text2);
    }
    if is_text {
        let title = l("Find in File", "在文件中查找");
        if bar.w >= t.s(120.0) {
            if icon_button(ui, Id::new("viewer-find"), next(&mut bar), Icon::Search, &app.tip(title, "nav.find"), true, app.viewer.find_visible).clicked {
                toggle_find(app);
            }
        } else if open {
            overflow.push(MenuItem::new(title, toggle_find).checked(app.viewer.find_visible).shortcut(app.shortcut_label("nav.find")));
        }
    }

    let total = app.viewer.hunk_count();
    let current = app.viewer.focused_hunk();
    let position = match current {
        Some(i) => format!("{} / {total}", i + 1),
        None if total > 0 => format!("– / {total}"),
        None => "0 / 0".to_string(),
    };
    let count_font = t.mono(11.5).weight(Weight::Medium);
    let count_w = ui.text_width(&format!("{total} / {total}"), count_font).ceil() + t.s(6.0);
    let nav_w = step * 2.0 + count_w + t.s(8.0);
    let show_nav = diff && bar.w >= nav_w + t.s(84.0);
    let reserved = t.s(94.0) + if show_nav { nav_w } else { 0.0 };
    let mode_w = 2.0 * step + t.s(14.0);
    let markdown_w = step * 4.0 + t.s(10.0);
    let show_mode = compare && bar.w >= reserved + mode_w;
    let keep = reserved + if show_mode { mode_w } else { 0.0 };
    let show_markdown = markdown.is_some() && bar.w >= keep + markdown_w;
    let keep = keep + if show_markdown { markdown_w } else { 0.0 };
    for tool in &tools {
        if tool.pinned(app) && bar.w >= keep + step + t.s(70.0) {
            if icon_button(ui, Id::new(tool.id), next(&mut bar), tool.icon, &app.tip(tool.title.clone(), tool.command), tool.enabled, tool.active).clicked {
                (tool.toggle)(app);
            }
        }
    }
    if let Some(mode) = markdown {
        let outline = l("Outline", "大纲");
        if show_markdown {
            if icon_button(ui, Id::new("viewer-md-outline"), next(&mut bar), Icon::TextBulletListTree, &app.tip(outline, "nav.outline"), true, false).clicked {
                app.show_outline();
            }
        } else if open {
            overflow.push(MenuItem::new(outline, App::show_outline).shortcut(app.shortcut_label("nav.outline")));
        }
        let switches = [
            (MarkdownMode::Rendered, "viewer-md-rendered", Icon::DocumentText, l("Rendered · edit as it reads", "渲染视图 · 所见即所得地编辑")),
            (MarkdownMode::Split, "viewer-md-split", Icon::SplitPreview, l("Source and Rendered Side by Side", "源码与渲染并排")),
            (MarkdownMode::Source, "viewer-md-source", Icon::Code, l("Markdown Source", "Markdown 源码")),
        ];
        for (to, name, icon, title) in switches {
            if show_markdown {
                let tip = if to == MarkdownMode::Rendered { app.tip(title, "view.markdown") } else { title };
                if icon_button(ui, Id::new(name), next(&mut bar), icon, &tip, true, mode == to).clicked && mode != to {
                    app.set_markdown_mode(to);
                }
            } else if open {
                overflow.push(MenuItem::new(title, move |app| app.set_markdown_mode(to)).checked(mode == to));
            }
        }
        if show_markdown {
            bar.take_right(t.s(10.0));
        }
    }
    if show_mode {
        let unified = app.viewer.unified;
        let labels = [l("Split", "并排"), l("Unified", "合并")];
        let font = t.font_w(11.5, Weight::Medium);
        let width = ui.text_width(&labels[0], font).max(ui.text_width(&labels[1], font)).ceil() + t.s(16.0);
        let labeled = bar.w >= reserved + width * 2.0 + t.s(88.0);
        let button_w = if labeled { width } else { step };
        bar.take_right(t.s(6.0));
        let mut group = bar.take_right(button_w * 2.0 + t.s(4.0)).centered(Size::new(button_w * 2.0 + t.s(4.0), t.s(28.0)));
        ui.round(group, t.radii.tab, t.text.alpha(0.055));
        group = group.inset(t.s(2.0));
        for (i, (id, icon, title)) in [
            ("viewer-split", Icon::SplitVertical, l("Side-by-Side", "并排视图")),
            ("viewer-unified", Icon::SplitHorizontal, l("Unified", "合并视图")),
        ].into_iter().enumerate() {
            let r = group.take_left(button_w);
            let on = unified == (i == 1);
            let tip = app.tip(title, "view.unified");
            let hit = if labeled {
                let hit = ui.interact(Id::new(id), r);
                if on || hit.hovered {
                    ui.round(r, t.radii.control, if on { t.elevated } else { t.hover });
                }
                ui.label_with(r, &labels[i], font, if on { t.accent } else { t.text2 }, Align::Center, Overflow::Clip);
                ui.tooltip(&hit, &tip);
                hit
            } else {
                icon_button(ui, Id::new(id), r, icon, &tip, true, on)
            };
            if hit.clicked && !on {
                app.toggle_unified();
            }
        }
        bar.take_right(t.s(4.0));
    } else if open && compare {
        let title = if app.viewer.unified { l("Side-by-Side", "并排视图") } else { l("Unified", "合并视图") };
        overflow.push(MenuItem::new(title, App::toggle_unified).shortcut(app.shortcut_label("view.unified")));
    }
    if show_nav {
        bar.take_right(t.s(8.0));
        if icon_button(ui, Id::new("viewer-next"), next(&mut bar), Icon::ArrowDown, &app.tip(l("Next Difference", "下一处差异"), "nav.nextDiff"), true, false).clicked {
            app.viewer.step_difference(1);
        }
        let count = bar.take_right(count_w);
        let hit = ui.interact(Id::new("viewer-position"), count);
        ui.label_with(count, &position, count_font, if hit.hovered && total > 0 { t.accent } else { t.text2 }, Align::Center, Overflow::Clip);
        if total > 0 {
            let title = if current.is_some() { l("Jump to highlighted change", "跳到当前高亮的变更") } else { l("Jump to first change", "跳到第一处变更") };
            ui.tooltip(&hit, &title);
            if hit.clicked {
                app.viewer.focus(current.unwrap_or(0), true);
            }
        }
        if icon_button(ui, Id::new("viewer-prev"), next(&mut bar), Icon::ArrowUp, &app.tip(l("Previous Difference", "上一处差异"), "nav.prevDiff"), true, false).clicked {
            app.viewer.step_difference(-1);
        }
    } else if open && diff {
        overflow.push(MenuItem::new(l("Previous Difference", "上一处差异"), |app| app.viewer.step_difference(-1)).shortcut(app.shortcut_label("nav.prevDiff")));
        overflow.push(MenuItem::new(l("Next Difference", "下一处差异"), |app| app.viewer.step_difference(1)).shortcut(app.shortcut_label("nav.nextDiff")));
    }
    if open {
        more_menu(app, more, &tools, overflow);
    }
    ui.clipped(bar, |ui| file_path(app, ui, bar));
}

fn file_path(app: &mut App, ui: &mut Ui, rect: Rect) {
    let Some(request) = &app.viewer.request else { return };
    let t = ui.theme;
    let cy = rect.center().y;
    let end = rect.right() - t.s(6.0);
    let mut x = rect.x + t.s(6.0);
    if rect.w > t.s(112.0) {
        components::file_icon(ui, Rect::new(x, rect.y, t.s(18.0), rect.h), &request.path, 13.0);
        x += t.s(24.0);
    }
    let name = crate::core::util::file_name(&request.path);
    let name_font = t.font_w(13.0, Weight::Semibold);
    let min_name = ui.text_width(name, name_font).ceil().min(t.s(80.0));
    let mut room = (end - x - if app.viewer.is_dirty { t.s(15.0) } else { 0.0 }).max(0.0);
    let stats_font = t.mono(11.5).weight(Weight::Medium);
    let mut stats = Vec::new();
    if let Some(d) = app.viewer.document().filter(|d| matches!(d.content, Content::Text) && !d.is_plain_file) {
        for (n, sign, color) in [(d.additions(), "+", t.added), (d.deletions(), "−", t.removed)] {
            if n > 0 {
                let text = format!("{sign}{n}");
                let w = ui.text_width(&text, stats_font).ceil();
                stats.push((text, color, w));
            }
        }
        let width = stats.iter().map(|(_, _, w)| w + t.s(6.0)).sum::<f32>();
        if room >= width + min_name + t.s(6.0) {
            room -= width;
        } else {
            stats.clear();
        }
    }
    let mut reason = app.viewer.read_only_reason.as_deref();
    let reason_w = reason.map_or(0.0, |r| ui.text_width(r, t.font(10.5)).ceil().min(t.s(200.0)) + t.s(34.0));
    if room >= reason_w + min_name + t.s(6.0) {
        room -= reason_w;
    } else {
        reason = None;
    }

    let name_w = ui.text_width(name, name_font).ceil().min(room);
    let label_start = rect.x + t.s(6.0);
    let loose = app.viewer.loose;
    let directory = if loose {
        request.root.to_string_lossy().into_owned()
    } else {
        request.path.rsplit_once('/').map_or(String::new(), |(directory, _)| directory.to_owned())
    };
    let mut rest = room - name_w - t.s(6.0);
    if !directory.is_empty() && rest > t.s(48.0) && request.old_path.is_none() && !matches!(request.source, Source::Revision { .. }) {
        let font = t.font(11.5);
        let w = ui.text_width(&directory, font).ceil().min(rest - t.s(14.0));
        ui.label_with(Rect::new(x, rect.y, w + 1.0, rect.h), &directory, font, t.text2, Align::Left, Overflow::EllipsisMiddle);
        ui.label_with(Rect::new(x + w, rect.y, t.s(14.0), rect.h), "/", font, t.text3, Align::Center, Overflow::Clip);
        x += w + t.s(14.0);
        rest -= w + t.s(14.0);
    }
    ui.label_with(Rect::new(x, rect.y, name_w + 1.0, rect.h), name, name_font, t.text, Align::Left, Overflow::EllipsisMiddle);
    x += name_w + t.s(6.0);
    // The file as a commit has it (#119): "Cart.kt @ c90b9f8".
    let revision = match &request.source {
        Source::Revision { hash } => Some(hash.chars().take(7).collect::<String>()),
        _ => None,
    };
    if let Some(short) = &revision {
        let text = format!("@ {short}");
        let font = t.mono(11.5);
        let w = ui.text_width(&text, font).ceil().min(rest.max(0.0));
        if w > t.s(20.0) {
            ui.label_with(Rect::new(x, rect.y, w + 1.0, rect.h), &text, font, t.text2, Align::Left, Overflow::Ellipsis);
            x += w + t.s(6.0);
            rest -= w + t.s(6.0);
        }
    }
    if let Some(old) = request.old_path.as_ref().filter(|o| **o != request.path) {
        let text = format!("← {}", crate::core::util::file_name(old));
        let w = ui.text_width(&text, t.font(11.5)).ceil().min(rest.max(0.0));
        if w > t.s(20.0) {
            ui.label_with(Rect::new(x, rect.y, w + 1.0, rect.h), &text, t.font(11.5), t.text3, Align::Left, Overflow::Ellipsis);
            x += w + t.s(6.0);
            rest -= w + t.s(6.0);
        }
    }
    if !directory.is_empty() && rest > t.s(30.0) && (request.old_path.is_some() || revision.is_some()) {
        let w = ui.text_width(&directory, t.font(11.5)).ceil().min(rest);
        ui.label_with(Rect::new(x, rect.y, w + 1.0, rect.h), &directory, t.font(11.5), t.text3, Align::Left, Overflow::EllipsisMiddle);
        x += w + t.s(8.0);
    }
    let hover = ui.interact(Id::new("viewer-path"), Rect::new(label_start, rect.y, (x - label_start).max(0.0), rect.h));
    let mut tip = match &request.old_path {
        _ if loose => crate::core::diff::join_repo_path(&request.root, &request.path).to_string_lossy().into_owned(),
        Some(old) => format!("{old} → {}", request.path),
        None => request.path.clone(),
    };
    // The time taken to load, diff and highlight the file: here, not in the header, where it was a number that changed
    // with every file.
    if let Some(short) = &revision {
        tip = format!("{tip}\n{}", lf!("As commit {short} has it · read-only", "提交 {short} 里的版本 · 只读"));
    }
    let ms = app.viewer.load_milliseconds;
    if ms > 0.0 {
        let ms = format!("{ms:.0}");
        tip = format!("{tip}\n{}", lf!("Loaded in {ms} ms", "加载用时 {ms} ms"));
    }
    if app.current_project().is_some() {
        tip.push_str(&format!("\n{}", zoom_tip()));
    }
    ui.tooltip(&hover, &tip);

    if app.viewer.is_dirty {
        // Typed and not yet written; it goes to the file a moment after typing stops.
        let d = t.s(7.0);
        let dot = Rect::new(x, cy - d / 2.0, d, d);
        ui.painter.fill_ellipse(dot.center(), d / 2.0, d / 2.0, t.text2);
        let h = ui.interact(Id::new("dirty-dot"), dot.inset(-t.s(4.0)));
        ui.tooltip(&h, &l("Not saved yet · saved when you pause, or with Ctrl+S", "尚未写入 · 停止输入片刻后自动保存，或按 Ctrl+S"));
        x += d + t.s(8.0);
    }
    if let Some(reason) = &reason {
        let font = t.font(10.5);
        let w = ui.text_width(reason, font).ceil().min(t.s(200.0));
        let icon = t.s(10.0);
        let chip = Rect::new(x, cy - t.s(9.0), t.s(6.0) + icon + t.s(3.0) + w + t.s(6.0), t.s(18.0));
        ui.round(chip, radii::pill(chip.h), t.text3.alpha(0.12));
        ui.icon(Icon::LockClosed, Rect::new(chip.x + t.s(6.0), cy - icon / 2.0, icon, icon), t.text3);
        ui.label_with(Rect::new(chip.x + t.s(6.0) + icon + t.s(3.0), chip.y, w + 1.0, chip.h), reason, font, t.text3, Align::Left, Overflow::Ellipsis);
        x = chip.right() + t.s(8.0);
    }
    for (text, color, w) in stats {
        ui.label_with(Rect::new(x, rect.y, w + 1.0, rect.h), &text, stats_font, color, Align::Left, Overflow::Clip);
        x += w + t.s(6.0);
    }
    if app.current_project().is_some() { viewer_title(app, ui, &hover); }
}

fn viewer_title(app: &mut App, ui: &mut Ui, hit: &crate::ui::Response) {
    if hit.hovered { ui.set_cursor(crate::paint::CursorIcon::Hand); }
    app.panel_button(ui, hit, crate::layout::Region::Viewer, |_| {});
}

fn zoom_tip() -> String {
    l("Double-click to maximize or restore the preview", "双击放大或还原预览")
}

// MARK: - Tabs (#120)

const TAB_LEAST: f32 = 64.0;
const TAB_MOST: f32 = 260.0;
const TAB_GAP: f32 = 2.0;

/// The files open above the viewer, in a row that scrolls sideways when they do not fit; the one on screen is kept in
/// view. A click shows a tab, a double-click zooms the viewer, the middle button or its ✕ closes it.
fn tab_strip(app: &mut App, ui: &mut Ui, id: ProjectId, area: Rect) {
    let t = ui.theme;
    let Some(p) = app.project(id) else { return };
    let tabs = p.viewer_tabs.clone();
    let active = p.active_tab;
    let names = crate::app::viewer_tabs::tab_names(&tabs);
    let dirty = app.viewer.is_dirty;
    let name_font = |pinned: bool, on: bool| {
        let f = t.font_w(12.0, if on { Weight::Semibold } else { Weight::Medium });
        if pinned {
            f
        } else {
            f.italic()
        }
    };
    let hash_font = t.mono(10.5);
    let folder_font = t.font(11.0);
    let close_w = t.s(18.0);
    let widths: Vec<f32> = tabs
        .iter()
        .zip(&names)
        .map(|(tab, (name, folder))| {
            let on = Some(tab.id) == active;
            let mut w = t.s(9.0) + t.s(16.0) + t.s(5.0) + ui.text_width(name, name_font(tab.pinned, on)).ceil();
            if let Some(hash) = tab.commit() {
                w += t.s(5.0) + ui.text_width(&format!("@ {}", &hash[..hash.len().min(7)]), hash_font).ceil();
            }
            if let Some(folder) = folder {
                w += t.s(5.0) + ui.text_width(folder, folder_font).ceil().min(t.s(110.0));
            }
            (w + t.s(4.0) + close_w + t.s(4.0)).clamp(t.s(TAB_LEAST), t.s(TAB_MOST))
        })
        .collect();
    let lefts: Vec<f32> = widths
        .iter()
        .scan(0.0, |x, w| {
            let at = *x;
            *x += w + t.s(TAB_GAP);
            Some(at)
        })
        .collect();
    let total = widths.iter().sum::<f32>() + t.s(TAB_GAP) * widths.len().saturating_sub(1) as f32;
    let most = (total - area.w).max(0.0);
    if let Some(delta) = ui.scroll_target(Id::new("viewer-tabs-scroll"), area) {
        app.viewer_strip.scroll += if delta.x.abs() > delta.y.abs() { delta.x } else { delta.y };
    }
    // Another tab on screen: the row scrolls to it.
    if active != app.viewer_strip.revealed {
        if let Some(i) = tabs.iter().position(|tab| Some(tab.id) == active) {
            app.viewer_strip.scroll = app.viewer_strip.scroll.min(lefts[i]).max(lefts[i] + widths[i] - area.w);
        }
        app.viewer_strip.revealed = active;
    }
    app.viewer_strip.scroll = app.viewer_strip.scroll.clamp(0.0, most);
    let offset = app.viewer_strip.scroll;

    enum Did {
        Show(u64),
        Close(u64),
        Menu(usize, Point),
    }
    let mut did: Option<Did> = None;
    ui.clipped(area, |ui| {
        for (i, tab) in tabs.iter().enumerate() {
            let r = Rect::new(area.x + lefts[i] - offset, area.y, widths[i], area.h);
            if r.right() < area.x || r.x > area.right() {
                continue;
            }
            let on = Some(tab.id) == active;
            let pill = r.inset_xy(0.0, t.s(6.0));
            let hit = ui.interact(Id::new("viewer-tab").with(tab.id), pill);
            let close_id = Id::new("viewer-tab-close").with(tab.id);
            let hovered = hit.hovered || ui.is_hovered(close_id);
            let fill = if on { t.selection } else if hovered { t.hover } else { Color::TRANSPARENT };
            if fill.a > 0.0 {
                ui.round(pill, t.radii.row, fill);
            }
            let cy = pill.center().y;
            components::file_icon(ui, Rect::new(pill.x + t.s(9.0), pill.y, t.s(16.0), pill.h), &tab.request.path, 12.0);
            // From the right: the ✕ (or, typed and not yet written, a dot), then the name and what goes with it.
            let close = Rect::new(pill.right() - t.s(4.0) - close_w, cy - close_w / 2.0, close_w, close_w);
            let unsaved = on && dirty;
            if hovered || on || unsaved {
                let c = ui.interact(close_id, close);
                if c.hovered {
                    ui.round(close, t.radii.tag, t.text.alpha(0.1));
                }
                if unsaved && !c.hovered {
                    let d = t.s(7.0);
                    ui.painter.fill_ellipse(close.center(), d / 2.0, d / 2.0, t.text2);
                    ui.tooltip(&c, &l("Not saved yet · saved when you pause, or with Ctrl+S", "尚未写入 · 停止输入片刻后自动保存，或按 Ctrl+S"));
                } else {
                    ui.icon(Icon::Dismiss, close.inset(t.s(4.5)), if c.hovered { t.text } else { t.text2 });
                    ui.tooltip(&c, &app.tip(l("Close", "关闭"), "view.closeFile"));
                }
                if c.clicked {
                    did = Some(Did::Close(tab.id));
                }
            }
            let mut x = pill.x + t.s(9.0) + t.s(16.0) + t.s(5.0);
            let end = close.x - t.s(4.0);
            let (name, folder) = &names[i];
            let font = name_font(tab.pinned, on);
            let w = ui.text_width(name, font).ceil().min((end - x).max(0.0));
            ui.label_with(Rect::new(x, pill.y, w + 1.0, pill.h), name, font, t.status(tab.request.kind), Align::Left, Overflow::Ellipsis);
            x += w + t.s(5.0);
            if let Some(hash) = tab.commit() {
                let text = format!("@ {}", &hash[..hash.len().min(7)]);
                let w = ui.text_width(&text, hash_font).ceil().min((end - x).max(0.0));
                if w > t.s(12.0) {
                    ui.label_with(Rect::new(x, pill.y, w + 1.0, pill.h), &text, hash_font, t.text2, Align::Left, Overflow::Clip);
                    x += w + t.s(5.0);
                }
            }
            if let Some(folder) = folder {
                let w = ui.text_width(folder, folder_font).ceil().min((end - x).max(0.0));
                if w > t.s(12.0) {
                    ui.label_with(Rect::new(x, pill.y, w + 1.0, pill.h), folder, folder_font, t.text3, Align::Left, Overflow::EllipsisMiddle);
                }
            }
            let mut tip = match &tab.request.old_path {
                Some(old) if *old != tab.request.path => format!("{old} → {}", tab.request.path),
                _ => tab.request.path.clone(),
            };
            match &tab.request.source {
                Source::Revision { hash } => {
                    let short = &hash[..hash.len().min(7)];
                    tip = format!("{tip}\n{}", lf!("As commit {short} has it · read-only", "提交 {short} 里的版本 · 只读"));
                }
                Source::Commit { hash, .. } => {
                    let short = &hash[..hash.len().min(7)];
                    tip = format!("{tip}\n{}", lf!("Its change in commit {short}", "提交 {short} 里的改动"));
                }
                _ => {}
            }
            if !tab.pinned {
                tip = format!(
                    "{tip}\n{}",
                    l("Preview · right-click to keep this file open", "预览 · 右键可固定此文件")
                );
            }
            // The time taken to load the file on screen, as the file name's tooltip has it with no tabs.
            let ms = app.viewer.load_milliseconds;
            if on && ms > 0.0 {
                let ms = format!("{ms:.0}");
                tip = format!("{tip}\n{}", lf!("Loaded in {ms} ms", "加载用时 {ms} ms"));
            }
            tip.push_str(&format!("\n{}", zoom_tip()));
            viewer_title(app, ui, &hit);
            ui.tooltip(&hit, &tip);
            if did.is_none() {
                if hit.middle {
                    did = Some(Did::Close(tab.id));
                } else if hit.clicked && !on {
                    did = Some(Did::Show(tab.id));
                } else if hit.secondary {
                    did = Some(Did::Menu(i, ui.mouse()));
                }
            }
        }
    });

    // Tabs cut off at an end fade out there, so the row reads as one that scrolls.
    let fade = t.s(16.0);
    for k in 0..6 {
        let a = 1.0 - k as f32 / 6.0;
        let w = fade / 6.0;
        if offset > 0.5 {
            ui.fill(Rect::new(area.x + k as f32 * w, area.y + 1.0, w.ceil(), area.h - 2.0), t.window.alpha(a));
        }
        if offset < most - 0.5 {
            ui.fill(Rect::new(area.right() - (k + 1) as f32 * w, area.y + 1.0, w.ceil(), area.h - 2.0), t.window.alpha(a));
        }
    }

    match did {
        Some(Did::Show(tab)) => app.activate_viewer_tab(id, tab),
        Some(Did::Close(tab)) => app.close_viewer_tab(id, tab),
        Some(Did::Menu(i, at)) => {
            let items = tab_menu(app, id, &tabs, i);
            app.open_menu(at, items);
        }
        None => {}
    }
}

/// A tab's right-click.
fn tab_menu(app: &App, id: ProjectId, tabs: &[crate::app::viewer_tabs::ViewerTab], index: usize) -> Vec<crate::app::MenuItem> {
    let tab = &tabs[index];
    let key = tab.id;
    let mut items = vec![
        MenuItem::new(l("Close", "关闭"), move |app| app.close_viewer_tab(id, key)).shortcut(app.shortcut_label("view.closeFile")),
        MenuItem::new(l("Close Others", "关闭其他标签页"), move |app| app.close_other_viewer_tabs(id, key)).disabled(tabs.len() < 2),
        MenuItem::new(l("Close Tabs to the Right", "关闭右侧标签页"), move |app| app.close_viewer_tabs_to_the_right(id, key)).disabled(index + 1 == tabs.len()),
        MenuItem::new(l("Close All", "关闭所有标签页"), move |app| app.close_all_viewer_tabs(id)),
        MenuItem::separator(),
    ];
    if tab.pinned {
        items.push(MenuItem::new(l("Make Preview", "取消固定"), move |app| app.unpin_viewer_tab(id, key)));
    } else {
        items.push(MenuItem::new(l("Keep Open", "固定"), move |app| app.pin_viewer_tab(id, key)));
    }
    items.push(MenuItem::separator());
    let path = tab.request.path.clone();
    items.push(MenuItem::new(l("Copy Path", "复制路径"), move |app| app.copy_text(path)));
    let path = tab.request.path.clone();
    items.push(MenuItem::new(l("Select in File Tree", "在文件树中定位"), move |app| app.reveal_viewer_tab_in_tree(id, &path)));
    items
}

// MARK: - Bars

/// Over a file git is merging: how many conflicts are left, which version the left side shows, and Mark as Resolved.
fn conflict_bar(app: &mut App, ui: &mut Ui, id: ProjectId, path: &str, rect: Rect) {
    let t = ui.theme;
    let count = app.viewer.conflict_count;
    let tint = if count > 0 { t.warning } else { t.added };
    ui.fill(rect, tint.alpha(0.1));
    ui.hline(rect.x, rect.bottom() - 1.0, rect.w, t.hairline);
    let cy = rect.center().y;
    let mut x = rect.x + t.s(12.0);
    let icon = t.s(13.0);
    ui.icon(if count > 0 { Icon::Warning } else { Icon::CheckmarkCircle }, Rect::new(x, cy - icon / 2.0, icon, icon), tint);
    x += icon + t.s(10.0);
    let title = match count {
        0 => l("No conflicts left", "冲突已全部处理"),
        1 => l("1 conflict", "1 处冲突"),
        n => lf!("{n} conflicts", "{n} 处冲突"),
    };
    let font = t.font_w(12.0, Weight::Semibold);
    let w = ui.text_width(&title, font).ceil();
    ui.label_with(Rect::new(x, rect.y, w + 1.0, rect.h), &title, font, t.text, Align::Left, Overflow::Clip);
    x += w + t.s(10.0);
    let left = l("Left:", "左侧：");
    let w = ui.text_width(&left, t.font(11.5)).ceil();
    ui.label_with(Rect::new(x, rect.y, w + 1.0, rect.h), &left, t.font(11.5), t.text3, Align::Left, Overflow::Clip);
    x += w + t.s(6.0);

    // A segmented control: which version the left side shows.
    let current = app.project(id).map(|p| p.conflict_base).unwrap_or(ConflictBase::Head);
    let seg_font = t.font_w(11.0, Weight::Medium);
    let widths: Vec<f32> = ConflictBase::ALL.iter().map(|b| ui.text_width(&b.title(), seg_font).ceil() + t.s(16.0)).collect();
    let total: f32 = widths.iter().sum();
    let seg = Rect::new(x, cy - t.s(11.0), total + t.s(4.0), t.s(22.0));
    ui.round(seg, t.radii.row, t.text.alpha(0.08));
    let mut sx = seg.x + t.s(2.0);
    let mut picked = None;
    for (i, base) in ConflictBase::ALL.iter().enumerate() {
        let r = Rect::new(sx, seg.y + t.s(2.0), widths[i], seg.h - t.s(4.0));
        let hit = ui.interact(Id::new("conflict-base").with(i), r);
        if *base == current {
            ui.round(r, t.radii.control, t.elevated);
        } else if hit.hovered {
            ui.round(r, t.radii.control, t.hover);
        }
        ui.label_with(r, &base.title(), seg_font, if *base == current { t.text } else { t.text2 }, Align::Center, Overflow::Clip);
        ui.tooltip(&hit, &l("What the left side shows: HEAD’s version, the common ancestor, or the incoming one", "左侧显示的版本：HEAD 的、共同祖先的，或传入的"));
        if hit.clicked {
            picked = Some(*base);
        }
        sx += widths[i];
    }
    if let Some(base) = picked {
        if let Some(p) = app.project_mut(id) {
            p.conflict_base = base;
        }
        app.sync_viewer();
    }

    let label = l("Mark as Resolved", "标记为已解决");
    let font = t.font_w(11.5, Weight::Semibold);
    let w = ui.text_width(&label, font).ceil() + t.s(20.0);
    let b = Rect::new(rect.right() - t.s(12.0) - w, cy - t.s(12.0), w, t.s(24.0));
    let r = ui.interact(Id::new("mark-resolved"), b);
    let (fill, color) = if count == 0 { (t.accent, t.on_accent) } else { (t.text.alpha(0.1), t.text) };
    ui.round(b, t.radii.row, if r.hovered { t.hover.over(fill) } else { fill });
    ui.label_with(b, &label, font, color, Align::Center, Overflow::Clip);
    if r.clicked {
        app.mark_resolved(path.to_string(), id);
    }
}

fn find_bar(app: &mut App, ui: &mut Ui, platform: &mut dyn Platform, rect: Rect) {
    let t = ui.theme;
    ui.fill(rect, t.panel);
    ui.hline(rect.x, rect.bottom() - 1.0, rect.w, t.hairline);
    if std::mem::take(&mut app.viewer.find_focus_request) {
        ui.focus(ids::find_field());
    }
    let cy = rect.center().y;
    let size = Size::new(t.s(26.0), t.s(24.0));
    let mut right = rect.right() - t.s(12.0);
    let mut next = || {
        right -= size.w;
        let r = Rect::new(right, cy - size.h / 2.0, size.w, size.h);
        right -= t.s(2.0);
        r
    };
    let close = next();
    let down = next();
    let up = next();
    if icon_button(ui, Id::new("find-close"), close, Icon::Dismiss, &l("Close (Esc)", "关闭 (Esc)"), true, false).clicked {
        app.viewer.hide_find();
    }
    if icon_button(ui, Id::new("find-next"), down, Icon::ArrowDown, &app.tip(l("Next", "下一个"), "nav.findNext"), true, false).clicked {
        app.viewer.step_find(1);
    }
    if icon_button(ui, Id::new("find-prev"), up, Icon::ArrowUp, &app.tip(l("Previous", "上一个"), "nav.findPrevious"), true, false).clicked {
        app.viewer.step_find(-1);
    }

    let count_text = if app.viewer.find_field.text.is_empty() {
        String::new()
    } else if app.viewer.find_count == 0 {
        l("No results", "无结果")
    } else {
        format!("{}/{}", app.viewer.find_index, app.viewer.find_count)
    };
    let font = t.font(11.0);
    let cw = ui.text_width(&count_text, font).ceil();
    let count_rect = Rect::new(up.x - t.s(8.0) - cw, rect.y, cw + 1.0, rect.h);
    ui.label_with(count_rect, &count_text, font, if app.viewer.find_count == 0 { t.removed } else { t.text3 }, Align::Left, Overflow::Clip);

    let icon = t.s(13.0);
    let x = rect.x + t.s(12.0);
    ui.icon(Icon::Search, Rect::new(x, cy - icon / 2.0, icon, icon), t.text3);
    let field = Rect::new(x + icon + t.s(8.0), cy - t.s(11.0), (count_rect.x - t.s(8.0) - x - icon - t.s(8.0)).max(t.s(40.0)), t.s(22.0));
    let id = ids::find_field();
    // Up and Down step through the matches; Enter goes on, Shift+Enter back.
    if ui.has_focus(id) {
        if let Some((key, mods)) = ui.key() {
            match key {
                Key::Down | Key::Up if mods.none() => {
                    ui.consume();
                    app.viewer.step_find(if key == Key::Down { 1 } else { -1 });
                }
                Key::Enter if mods.none() || mods == crate::input::Modifiers::SHIFT => {
                    ui.consume();
                    app.viewer.step_find(if mods.shift { -1 } else { 1 });
                }
                _ => {}
            }
        }
    }
    let outcome = components::field_input(ui, platform, id, &mut app.viewer.find_field);
    let focused = ui.has_focus(id);
    let r = ui.interact(id, field);
    if r.hovered {
        ui.set_cursor(crate::paint::CursorIcon::Text);
    }
    app.viewer.find_field.draw_text(ui, id, field, &l("Find in file", "在文件中查找"), t.font(13.0), focused, &r);
    match outcome {
        FieldOutcome::Changed => app.viewer.run_find(true),
        FieldOutcome::Cancel => app.viewer.hide_find(),
        _ => {}
    }
}

/// Revision labels above each pane.
fn pane_titles(ui: &mut Ui, rect: Rect, left: &str, right: &str, unified: bool, half: f32) {
    let t = ui.theme;
    ui.fill(rect, t.window);
    ui.hline(rect.x, rect.bottom() - 1.0, rect.w, t.hairline.alpha(0.6));
    let font = t.font_w(10.5, Weight::Medium);
    let pad = t.s(12.0);
    if unified {
        ui.label(rect.inset_xy(pad, 0.0), &format!("{left} → {right}"), font, t.text3);
    } else {
        let right_w = rect.w - half - 44.0 - 12.0;
        ui.label(Rect::new(rect.x + pad, rect.y, (half - pad * 2.0).max(0.0), rect.h), left, font, t.text3);
        ui.label(Rect::new(rect.x + half + 44.0 + pad, rect.y, (right_w - pad * 2.0).max(0.0), rect.h), right, font, t.text3);
    }
}

// MARK: - Overlays

fn note_capsule(ui: &mut Ui, area: Rect, note: &str) {
    let t = ui.theme;
    let font = t.font_w(11.5, Weight::Medium);
    let w = ui.text_width(note, font).ceil().min(area.w - t.s(40.0)) + t.s(24.0);
    let h = t.s(24.0);
    let r = Rect::new(area.center().x - w / 2.0, area.y + t.s(10.0), w, h).snapped(ui.painter.scale());
    ui.painter.shadow(r, radii::pill(h), t.s(6.0), t.shadow);
    ui.round(r, radii::pill(h), t.elevated);
    ui.label_with(r.inset_xy(t.s(12.0), 0.0), note, font, t.text2, Align::Center, Overflow::Ellipsis);
}

/// The commit of the line under the pointer in the Annotate column: what it was, who made it and when. Placed under
/// the line, beside the column; it never takes the pointer.
fn annotation_card(ui: &mut Ui, area: Rect, entry: &crate::core::annotations::AnnotationEntry, anchor: Point, line_h: f32) {
    let t = ui.theme;
    let width = t.s(360.0).min((area.w - 24.0).max(200.0));
    let pad = Size::new(t.s(11.0), t.s(9.0));
    let mut style = TextStyle::new(t.font_w(12.5, Weight::Semibold));
    style.max_width = Some(width - pad.w * 2.0);
    style.overflow = Overflow::Wrap;
    let summary = if entry.summary.is_empty() { entry.hash.chars().take(7).collect() } else { entry.summary.clone() };
    let title = ui.text_layout(&summary, style);
    let title_h = title.size().h.min((t.font(12.5).size * 1.35 * 3.0).ceil());
    let height = pad.h * 2.0 + title_h + t.s(5.0) + t.s(15.0) + t.s(5.0) + t.s(15.0);
    let x = (anchor.x + 4.0).max(area.x + 8.0).min((area.right() - width - 8.0).max(area.x + 8.0));
    let below = anchor.y + line_h + 4.0;
    let y = if below + height > area.bottom() { (anchor.y - height - 4.0).max(area.y + 4.0) } else { below };
    let card = Rect::new(x, y, width, height).snapped(ui.painter.scale());
    ui.with_layer(crate::ui::layer::POPUP, |ui| {
        ui.painter.shadow(card, t.radii.menu, t.s(10.0), t.shadow);
        ui.round(card, t.radii.menu, t.elevated);
        ui.painter.stroke_round_rect(card.inset(0.5), t.radii.menu, 1.0, t.hairline);
        let mut cy = card.y + pad.h;
        ui.clipped(Rect::new(card.x, cy, card.w, title_h), |ui| {
            ui.draw_layout(&title, Rect::new(card.x + pad.w, cy, title.size().w, title.size().h), t.text, Align::Left);
        });
        cy += title_h + t.s(5.0);
        let info = format!("{} · {} ({})", entry.author, date_time_text(entry.date), relative_text(entry.date));
        ui.label(Rect::new(card.x + pad.w, cy, card.w - pad.w * 2.0, t.s(15.0)), &info, t.font(11.0), t.text2);
        cy += t.s(15.0) + t.s(5.0);
        let hash: String = entry.hash.chars().take(7).collect();
        let hf = t.mono(10.5);
        let hw = ui.text_width(&hash, hf).ceil();
        ui.label_with(Rect::new(card.x + pad.w, cy, hw + 1.0, t.s(15.0)), &hash, hf, t.accent, Align::Left, Overflow::Clip);
        ui.label(
            Rect::new(card.x + pad.w + hw + t.s(6.0), cy, card.w - pad.w * 2.0 - hw - t.s(6.0), t.s(15.0)),
            &l("Click to show this commit", "点击查看这个提交"),
            t.font(10.5),
            t.text3,
        );
    });
}

/// Shown when nothing is open: the shortcuts worth knowing, as in an empty editor of the IDE.
fn empty_state(app: &mut App, ui: &mut Ui, id: Option<ProjectId>, area: Rect) {
    let t = ui.theme;
    let r = ui.interact(ids::canvas(), area);
    if r.pressed {
        ui.focus(ids::canvas());
    }
    // The keys as they are now, the user's own included (#74); one with none is left out.
    let keys = |id: &str| app.shortcut_label(id);
    let both = |a: String, b: String| if a.is_empty() || b.is_empty() { String::new() } else { format!("{a} / {b}") };
    let hints: Vec<(String, String)> = [
        (l("Search Everywhere", "随处搜索"), keys("nav.everywhere")),
        (l("Go to File", "查找文件"), keys("nav.file")),
        (l("Find in Files", "在文件中查找"), keys("nav.findInPath")),
        (l("Recent Files", "最近的文件"), keys("nav.recent")),
        (l("Next / Previous Difference", "下一处 / 上一处差异"), both(keys("nav.nextDiff"), keys("nav.prevDiff"))),
        (l("Commit Graph", "提交树"), keys("view.log")),
    ]
    .into_iter()
    .filter(|(_, k)| !k.is_empty())
    .collect();
    let clean = id.and_then(|id| app.project(id)).is_some_and(|p| p.has_loaded && p.changes().is_empty() && p.tab == ProjectTab::Changes);
    let font = t.font(13.0);
    let row_h = t.s(28.0);
    let label_w = hints.iter().map(|(a, _)| ui.text_width(a, font).ceil()).fold(0.0, f32::max);
    let caps_w = hints.iter().map(|(_, b)| components::key_caps_width(ui, b, 12.0)).fold(0.0, f32::max);
    let grid_w = label_w + t.s(18.0) + caps_w;
    let grid_h = row_h * hints.len() as f32;
    let head_h = if clean { t.s(34.0) + t.s(8.0) + t.s(22.0) + t.s(22.0) } else { 0.0 };
    let top = area.y + ((area.h - grid_h - head_h) / 2.0).max(t.s(20.0));
    let mut y = top;
    if clean {
        let s = t.s(34.0);
        ui.icon(Icon::CheckmarkCircle, Rect::new(area.center().x - s / 2.0, y, s, s), t.added.alpha(0.85));
        y += s + t.s(8.0);
        ui.label_with(Rect::new(area.x, y, area.w, t.s(22.0)), &l("Working tree clean", "工作区很干净"), t.font_w(15.0, Weight::Medium), t.text2, Align::Center, Overflow::Ellipsis);
        y += t.s(22.0) + t.s(22.0);
    }
    let x = area.center().x - grid_w / 2.0;
    for (label, caps) in hints {
        ui.label_with(Rect::new(x, y, label_w + 1.0, row_h), &label, font, t.text2, Align::Left, Overflow::Clip);
        components::key_caps(ui, x + label_w + t.s(18.0), y + row_h / 2.0, &caps, 12.0);
        y += row_h;
    }
    if r.hovered && matches!(ui.event, Some(Event::MouseMove(_))) {
        ui.set_cursor(crate::paint::CursorIcon::Arrow);
    }
}

/// Before and after for image files.
fn image_diff(app: &mut App, vs: &mut ViewState, ui: &mut Ui, area: Rect) {
    let t = ui.theme;
    let Some(doc) = app.viewer.document() else { return };
    let Content::Image { old, new } = &doc.content else { return };
    let key = (old.as_ref().map_or(0, |v| v.as_ptr() as usize), new.as_ref().map_or(0, |v| v.as_ptr() as usize));
    let cache = &mut vs.images;
    if cache.key != key {
        cache.key = key;
        cache.old = old.as_ref().map(|b| ImageSource::new(Arc::new(b.clone())));
        cache.new = new.as_ref().map(|b| ImageSource::new(Arc::new(b.clone())));
    }
    let left = if doc.left_title.is_empty() { l("Before", "之前") } else { doc.left_title.clone() };
    let right = if doc.right_title.is_empty() { l("Current", "当前") } else { doc.right_title.clone() };
    let panes: Vec<(ImageSource, String, Color)> = [(cache.old.clone(), left, t.removed), (cache.new.clone(), right, t.added)]
        .into_iter()
        .filter_map(|(s, title, tint)| s.map(|s| (s, title, tint)))
        .collect();
    if panes.is_empty() {
        return;
    }
    let inner = area.inset(t.s(20.0));
    let gap = t.s(16.0);
    let w = (inner.w - gap * (panes.len() as f32 - 1.0)) / panes.len() as f32;
    for (i, (source, title, tint)) in panes.into_iter().enumerate() {
        let pane = Rect::new(inner.x + i as f32 * (w + gap), inner.y, w, inner.h);
        image_pane(ui, pane, &source, &title, tint);
    }
}

fn image_pane(ui: &mut Ui, rect: Rect, source: &ImageSource, title: &str, tint: Color) {
    let t = ui.theme;
    let caption_h = t.s(26.0);
    let frame = Rect::new(rect.x, rect.y, rect.w, rect.h - caption_h);
    let pixels = ui.backend.image_size(source);
    // The transparency grid behind it.
    ui.clipped(frame, |ui| {
        ui.fill(frame, t.panel);
        let cell = 10.0;
        let mut yy = frame.y;
        let mut row = 0;
        while yy < frame.bottom() {
            let mut xx = frame.x + if row % 2 == 0 { 0.0 } else { cell };
            while xx < frame.right() {
                ui.fill(Rect::new(xx, yy, cell, cell), t.hover);
                xx += cell * 2.0;
            }
            yy += cell;
            row += 1;
        }
    });
    match pixels {
        Some(px) if px.w > 0.0 && px.h > 0.0 => {
            // Fit the pane, but never magnify beyond 4x: icons stay inspectable, nothing turns to mush.
            let dip = 1.0 / ui.painter.scale();
            let fit = ((frame.w - 24.0) / (px.w * dip)).min((frame.h - 24.0) / (px.h * dip));
            let scale = fit.clamp(0.01, 4.0);
            let size = Size::new(px.w * dip * scale, px.h * dip * scale);
            ui.painter.image(source, frame.centered(size).snapped(ui.painter.scale()));
            let pct = format!("{}%", (scale * 100.0).round() as i32);
            let font = t.font_w(10.5, Weight::Medium);
            let pw = ui.text_width(&pct, font).ceil() + t.s(12.0);
            let badge = Rect::new(frame.right() - t.s(8.0) - pw, frame.bottom() - t.s(8.0) - t.s(18.0), pw, t.s(18.0));
            ui.round(badge, radii::pill(badge.h), t.elevated.alpha(0.9));
            ui.label_with(badge, &pct, font, t.text2, Align::Center, Overflow::Clip);
        }
        _ => {
            ui.label_with(frame, &l("Cannot preview this image", "无法预览该图片"), t.font(12.0), t.text3, Align::Center, Overflow::Ellipsis);
        }
    }
    ui.painter.stroke_round_rect(frame.inset(0.5), t.radii.preview, 1.0, tint.alpha(0.5));
    let mut caption = vec![title.to_string()];
    if let Some(px) = pixels {
        caption.push(format!("{} × {}", px.w as i64, px.h as i64));
    }
    caption.push(byte_size(source.bytes.len()));
    let text = caption.join("   ");
    let cap = Rect::new(rect.x, frame.bottom() + t.s(6.0), rect.w, caption_h - t.s(6.0));
    let runs = vec![crate::paint::ColorRun { range: 0..title.len() as u32, color: tint }];
    let mut style = TextStyle::new(t.font(11.5));
    style.max_width = Some(cap.w);
    style.overflow = Overflow::Ellipsis;
    let layout = ui.layout(crate::paint::TextRequest { text: Arc::from(text.as_str()), style, runs, bold_ranges: std::iter::once(0..title.len() as u32).collect() });
    ui.draw_layout(&layout, cap, t.text2, Align::Center);
}

fn byte_size(n: usize) -> String {
    let n = n as f64;
    if n < 1000.0 {
        format!("{n:.0} bytes")
    } else if n < 1_000_000.0 {
        format!("{:.1} KB", n / 1000.0)
    } else {
        format!("{:.1} MB", n / 1_000_000.0)
    }
}
