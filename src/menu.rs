//! CPUI's menus share command bindings, translations and actions with Find Action.
use crate::draw::color;
use cpui::{Shortcut, Theme, Ui};
use difflens_ui::{
    app::{
        App, Popup,
        commands::{self, Command, Group},
        dialog::{DialogRequest, DialogStyle},
        launch,
    },
    core::lang::l,
    icons::Icon,
    input::{Event, Key, Modifiers},
    layout::Region,
    platform::Program,
};

// Adjacent commands stay in the same order as Find Action.
fn submenu(id: &str) -> Option<(&'static str, &'static str)> {
    Some(match id {
        id if id.starts_with("git.flow.") => ("Git Flow", "Git Flow"),
        id if id.starts_with("view.layout.") => ("Layout", "布局"),
        "view.fold" | "view.foldBlock" | "view.unfoldBlock" | "view.foldAll" | "view.unfoldAll" => {
            ("Folding", "代码折叠")
        }
        "view.fontUp" | "view.fontDown" | "view.uiFontUp" | "view.uiFontDown" => {
            ("Font Size", "字号")
        }
        "git.annotate"
        | "git.history"
        | "git.historySelection"
        | "git.compare"
        | "git.endCompare" => ("History and Comparison", "历史与比较"),
        "git.rollback" | "git.rollbackHunk" | "git.delete" | "git.undo" => {
            ("Rollback and Undo", "回滚与撤销")
        }
        "term.paneLeft" | "term.paneRight" | "term.paneUp" | "term.paneDown" | "term.nextPane"
        | "term.prevPane" => ("Move Between Panes", "切换分屏"),
        _ => return None,
    })
}

fn disabled(app: &App, c: &Command) -> bool {
    app.popup == Some(Popup::Dialog)
        || !commands::ready(app, c.id)
        || match c.id {
            "file.exportHTML" | "file.exportPDF" | "view.markdown" | "nav.outline" => {
                app.viewer.markdown_mode.is_none()
            }
            "term.nextTab" | "term.prevTab" => {
                !app.terminal_has_focus() || app.terminal_tabs().len() < 2
            }
            "term.clear" => app.shown_terminal().is_none(),
            "git.undoCommit" => !app.can_undo_commit(),
            "file.save" => !app.viewer.can_edit(),
            "git.stagingArea" => false,
            _ => {
                c.group == Group::Git
                    && app.current_project().is_none()
                    && app.selected_group.is_none()
            }
        }
}

fn title(c: &Command) -> &str {
    if let Some((en, zh)) = submenu(c.id) {
        c.title
            .strip_prefix(en)
            .and_then(|t| t.strip_prefix(": "))
            .or_else(|| c.title.strip_prefix(zh).and_then(|t| t.strip_prefix('：')))
            .unwrap_or(&c.title)
    } else {
        &c.title
    }
}

fn item(ui: &mut Ui<'_>, app: &App, c: &Command, chosen: &mut Option<&'static str>) {
    let disabled = disabled(app, c);
    let title = title(c);
    let caption;
    let title = if c.id == "nav.everywhere" {
        caption = format!("{title}    {}", c.shortcut_label());
        &caption
    } else {
        title
    };
    let mut row = ui.menu_item(title).disabled(disabled);
    if let Some(s) = c
        .shortcut
        .or_else(|| c.label.as_deref().and_then(commands::Shortcut::parse))
        .and_then(binding)
    {
        row = row.shortcut(s);
    }
    let on = checked(app, c);
    if row.checked(on).clicked() {
        *chosen = Some(c.id)
    }
}

