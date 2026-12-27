#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod draw;
mod input;
#[cfg(target_os = "linux")]
mod linux_keys;
#[cfg(target_os = "macos")]
mod macos;
mod menu;
#[cfg(test)]
mod mock_service;
mod pdf;
mod platform;
mod text;
#[cfg(unix)]
mod unix_ai;
#[cfg(windows)]
mod windows_ai;
#[cfg(windows)]
mod wsl;

use cpui::{App, AppControl, FontSet, FontSpec, FontStack, Options, Sizing, Ui, Window};
use cpui_desktop::{Acquired, SingleInstance};
use difflens_ui::{
    app::{
        App as Workspace,
        launch::{self, Launch},
        settings::Settings,
    },
    core::{lang, proxy, util::home_dir},
    geom::Size,
    input::{Event, Key},
    paint::CursorIcon,
    platform::{Program, WindowPlace},
    ui::{Ui as WorkspaceUi, UiState},
};
use std::{env, path::PathBuf, time::Duration};

struct DiffLens {
    workspace: Workspace,
    state: UiState,
    scene: draw::Scene,
    images: draw::Images,
    events: input::InputState,
    dialogs: platform::Dialogs,
    drag: Option<Vec<PathBuf>>,
    windows_chrome: bool,
    menu_edit: Option<Event>,
    menu_open: bool,
    menu: menu::State,
    magnification: f32,
    instance: Option<SingleInstance>,
    placement: Option<WindowPlace>,
    applied_fonts: (Option<String>, Option<String>),
    terminal_fonts_deferred: bool,
    terminal: cpui::FontKind,
}
impl DiffLens {
    fn new(settings: Settings) -> Self {
        Self {
            workspace: Workspace::new(settings),
            state: UiState::default(),
            scene: Default::default(),
            images: Default::default(),
            events: Default::default(),
            dialogs: Default::default(),
            drag: None,
            windows_chrome: cfg!(windows),
            menu_edit: None,
            menu_open: false,
            menu: Default::default(),
            magnification: 0.,
            instance: None,
            placement: None,
            applied_fonts: (None, None),
            terminal_fonts_deferred: false,
            terminal: cpui::FontKind::Mono,
        }
    }
    fn options(&mut self) -> Options {
        let mut options = Options::new("DiffLens")
            .app_id("io.difflens.desktop")
            .integrated_title_bar(cfg!(target_os = "macos") && !self.windows_chrome)
            .decorations(!self.windows_chrome)
            .size(1280, 810)
            .min_size(700, 440)
            .centered();
        if let Some(WindowPlace {
            x,
            y,
            width: w,
            height: h,
            maximized: max,
            ..
        }) = self.workspace.window_placement()
        {
            options = options
                .position(x, y)
                .size(w.max(700), h.max(440))
                .maximized(max);
        }
        if let Ok(bitmap) = cpui::Bitmap::from_png(&platform::icon()) {
            options = options.icon(bitmap)
        }
        let settings = &self.workspace.settings;
        // On Windows, listing Nerd Fonts reads every installed font and keeps
        // the catalog for the process lifetime. Most windows start without a shell.
        self.terminal_fonts_deferred = self.windows_chrome && !settings.terminal_visible;
        let (fonts, terminal) = Self::font_set(settings, !self.terminal_fonts_deferred);
        self.applied_fonts = (settings.code_font.clone(), settings.terminal_font.clone());
        self.terminal = terminal;
        options.fonts(fonts)
    }
    fn font_set(settings: &Settings, include_terminal: bool) -> (FontSet, cpui::FontKind) {
        let mut fonts = FontSet::default();
        if let Some(name) = &settings.code_font {
            fonts.mono.push(FontSpec::Name(name.clone()))
        }
        if !include_terminal {
            return (fonts, cpui::FontKind::Mono);
        }
        let icons = platform::icon_families();
        let mut terminal = cpui::FontKind::Mono;
        if settings.terminal_font.is_some() || !icons.is_empty() {
            let primary = settings
                .terminal_font
                .as_ref()
                .or(settings.code_font.as_ref())
                .cloned()
                .unwrap_or_else(|| platform::DEFAULT_MONO.to_string());
            let mut stack = vec![FontSpec::Name(primary.clone())];
            stack.extend(
                icons
                    .into_iter()
                    .filter(|name| *name != primary)
                    .map(FontSpec::Name),
            );
            terminal = fonts.add(FontStack::monospaced(stack));
        }
        (fonts, terminal)
    }
    fn refresh_fonts(&mut self, ui: &mut Ui<'_>) {
        let settings = &mut self.workspace.settings;
        let opening = self.terminal_fonts_deferred && self.workspace.terminals.visible;
        let code_changed = self.applied_fonts.0 != settings.code_font;
        let terminal_changed = self.applied_fonts.1 != settings.terminal_font;
        if !opening && !code_changed && (self.terminal_fonts_deferred || !terminal_changed) {
            return;
        }
        if opening {
            self.terminal_fonts_deferred = false;
        }
        let (fonts, terminal) = Self::font_set(settings, !self.terminal_fonts_deferred);
        // Keep the existing glyph cache when there are no extra terminal faces.
        if opening && !code_changed && terminal == cpui::FontKind::Mono {
            self.applied_fonts.1 = settings.terminal_font.clone();
            return;
        }
        // CPUI 0.4 exposes set_fonts on Renderer only. Share the window's FontSystem
        // to replace its faces and bump its revision without recreating the window.
        let result = cpui_render::Renderer::offscreen(1., 1., 1., cpui::Color::hex(0)).and_then(
            |mut loader| {
                loader.set_font_system(ui.font_system().clone());
                loader.set_fonts(&fonts)
            },
        );
        match result {
            Ok(()) => {
                self.terminal = terminal;
                self.applied_fonts = (settings.code_font.clone(), settings.terminal_font.clone());
                self.state.invalidate_text();
            }
            Err(err) => {
                (settings.code_font, settings.terminal_font) = self.applied_fonts.clone();
                settings.save();
                self.workspace
                    .show_failure_text(lang::l("Fonts", "字体"), err.to_string());
            }
        }
        ui.request_repaint();
    }
    fn record_workspace(
        &mut self,
        ui: &mut Ui<'_>,
        menu_width: f32,
        menu_active: bool,
        edit: Option<Event>,
    ) -> u64 {
        self.dialogs.poll(ui, &mut self.workspace);
        let fonts = ui.font_system().clone();
        let backend = text::Typesetter {
            fonts: &fonts,
            images: &self.images,
            terminal: self.terminal,
        };
        let (w, h) = ui.window_size();
        self.state.held = input::held(ui.input());
        let mut events = self.events.events(
            ui.input(),
            ui.window_focused(),
            0.,
            self.workspace.terminal_has_focus() && self.workspace.popup.is_none(),
        );
        // A press on the inline menu must not hit the click-away layer of an
        // open editor or search panel before CPUI can open its menu.
        if menu_width > 0.0 && self.workspace.popup.is_some() {
            let title = self.workspace.views.title_space;
            events.retain(|e| !matches!(e, Event::MouseDown { pos, .. } if title.contains(*pos)));
        }
        if menu_active {
            events.retain(|e| matches!(e, Event::FocusChanged(_) | Event::MouseLeave));
        }
        if let Some(key) = edit {
            events.push(key);
        }
        if !menu_active
            && self.workspace.popup.is_none()
            && self
                .workspace
                .panel_active(difflens_ui::layout::Region::Viewer)
            && self.workspace.viewer.request.is_some()
            && !self.workspace.terminals.maximized
            && let Some(pinch) = ui.input().pinch
            && self
                .workspace
                .viewer
                .canvas
                .bounds()
                .contains(difflens_ui::geom::Point::new(
                    pinch.center.0,
                    pinch.center.1,
                ))
            && pinch.factor.is_finite()
            && pinch.factor > 0.
        {
            // Accumulate small trackpad samples until they make a single readable font step.
            self.magnification += pinch.factor - 1.;
            if self.magnification.abs() > 0.18 {
                self.workspace
                    .change_code_font_size(self.magnification.signum());
                self.magnification = 0.;
                ui.request_repaint();
            }
        }
        let dark = ui.theme().is_dark();
        let mut suppress_text = false;
        events.retain(|event| !self.menu.window_key(ui, &self.workspace, event));
        let mut passes: Vec<_> = events.into_iter().map(Some).collect();
        if passes.is_empty() {
            passes.push(None);
        }
        for event in passes {
            if suppress_text && matches!(event, Some(Event::Text(_))) {
                continue;
            }
            if let Some(e) = &event {
                self.state.observe(e)
            }
            let printable = matches!(
                event,
                Some(
                    Event::Key {
                        key: Key::Char(_) | Key::Space,
                        ..
                    } | Event::TerminalKey { .. }
                )
            );
            let theme = self.workspace.theme(dark);
            // Offscreen tests can draw the Windows shell on a Mac.
            #[cfg(all(test, target_os = "macos"))]
            let theme = if self.windows_chrome {
                difflens_ui::theme::Theme {
                    radii: difflens_ui::theme::radii::Radii::new(theme.scale, false),
                    ..theme
                }
            } else {
                theme
            };
            self.scene.begin(ui.scale_factor(), w, h);
            let mut view = WorkspaceUi::begin(
                &mut self.state,
                &mut self.scene,
                &backend,
                &theme,
                event,
                Size::new(w, h),
            );
            self.workspace.frame(
                &mut view,
                &mut platform::Desktop {
                    ui,
                    dialogs: &mut self.dialogs,
                    drag: &mut self.drag,
                    windows_chrome: self.windows_chrome,
                    menu_width,
                },
            );
            suppress_text = printable && view.is_consumed();
            view.finish();
            if self.state.repaint_now {
                ui.request_repaint()
            }
            if let Some(delay) = self.state.repaint_after {
                ui.request_repaint_after(delay)
            }
        }
        self.scene.finish(fonts.revision())
    }
    fn remember_window(&mut self) {
        if let Some(place) = self.placement {
            self.workspace.save_window_placement(place)
        }
    }
}
impl App for DiffLens {
    fn update(&mut self, control: &mut AppControl<'_>) {
        if control.windows().is_empty() {
            control.quit();
            return;
        }
        #[cfg(target_os = "macos")]
        macos::register();
        if let Some(instance) = &self.instance {
            instance.wake_with(control.waker());
            for msg in instance.activations() {
                if self.workspace.single.is_none() && !msg.args().is_empty() {
                    self.workspace
                        .open_folders(msg.args().iter().map(PathBuf::from).collect());
                }
                control.focus_window_with_token(Window::MAIN, msg.activation_token());
            }
        }
    }
    fn close_requested(&mut self, _: Window) -> bool {
        let allowed = self.workspace.close_requested();
        if allowed {
            self.remember_window()
        }
        allowed
    }
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (w, h) = ui.window_size();
        if w <= 0. || h <= 0. {
            return;
        }
        let (x, y) = ui.window_position().unwrap_or_default();
        // CPUI reports window geometry in logical units, independent of the monitor scale.
        let maximized = ui.window_maximized();
        if let Some(place) = self.placement.as_mut().filter(|_| maximized) {
            place.maximized = true;
        } else {
            self.placement = Some(WindowPlace {
                x: x as i32,
                y: y as i32,
                width: w as i32,
                height: h as i32,
                maximized,
                dpi: 0,
            });
        }
        self.refresh_fonts(ui);
        let inline = self.windows_chrome || !cfg!(target_os = "macos");
        let visible = inline && self.workspace.settings.menu_bar_visible;
        let edit = self.menu_edit.take();
        #[cfg(target_os = "macos")]
        let edit = if inline {
            edit
        } else {
            self.menu.native(ui, &mut self.workspace)
        };
        let menu_width = if visible {
            menu::reserve(w, self.workspace.settings.ui_font_size)
        } else {
            0.0
        };
        let revision = self.record_workspace(ui, menu_width, self.menu_open, edit);
        #[cfg(target_os = "macos")]
        if !inline {
            self.menu.sync_native(ui, &self.workspace);
        }
        let title = self.workspace.views.title_space;
        let area = ui.stack().fill().children(|ui| {
            let area = ui
                .custom_area(0, Sizing::FILL, Sizing::FILL)
                .revision(revision)
                .opaque()
                .track_pointer()
                .ime()
                .aria_label("DiffLens")
                .response();
            // Only the free portion of the title bar moves the window. CPUI excludes
            // interactive menu items from dragging and implements OS double-click behaviour.
            self.menu_open = false;
            ui.row().pl(title.x).h(title.h).children(|ui| {
                let bar = ui.row().w(title.w).h(title.h).items_center();
                let bar = if inline && !self.windows_chrome {
                    bar
                } else {
                    bar.drag_window()
                };
                bar.children(|ui| {
                    if visible {
                        let (open, edit) = self.menu.bar(ui, &mut self.workspace);
                        self.menu_open = open;
                        self.menu_edit = edit;
                        if self.menu_edit.is_some() || !self.workspace.settings.menu_bar_visible {
                            ui.request_repaint();
                        }
                    }
                });
            });
            // Replay the workspace's top layer over CPUI's inline menu. The original
            // area still owns all pointer input, focus, text editing and dragging.
            if self.scene.has_overlays() {
                ui.custom_area(1, Sizing::FILL, Sizing::FILL)
                    .revision(revision)
                    .pointer_events_none();
            }
            area
        });
        if !area.focused() && !self.menu_open {
            ui.focus(&area)
        }
        ui.set_cursor(match self.state.cursor {
            CursorIcon::Arrow => cpui::CursorIcon::Default,
            CursorIcon::Text => cpui::CursorIcon::Text,
            CursorIcon::Hand => cpui::CursorIcon::Pointer,
            CursorIcon::Busy => cpui::CursorIcon::Progress,
            CursorIcon::ResizeHorizontal => cpui::CursorIcon::ResizeHorizontal,
            CursorIcon::ResizeVertical => cpui::CursorIcon::ResizeVertical,
        });
        if let Some(caret) = self.state.ime_area {
            ui.set_ime_caret(&area, draw::rect(caret))
        }
        if let Some(paths) = self.drag.take() {
            ui.drag_out(&area, || cpui::DragOut::files(paths));
        } else if ui.input().drag_ended.is_some() {
            ui.drag_out(&area, || cpui::DragOut::files(Vec::<PathBuf>::new()));
        }
        self.dialogs.show(ui);
    }
    fn paint(&mut self, tag: u32, frame: &mut cpui::Frame<'_>, area: cpui::Rect) {
        let offset = (area.y * frame.scale()).round() as i32;
        frame.shifted((0, offset), (0, offset, i32::MAX, i32::MAX), |frame| {
            self.scene.render(frame, &self.images, tag == 1)
        })
    }
}