fn checked(app: &App, c: &Command) -> bool {
    match c.id {
        "view.menuBar" => app.settings.menu_bar_visible,
        "view.files" => app.panel_active(Region::Sidebar),
        "view.changes" => app.panel_active(Region::List),
        "view.viewer" => app.panel_active(Region::Viewer),
        "view.log" => app.panel_active(Region::Graph),
        "view.fold" => app.settings.fold_unchanged,
        "view.wrap" => app.settings.wrap_lines,
        "view.flat" => app.settings.flat_list,
        "term.maximize" => app.terminals.maximized,
        id if id.starts_with("view.layout.") => {
            id.strip_prefix("view.layout.") == app.current_preset().map(|preset| preset.key())
        }
        "view.unified" => app.viewer.unified,
        "view.whitespace" => app.settings.ignore_whitespace,
        "git.stagingArea" => app.settings.use_staging_area,
        "view.terminal" => app.panel_active(Region::Terminal),
        "view.ignoredFiles" => app.settings.show_ignored_files,
        _ => false,
    }
}

// At minimum window width, keep the seven menu titles clear of all three selectors.
fn menu_font(width: f32, requested: f32) -> f32 {
    requested.min(((width - 700.) / 36. + 10.5).clamp(10.5, 18.))
}

// CPUI centers single-line menu text on its cap height, then snaps the
// baseline to physical pixels. Mirror that for the adjacent custom controls.
pub fn title_row(ui: &Ui<'_>, height: f32, requested: f32) -> difflens_ui::platform::TitleRow {
    let size = menu_font(ui.window_size().0, requested);
    let menu = Theme::light().compact().with_font_size(size);
    let metrics = ui.font_system().metrics(cpui::Font::ui(size));
    let caps = if metrics.cap_height > 0.0 {
        metrics.cap_height
    } else {
        metrics.ascent - metrics.descent
    };
    // The menu bar includes a one-pixel rule below its padded row.
    let center_y = (height - 1.0) * 0.5;
    let scale = ui.scale_factor();
    difflens_ui::platform::TitleRow {
        height: menu.control_height_sm,
        center_y,
        font_size: size,
        baseline: ((center_y + caps * 0.5) * scale).round() / scale,
    }
}

pub fn reserve(width: f32, requested: f32) -> f32 {
    let font = menu_font(width, requested);
    if difflens_ui::core::lang::is_chinese() {
        140. + 14. * font
    } else {
        148. + 19. * font
    }
}

fn binding(key: commands::Shortcut) -> Option<Shortcut> {
    // Map the key separately so punctuation such as '-' is not parsed as a separator.
    let mut s = match key.key {
        Key::Char(c) => Shortcut::new(c),
        Key::Left => Shortcut::new(cpui::Key::Left),
        Key::Right => Shortcut::new(cpui::Key::Right),
        Key::Up => Shortcut::new(cpui::Key::Up),
        Key::Down => Shortcut::new(cpui::Key::Down),
        Key::PageUp => Shortcut::new(cpui::Key::PageUp),
        Key::PageDown => Shortcut::new(cpui::Key::PageDown),
        k => Shortcut::parse(&commands::key_name(k))?,
    };
    s.mods = cpui::Mods {
        cmd: cfg!(target_os = "macos") && key.mods.ctrl,
        ctrl: key.mods.mac_control || (!cfg!(target_os = "macos") && key.mods.ctrl),
        shift: key.mods.shift,
        alt: key.mods.alt,
    };
    Some(s)
}

#[derive(Default)]
pub struct State {
    #[cfg(target_os = "macos")]
    items: Vec<native::Item>,
    fullscreen: bool,
    git_open: bool,
}

impl State {
    fn toggle_fullscreen(&mut self, ui: &mut Ui<'_>) {
        self.fullscreen = !self.fullscreen;
        ui.set_fullscreen(self.fullscreen);
    }

    pub fn window_key(&mut self, ui: &mut Ui<'_>, app: &App, event: &Event) -> bool {
        if !cfg!(target_os = "macos")
            || (app.popup == Some(Popup::Keymap) && app.keymap_recording.is_some())
        {
            return false;
        }
        let Event::Key {
            key: Key::Char(key),
            mods,
            ..
        } = event
        else {
            return false;
        };
        if !mods.ctrl || mods.alt || mods.shift {
            return false;
        }
        match (*key, mods.mac_control) {
            ('m', false) => ui.minimize_window(),
            ('f', true) => self.toggle_fullscreen(ui),
            ('w', false) if !app.terminal_has_focus() && app.popup != Some(Popup::Dialog) => {
                ui.request_close()
            }
            _ => return false,
        }
        true
    }