fn config_dir() -> PathBuf {
    if let Some(dir) = env::var_os("DIFFLENS_CONFIG_DIR") {
        return dir.into();
    }
    #[cfg(target_os = "macos")]
    let base = home_dir().join("Library/Application Support");
    #[cfg(target_os = "linux")]
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"));
    #[cfg(windows)]
    let base = env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(home_dir);
    base.join("DiffLens")
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    // libmalloc has already read this launch option. Keep it out of shells,
    // git hooks, editors and other programs started by DiffLens.
    #[cfg(target_os = "macos")]
    // SAFETY: first operation at startup, before starting any threads or AppKit.
    unsafe {
        env::remove_var("MallocSpaceEfficient");
    }
    let args: Vec<_> = env::args().collect();
    if let Some(code) = proxy::relay_main(&args) {
        std::process::exit(code)
    }
    if args.iter().any(|a| a == "--version") {
        println!("DiffLens {}", difflens_ui::display_version());
        return Ok(());
    }
    if args.iter().any(|a| a == "--help") {
        println!(
            "difflens [--add | --single] [PATH ...]\n--add     Add repositories to the main window\n--single  Open a folder in its own window"
        );
        return Ok(());
    }
    let cwd = env::current_dir()?;
    let paths: Vec<_> = args
        .iter()
        .skip(1)
        .filter(|s| !s.starts_with('-'))
        .map(|s| cwd.join(s))
        .collect();
    let own_window = args.iter().any(|s| s == "--single")
        || paths.len() == 1 && !args.iter().any(|s| s == "--add");
    let dir = config_dir();
    let (single, folders) = if own_window {
        let depth = Settings::load(&dir.join("settings.ini")).scan_depth as usize;
        match launch::decide(&args[1..], Some(&cwd), Some(&home_dir()), &[], depth) {
            Launch::Single(repo) => (Some(repo), vec![]),
            Launch::Main(folder) => (None, folder.into_iter().collect()),
        }
    } else {
        (None, paths)
    };
    let id = single
        .as_ref()
        .map(|s| format!("io.difflens.folder-{:016x}", s.key()))
        .unwrap_or_else(|| "io.difflens.main".into());
    // Language changes can spawn the replacement before the old window has closed.
    let mut retries = if args.iter().any(|s| s == "--relaunch") {
        30
    } else {
        0
    };
    let instance = loop {
        match SingleInstance::acquire_with(&id, folders.clone()) {
            Ok(Acquired::Held(i)) => break Some(i),
            Ok(Acquired::Forwarded) if retries > 0 => {
                retries -= 1;
                std::thread::sleep(Duration::from_millis(100))
            }
            Ok(Acquired::Forwarded) => return Ok(()),
            Err(e) => {
                eprintln!("DiffLens: {e}");
                break None;
            }
        }
    };
    std::fs::create_dir_all(&dir)?;
    let settings = Settings::load(&dir.join("settings.ini"));
    let chinese = cpui::preferred_languages()
        .first()
        .is_some_and(|s| s.starts_with("zh"));
    lang::set_chinese(settings.language.is_chinese(chinese));
    let mut app = DiffLens::new(settings);
    app.placement = app.workspace.window_placement();
    app.instance = instance;
    app.workspace.system_chinese = chinese;
    if let Some(repo) = single {
        app.workspace.open_single(repo)
    }
    app.workspace.open_folders(folders);
    cpui::run(app.options(), app)?;
    Ok(())
}

#[cfg(test)]
mod tests;