    fn window_menu(&mut self, ui: &mut Ui<'_>, app: &mut App) -> bool {
        ui.menu(l("Window", "窗口"))
            .children(|ui| {
                let mut minimize = ui.menu_item(l("Minimize", "最小化"));
                if cfg!(target_os = "macos") {
                    minimize = minimize.shortcut(Shortcut::command('m'));
                }
                if minimize.clicked() {
                    ui.minimize_window();
                }
                if ui.menu_item(l("Zoom", "缩放")).clicked() {
                    ui.set_window_maximized(!ui.window_maximized());
                }
                let mut full = ui.menu_item(if self.fullscreen {
                    l("Exit Full Screen", "退出全屏")
                } else {
                    l("Enter Full Screen", "进入全屏")
                });
                if cfg!(target_os = "macos") {
                    full = full.shortcut(Shortcut::command('f').ctrl());
                }
                if full.clicked() {
                    self.toggle_fullscreen(ui);
                }
                ui.menu_separator();
                if ui.menu_item(l("Main Window", "主窗口")).clicked() {
                    main_window(ui, app);
                }
                let pane = app.terminal_has_focus();
                let mut close = ui
                    .menu_item(if pane {
                        l("Close Terminal Pane or Tab", "关闭终端分屏或标签")
                    } else {
                        l("Close Window", "关闭窗口")
                    })
                    .disabled(app.popup == Some(Popup::Dialog));
                if cfg!(target_os = "macos") {
                    close = close.shortcut(Shortcut::command('w'));
                }
                if close.clicked() {
                    if pane {
                        app.close_terminal();
                    } else {
                        ui.request_close();
                    }
                }
            })
            .is_some()
    }

    pub fn bar(&mut self, ui: &mut Ui<'_>, app: &mut App) -> (bool, Option<Event>) {
        #[cfg(target_os = "macos")]
        if let Some(fullscreen) = crate::macos::fullscreen() {
            self.fullscreen = fullscreen;
        }
        let t = app.theme(ui.theme().is_dark());
        let mut theme = if t.dark {
            Theme::dark()
        } else {
            Theme::light()
        }
        .compact()
        .with_font_size(menu_font(ui.window_size().0, app.settings.ui_font_size));
        theme.background = color(t.workspace_background());
        theme.foreground = color(t.text);
        theme.surface = color(t.elevated);
        theme.border = theme.background;
        theme.muted = color(t.chip.over(t.sidebar));
        theme.muted_foreground = color(t.text2);
        theme.accent = color(t.accent);
        theme.accent_hover = color(t.hover.over(t.accent));
        theme.accent_active = color(t.pressed.over(t.accent));
        theme.accent_foreground = color(t.on_accent);
        theme.selection = color(t.selection);
        theme.ring = color(t.accent);
        theme.motion = 0.;
        let mut edit = None;
        let mut git_open = false;
        let mut about = false;
        let mut chosen = None;
        let mut open = false;
        ui.with_theme(theme, |ui| {
            ui.menu_bar().children(|ui| {
                for group in Group::ALL {
                    let result = ui.menu(group.title()).children(|ui| {
                        if group == Group::Git {
                            git_open = true;
                            if !self.git_open {
                                app.refresh_flow_menu();
                            }
                        }
                        let commands: Vec<_> = commands::commands(app)
                            .into_iter()
                            .filter(|c| {
                                c.group == group
                                    && !matches!(
                                        c.id,
                                        "nav.find" | "nav.findNext" | "nav.findPrevious"
                                    )
                            })
                            .collect();
                        for block in commands.chunk_by(|a, b| submenu(a.id) == submenu(b.id)) {
                            if let Some((en, zh)) = submenu(block[0].id) {
                                if block[0].separator_before {
                                    ui.menu_separator();
                                }
                                ui.submenu(l(en, zh)).children(|ui| {
                                    for (index, c) in block.iter().enumerate() {
                                        if index > 0 && c.separator_before {
                                            ui.menu_separator();
                                        }
                                        item(ui, app, c, &mut chosen);
                                    }
                                });
                            } else {
                                for c in block {
                                    if c.separator_before {
                                        ui.menu_separator();
                                    }
                                    item(ui, app, c, &mut chosen);
                                }
                            }
                        }
                        if group == Group::Navigate {
                            ui.menu_item(l("Check for Updates…", "检查更新…"))
                                .disabled(true)
                                .clicked();
                        }
                        if group == Group::File {
                            ui.menu_separator();
                            about = ui
                                .menu_item(l("About DiffLens", "关于 DiffLens"))
                                .disabled(app.popup == Some(Popup::Dialog))
                                .clicked();
                        }
                    });
                    open |= result.is_some();
                    if group == Group::File {
                        open |= ui
                            .menu(l("Edit", "编辑"))
                            .children(|ui| {
                                for (name, key, shift) in [
                                    (l("Undo", "撤销"), 'z', false),
                                    (l("Redo", "重做"), 'z', true),
                                    (l("Cut", "剪切"), 'x', false),
                                    (l("Copy", "复制"), 'c', false),
                                    (l("Paste", "粘贴"), 'v', false),
                                    (l("Select All", "全选"), 'a', false),
                                ] {
                                    if key == 'x' {
                                        ui.menu_separator();
                                    }
                                    let shortcut = Shortcut::command(key);
                                    if ui
                                        .menu_item(name)
                                        .shortcut(if shift { shortcut.shift() } else { shortcut })
                                        .clicked()
                                    {
                                        edit = Some(Event::Key {
                                            key: Key::Char(key),
                                            mods: if shift {
                                                Modifiers::CTRL_SHIFT
                                            } else {
                                                Modifiers::CTRL
                                            },
                                            repeat: false,
                                        });
                                    }
                                }
                                ui.menu_separator();
                                for c in commands::commands(app).iter().filter(|c| {
                                    matches!(c.id, "nav.find" | "nav.findNext" | "nav.findPrevious")
                                }) {
                                    item(ui, app, c, &mut chosen);
                                }
                            })
                            .is_some();
                    }
                }
                open |= self.window_menu(ui, app);
            })
        });
        self.git_open = git_open;
        if about {
            about_dialog(app);
            ui.request_repaint();
        }
        if let Some(id) = chosen
            && app.popup != Some(Popup::Dialog)
        {
            app.dismiss_popup(true);
            app.run_command(id);
            ui.request_repaint();
        }
        (open, edit)
    }
}

fn about_dialog(app: &mut App) {
    app.dismiss_popup(true);
    let message = format!(
        "DiffLens {}\n{}\nGPL-3.0-only · CPUI 0.4 · Apache-2.0",
        difflens_ui::display_version(),
        l(
            "DiffLens uses CPUI for its desktop interface.",
            "DiffLens 的桌面界面由 CPUI 构建。"
        )
    );
    app.ask(
        DialogRequest::new(
            DialogStyle::Info,
            Icon::Info,
            l("About DiffLens", "关于 DiffLens"),
            l("OK", "好"),
        )
        .message(message)
        .notice(),
    );
}

#[cfg(target_os = "macos")]
pub(crate) mod native;

fn main_window(ui: &mut Ui<'_>, app: &mut App) {
    if app.single.is_none() {
        ui.focus_window();
    } else if let Err(err) =
        std::env::current_exe().and_then(|exe| launch::app_command(&exe).arg("--add").spawn())
    {
        app.show_toast(err.to_string());
    }
}
