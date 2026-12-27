use super::*;
use cpui::{Context, Offscreen, Shortcut};
use difflens_ui::{
    app::Popup,
    geom::Point,
    paint::{Backend, Font, TextRequest, TextStyle},
};
use std::{fs, process::Command, time::Instant};

struct Harness {
    app: DiffLens,
    ctx: Context,
    target: Offscreen,
}
impl Harness {
    fn new(settings: Settings) -> Self {
        Self {
            app: DiffLens::new(settings),
            ctx: Context::new(cpui::Theme::light()),
            target: Offscreen::new(1240., 740., 1.).unwrap(),
        }
    }
    fn step(&mut self) {
        self.ctx.frame(&mut self.target, &mut self.app);
    }
    fn key(&mut self, shortcut: Shortcut) {
        self.ctx.input.push_shortcut(shortcut);
        self.step()
    }
    fn zoom_panel(&mut self, key: char) {
        self.ctx.input.command = true;
        self.key(Shortcut::command(key));
        self.step();
        self.key(Shortcut::command(key));
        self.ctx.input.command = false;
        self.step();
    }
    fn until(&mut self, condition: impl Fn(&Workspace) -> bool) {
        let start = Instant::now();
        while !condition(&self.app.workspace) {
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "timed out waiting for the workspace"
            );
            self.step();
            std::thread::sleep(Duration::from_millis(15));
        }
        self.step()
    }
    fn click(&mut self, x: f32, y: f32) {
        self.ctx.input.pointer = Some((x, y));
        self.ctx.input.pressed = true;
        self.ctx.input.down = true;
        self.step();
        self.ctx.input.down = false;
        self.ctx.input.released = true;
        self.step();
    }
    fn header_x(&self, id: difflens_ui::ui::Id) -> f32 {
        let hits = |&x: &i32| self.app.state.hit_at(Point::new(x as f32, 58.)) == Some(id);
        let left = (0..1240).find(hits).expect("header control missing");
        let right = (left..1240).rfind(hits).unwrap();
        (left + right) as f32 / 2.
    }
    fn double_click_viewer_title(
        &mut self,
        id: difflens_ui::ui::Id,
        zoom: Option<difflens_ui::layout::Region>,
    ) {
        self.step();
        let before = self.app.workspace.maximized_panel();
        let x = self.header_x(id);
        self.click(x, 58.);
        self.step();
        assert_eq!(self.app.workspace.maximized_panel(), before);
        self.click(x, 58.);
        self.step();
        assert_eq!(self.app.workspace.maximized_panel(), zoom);
    }
    fn snapshot(&self, name: &str) {
        let shot = self.target.snapshot();
        let pixels: Vec<_> = shot
            .pixels
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
            .collect();
        if let Some(dir) = env::var_os("DIFFLENS_SNAPSHOTS") {
            image::save_buffer(
                PathBuf::from(dir).join(format!("{name}.png")),
                &pixels,
                shot.width,
                shot.height,
                image::ColorType::Rgb8,
            )
            .unwrap()
        }
        // Neutral menus can have no saturated pixels. Check contrast across
        // the frame so a solid background (including a coloured one) fails.
        let (mut low, mut high) = (u8::MAX, u8::MIN);
        for &[r, g, b] in pixels.as_chunks::<3>().0 {
            let brightness = ((r as u16 + 2 * g as u16 + b as u16) / 4) as u8;
            low = low.min(brightness);
            high = high.max(brightness);
            if high - low > 80 {
                return;
            }
        }
        panic!("{name} has no contrasting foreground");
    }
}

fn fixture() -> tempfile::TempDir {
    let repo = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(repo.path())
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        )
    };
    git(&["init", "-q", "-b", "main"]);
    fs::write(
        repo.path().join("lib.rs"),
        "pub fn hello() {\n    println!(\"hello\");\n}\n",
    )
    .unwrap();
    git(&["add", "lib.rs"]);
    git(&["commit", "-qm", "First version"]);
    fs::write(
        repo.path().join("lib.rs"),
        "pub fn hello() {\n    let name = \"世界\";\n    println!(\"hello {name}\");\n}\n",
    )
    .unwrap();
    repo
}
#[test]
fn title_drag_and_caption_buttons_route_to_the_window() {
    let mut h = Harness::new(Settings::default());
    h.app.windows_chrome = true;
    h.step();
    h.step();
    for (x, action) in [
        (900., "drag"),
        (1125., "minimize"),
        (1171., "maximize"),
        (1217., "close"),
    ] {
        h.ctx.input.pointer = Some((x, 19.));
        h.ctx.input.pressed = true;
        h.ctx.input.down = true;
        h.step();
        h.ctx.input.pointer = Some((x + 6., 19.));
        let motion = h.ctx.frame(&mut h.target, &mut h.app);
        assert_eq!(motion.drag_window, action == "drag");
        h.ctx.input.down = false;
        h.ctx.input.released = true;
        let out = h.ctx.frame(&mut h.target, &mut h.app);
        assert_eq!(out.minimize_window, action == "minimize");
        assert_eq!(out.window_maximized, (action == "maximize").then_some(true));
        assert_eq!(out.request_close, action == "close");
    }
}

#[test]
fn windows_menu_sits_under_dialog_dimming_and_picker_shadows() {
    let repo = fixture();
    let mut settings = Settings::default();
    settings.appearance = difflens_ui::app::settings::Appearance::Light;
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.app.windows_chrome = true;
    h.until(|a| a.viewer.hunk_count() > 0 && !a.git_graph.refs.is_empty());
    let x = h.app.workspace.views.title_space.x as usize;
    // The first two pixels inside the menu bar have no text or hover highlight.
    let brightness = |h: &Harness, y: usize| {
        let shot = h.target.snapshot();
        shot.pixels[y * shot.width as usize + x + 1] & 255
    };
    let normal = brightness(&h, 16);
    for popup in [Popup::Settings, Popup::Keymap] {
        h.app.workspace.present(popup);
        h.step();
        h.step();
        h.snapshot(if popup == Popup::Settings {
            "windows-settings"
        } else {
            "windows-keymap"
        });
        assert!(brightness(&h, 16) + 40 < normal);
        h.key(Shortcut::new(cpui::Key::Escape));
        h.step();
        assert_eq!(brightness(&h, 16), normal);
    }
    h.click(x as f32 - 36., 19.);
    h.step();
    h.snapshot("windows-branch");
    assert!(brightness(&h, 29) < normal);
}

#[test]
fn windows_defers_terminal_fonts_until_the_panel_opens() {
    let mut settings = Settings::default();
    settings.terminal_font = Some(platform::DEFAULT_MONO.into());
    let mut h = Harness::new(settings);
    h.app.windows_chrome = true;
    let opts = h.app.options();
    assert!(h.app.terminal_fonts_deferred);
    assert!(
        opts.fonts.stacks.is_empty(),
        "hidden terminal loaded a font stack"
    );
    h.step();
    assert_eq!(h.app.terminal, cpui::FontKind::Mono);
    h.app.workspace.terminals.visible = true;
    h.step();
    assert!(!h.app.terminal_fonts_deferred);
    assert_eq!(h.app.terminal, cpui::FontKind::Custom(0));

    let mut settings = Settings::default();
    settings.terminal_visible = true;
    settings.terminal_font = Some(platform::DEFAULT_MONO.into());
    let mut restored = DiffLens::new(settings);
    restored.windows_chrome = true;
    assert_eq!(restored.options().fonts.stacks.len(), 1);
}

#[test]
fn windows_selectors_and_menu_share_a_text_baseline() {
    // Match the first menu title so descenders never affect the comparison.
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().canonicalize().unwrap().join("File");
    fs::rename(fixture().path(), &repo).unwrap();
    assert!(
        Command::new("git")
            .current_dir(&repo)
            .args(["branch", "-m", "File"])
            .status()
            .unwrap()
            .success()
    );
    let mut settings = Settings::default();
    settings.projects.push(repo);
    settings.appearance = difflens_ui::app::settings::Appearance::Dark;
    let mut h = Harness::new(settings);
    h.app.windows_chrome = true;
    h.until(|a| a.viewer.hunk_count() > 0 && a.current_project().unwrap().branch_label() == "File");
    for (width, font, scale) in [
        (1240., 13., 1.),
        (700., 13., 1.25),
        (1240., 15., 1.5),
        (1240., 17., 2.),
    ] {
        h.app.workspace.settings.ui_font_size = font;
        h.target = Offscreen::new(width, 440., scale).unwrap();
        h.step();
        h.step();
        h.snapshot(&format!("title-{}", (scale * 100.) as u32));
        let title = h.app.workspace.views.title_space;
        let shot = h.target.snapshot();
        let pixel = |x: f32| (x * scale).round() as usize;
        let bottom = |from, to| {
            (0..pixel(title.h))
                .rev()
                .find(|y| {
                    let offset = y * shot.width as usize;
                    shot.pixels[offset + pixel(from)..offset + pixel(to)]
                        .iter()
                        .any(|c| ((c >> 16) & 255) >= 176)
                })
                .expect("visible label")
        };
        let menu = bottom(title.x + 12., title.x + 32.);
        let repo = bottom(30. * font / 13., 47. * font / 13.);
        let branch = bottom(title.x - 45. * font / 13., title.x - 12.);
        for y in [repo, branch] {
            assert!(
                y.abs_diff(menu) <= 1,
                "width={width}, scale={scale}, repo={repo}, branch={branch}, menu={menu}"
            );
        }
    }
}

#[test]
fn windows_title_contains_menus_and_window_controls_even_with_no_sidebar() {
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.app.windows_chrome = true;
    assert!(!h.app.options().decorations);
    h.until(|a| a.viewer.hunk_count() > 0 && a.git_graph.details.is_some());
    h.snapshot("windows");
    h.target = Offscreen::new(700., 440., 1.).unwrap();
    h.step();
    h.step();
    h.snapshot("windows-small");
    let title = h.app.workspace.views.title_space;
    assert_eq!(title.right(), 700. - 3. * 46.);
    h.target = Offscreen::new(1240., 740., 1.).unwrap();
    h.step();
    h.step();
    #[cfg(not(target_os = "macos"))]
    h.key(Shortcut::command('b').shift());
    #[cfg(target_os = "macos")]
    {
        h.app.workspace.settings.menu_bar_visible = false;
    }
    h.step();
    assert!(!h.app.workspace.settings.menu_bar_visible);
    h.snapshot("menu-hidden");
    #[cfg(not(target_os = "macos"))]
    h.key(Shortcut::command('b').shift());
    #[cfg(target_os = "macos")]
    {
        h.app.workspace.settings.menu_bar_visible = true;
    }
    h.step();
    assert!(h.app.workspace.settings.menu_bar_visible);
    h.app
        .workspace
        .set_layout(difflens_ui::layout::Preset::PreviewOnly);
    h.step();
    h.step();
    let x = h.app.workspace.views.title_space.x;
    h.click(x - 34., 19.);
    h.step();
    h.snapshot("preview-branch");
    h.key(Shortcut::new(cpui::Key::Escape));
    h.step();
    h.click(x + 20., 19.);
    h.step();
    assert!(h.app.menu_open);
}

#[cfg(target_os = "macos")]
#[test]
fn mac_title_reserves_native_buttons_and_menus_use_the_command_table() {
    let mut h = Harness::new(Settings::default());
    assert!(h.app.options().integrated_title_bar);
    h.ctx
        .set_title_bar_insets(cpui::TitleBarInsets::new(78., 0., 28.));
    h.step();
    h.step();
    h.click(26., 19.);
    assert!(h.app.workspace.tabs.list.is_none());
    h.click(120., 19.);
    assert!(h.app.workspace.tabs.list.is_some());
    let entries = menu::native::items(&h.app.workspace, false);
    let updates = entries
        .iter()
        .find(|item| item.id == "help.updates")
        .unwrap();
    assert!(!updates.enabled && updates.shortcut.is_empty());
    let groups: Vec<_> = entries
        .iter()
        .filter(|item| item.depth == 0)
        .map(|item| item.title.as_str())
        .collect();
    assert_eq!(
        groups,
        [
            "DiffLens", "File", "Edit", "View", "Navigate", "Git", "Terminal", "Window"
        ]
    );
    assert!(
        entries
            .iter()
            .any(|i| i.id == "app.settings" && i.shortcut == "⌘,")
    );
    assert!(
        entries
            .iter()
            .any(|i| i.id.starts_with("git.flow.") && i.depth == 2)
    );
    assert!(!entries.iter().any(|i| i.id == "view.menuBar"));
}

#[test]
fn docked_graph_tracks_branches_search_and_project_selection() {
    let repo = fixture();
    let other = fixture();
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .current_dir(repo.path())
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.org",
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "core.hooksPath=/dev/null"
                ])
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    };
    git(&["switch", "-qc", "feature"]);
    git(&["commit", "-qam", "Personalize the greeting"]);
    git(&["switch", "-q", "main"]);
    fs::write(repo.path().join("README.md"), "# Greetings").unwrap();
    git(&["add", "README.md"]);
    git(&["commit", "-qm", "Document greeting examples"]);
    git(&["merge", "-q", "--no-ff", "feature", "-m", "Merge feature"]);
    fs::write(repo.path().join("lib.rs"), "pub fn hello() {}\n").unwrap();
    let mut settings = Settings::default();
    settings.projects.extend([
        repo.path().canonicalize().unwrap(),
        other.path().canonicalize().unwrap(),
    ]);
    settings.appearance = difflens_ui::app::settings::Appearance::Light;
    let mut h = Harness::new(settings);
    h.until(|a| {
        a.git_graph.rows.len() == 4
            && a.git_graph
                .details
                .as_ref()
                .is_some_and(|d| d.branches.is_some())
            && a.viewer.hunk_count() > 0
    });
    assert_eq!(h.app.workspace.popup, None);
    assert!(h.app.workspace.git_graph.lane_count >= 2);
    h.snapshot("workspace");
    h.click(1000., 678.);
    h.until(|a| !a.viewer.is_loading && a.viewer.request.as_ref().is_some_and(|r| {
        matches!(&r.source, difflens_ui::core::diff::Source::Commit { hash, .. } if hash == &a.git_graph.rows[0].commit.hash)
    }));
    assert_eq!(
        h.app.workspace.current_project().unwrap().tab,
        difflens_ui::app::project::ProjectTab::Changes
    );
    h.click(120., 117.);
    h.until(|a| {
        !a.viewer.is_loading
            && a.viewer.request.as_ref().is_some_and(|r| {
                matches!(&r.source, difflens_ui::core::diff::Source::Worktree { .. })
            })
    });
    h.click(365., 530.);
    h.ctx.input.text.push_str("Personalize");
    h.step();
    h.until(|a| {
        a.git_graph.rows.len() == 1
            && a.git_graph.rows[0].commit.subject == "Personalize the greeting"
    });
    h.key(Shortcut::new(cpui::Key::Escape));
    h.until(|a| a.git_graph.rows.len() == 4);
    h.click(399., 591.);
    // Enter can precede the background request for this commit's file list.
    h.key(Shortcut::new(cpui::Key::Enter));
    h.until(|a| !a.viewer.is_loading && a.viewer.request.as_ref().is_some_and(|r| {
        matches!(&r.source, difflens_ui::core::diff::Source::Commit { hash, .. } if hash == &a.git_graph.rows[1].commit.hash)
    }));
    assert_eq!(
        h.app.workspace.current_project().unwrap().tab,
        difflens_ui::app::project::ProjectTab::Changes
    );

    h.until(|a| {
        a.git_graph
            .details
            .as_ref()
            .is_some_and(|d| d.hash == a.git_graph.rows[1].commit.hash)
    });
    for zoom in [Some(difflens_ui::layout::Region::Graph), None] {
        h.click(1076., 725.);
        h.click(1076., 725.);
        h.step();
        assert_eq!(h.app.workspace.maximized_panel(), zoom);
        if zoom.is_some() {
            h.snapshot("graph-maximized");
        }
    }
    h.app.workspace.toggle_git_graph();
    h.step();
    assert_eq!(h.app.workspace.popup, Some(Popup::GitGraph));
    h.key(Shortcut::new(cpui::Key::Escape));
    h.step();
    assert_eq!(h.app.workspace.popup, None);
    h.target = Offscreen::new(1600., 900., 1.).unwrap();
    h.step();
    h.step();
    h.snapshot("workspace-wide");
    let second = h.app.workspace.projects[1].id;
    h.click(51., 19.);
    h.step();
    assert!(h.app.workspace.tabs.list.is_some());
    h.click(108., 131.);
    h.step();
    assert!(h.app.workspace.tabs.list.is_none());
    h.until(|a| {
        a.git_graph.project == Some(second)
            && a.git_graph.rows.len() == 1
            && a.git_graph.refs.len() == 1
    });
    h.target = Offscreen::new(700., 440., 1.).unwrap();
    h.step();
    h.step();
    h.snapshot("workspace-small");
}

#[test]
fn adaptive_workspace_preserves_preferences_across_breakpoints() {
    use difflens_ui::layout::Preset;
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().canonicalize().unwrap().join("DiffLens");
    fs::rename(fixture().path(), &repo).unwrap();
    let before = r#"use std::path::Path;

pub struct Workspace {
    pub root: String,
    pub recent: Vec<String>,
}

impl Workspace {
    pub fn open(&mut self, path: &Path) {
        let name = path.display().to_string();
        self.root = name.clone();
        self.recent.push(name);
    }

    pub fn title(&self) -> &str {
        &self.root
    }

    pub fn clear(&mut self) {
        self.recent.clear();
    }
}
"#;
    fs::write(repo.join("lib.rs"), before).unwrap();
    assert!(
        Command::new("git")
            .current_dir(&repo)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
                "commit",
                "-qam",
                "Remember recently opened repositories",
            ])
            .status()
            .unwrap()
            .success()
    );
    let after = before.replace("pub struct", "const LIMIT: usize = 6;\n\npub struct")
        .replace("self.recent.push(name);", "self.recent.retain(|p| p != &name);\n        self.recent.insert(0, name);\n        self.recent.truncate(LIMIT);")
        .replace("&self.root\n", "Path::new(&self.root)\n            .file_name()\n            .and_then(|s| s.to_str())\n            .unwrap_or(&self.root)\n");
    fs::write(repo.join("lib.rs"), after).unwrap();
    fs::create_dir(repo.join("src")).unwrap();
    for file in ["history", "sidebar", "settings", "workspace", "viewer"] {
        fs::write(repo.join(format!("src/{file}.rs")), "pub mod tests {}\n").unwrap();
    }
    let mut settings = Settings::default();
    settings.projects.push(repo);
    let sizes = settings.sizes;
    let mut h = Harness::new(settings);
    h.until(|a| {
        a.viewer.hunk_count() >= 3
            && a.git_graph
                .details
                .as_ref()
                .is_some_and(|d| d.branches.is_some())
    });
    assert!(h.app.workspace.combined_sidebar);
    assert!(!h.app.workspace.files_tab);
    h.snapshot("review");
    h.click(1185., 58.);
    for label in ["Pin Tools to Toolbar…", "Soft-Wrap Lines"] {
        let mut menu = h.app.workspace.menu.take().unwrap();
        let item = menu.items.iter_mut().find(|i| i.title == label).unwrap();
        item.action.take().unwrap()(&mut h.app.workspace);
        h.step();
    }
    assert_eq!(h.app.workspace.settings.pinned_diff_tools, ["wrap"]);
    h.click(297., 530.);
    h.step();
    assert!(h.app.workspace.settings.graph_branches_hidden);
    h.click(26., 530.);
    h.step();
    assert!(!h.app.workspace.settings.graph_branches_hidden);
    h.click(28., 58.);
    h.step();
    assert!(h.app.workspace.files_tab);
    h.snapshot("review-files");
    h.key(Shortcut::command('2'));
    h.step();
    assert!(!h.app.workspace.files_tab);
    h.key(Shortcut::command('2'));
    assert!(h.app.workspace.navigation_collapsed);
    h.key(Shortcut::command('1'));
    assert!(!h.app.workspace.navigation_collapsed);
    assert!(h.app.workspace.files_tab);
    h.key(Shortcut::command('k'));
    h.step();
    assert!(!h.app.workspace.files_tab);
    assert_eq!(
        h.app.workspace.focus,
        Some(difflens_ui::app::ids::commit_message())
    );
    h.snapshot("review-commit");
    h.app.workspace.focus_viewer();
    for width in [1600., 1599., 1200., 1199., 900., 899., 700., 1240.] {
        h.target = Offscreen::new(width, 740., 1.).unwrap();
        h.step();
        h.step();
        let a = &h.app.workspace;
        assert_eq!(a.combined_sidebar, width < 1600.);
        assert_eq!(a.tabbed_dock, width < 1200.);
        assert_eq!(a.viewer.unified, width < 900.);
        assert_eq!(a.settings.layout, Preset::Standard);
        assert_eq!(a.settings.sizes, sizes);
        if width == 1600. {
            h.snapshot("review-wide");
        } else if width == 700. {
            h.snapshot("review-small");
            h.click(260., 58.);
            h.step();
            assert!(h.app.workspace.navigation_collapsed);
            h.click(20., 58.);
            assert!(!h.app.workspace.navigation_collapsed);
        }
    }
    h.app.workspace.set_layout(Preset::Columns);
    h.app.workspace.toggle_maximize_viewer();
    h.step();
    assert_eq!(h.app.workspace.current_preset(), Some(Preset::PreviewOnly));
    h.app.workspace.toggle_maximize_viewer();
    assert_eq!(h.app.workspace.current_preset(), Some(Preset::Columns));
    h.app.workspace.toggle_unified();
    h.app.workspace.settings.dock_split = Some(false);
    h.step();
    assert!(!h.app.workspace.combined_sidebar);
    assert!(h.app.workspace.viewer.unified && h.app.workspace.tabbed_dock);
    h.app.workspace.set_layout(Preset::Combined);
    h.target = Offscreen::new(1680., 900., 1.).unwrap();
    h.step();
    assert!(h.app.workspace.combined_sidebar);
    assert!(h.app.workspace.viewer.unified && h.app.workspace.tabbed_dock);
}

#[test]
fn tabbed_tools_keep_the_shell_alive_and_restore_focus() {
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.dock_split = Some(false);
    #[cfg(unix)]
    {
        settings.terminal_shell = Some("/bin/sh".into());
    }
    let mut h = Harness::new(settings);
    h.until(|a| a.git_graph.details.is_some());
    h.key(Shortcut::command('5'));
    h.until(|a| a.terminal_has_focus() && !a.terminals.pane_rects.is_empty());
    let session = h.app.workspace.shown_terminal().unwrap();
    h.key(Shortcut::command('4'));
    h.until(|a| a.history_tab);
    assert!(h.app.workspace.terminals.pane_rects.is_empty());
    assert!(!h.app.workspace.terminal_has_focus());
    assert!(h.app.workspace.history_tab);
    h.key(Shortcut::command('5'));
    h.until(|a| a.terminal_has_focus());
    assert_eq!(h.app.workspace.shown_terminal(), Some(session));
    assert!(h.app.workspace.terminal_has_focus());
    assert!(!h.app.workspace.terminals.pane_rects.is_empty());
    h.app.workspace.terminals.terminate_all();
}

#[test]
fn bottom_tools_share_the_dock_across_all_layouts() {
    use Region::*;
    use difflens_ui::layout::{Preset, Region};
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.terminal_shell = Some("/bin/sh".into());
    let mut h = Harness::new(settings);
    h.until(|a| a.git_graph.rows.len() == 1 && a.viewer.hunk_count() > 0);
    h.click(1162., 725.);
    h.until(|a| !a.terminals.pane_rects.is_empty());
    let pane = h.app.workspace.terminals.pane_rects[0].1;
    assert!(pane.x > 620. && pane.y > 350.);
    h.snapshot("shared-tools");
    for preset in Preset::ALL {
        h.app.workspace.set_layout(preset);
        h.step();
        let shown = h.app.workspace.shown_regions();
        assert_eq!(shown.contains(&List), preset.shows(List));
        assert_eq!(shown.contains(&Sidebar), preset != Preset::PreviewOnly);
        assert!(shown.ends_with(&[Viewer, Graph, Terminal]));
    }
    h.click(1076., 725.);
    h.until(|a| !a.settings.graph_visible);
    assert_eq!(h.app.workspace.shown_regions(), [Viewer, Terminal]);
    h.click(1162., 725.);
    h.until(|a| !a.terminals.visible);
    assert_eq!(h.app.workspace.shown_regions(), [Viewer]);
    h.click(1076., 725.);
    h.until(|a| a.settings.graph_visible);
    assert_eq!(h.app.workspace.shown_regions(), [Viewer, Graph]);
    h.app.workspace.terminals.terminate_all();
}

#[test]
fn header_picks_a_branch_and_a_linked_worktree() {
    let repo = fixture();
    let linked = tempfile::tempdir().unwrap();
    let path = linked.path().canonicalize().unwrap().join("linked");
    for args in [
        vec!["branch", "topic"],
        vec!["update-ref", "refs/remotes/origin/topic", "HEAD"],
        vec!["tag", "v1"],
        vec!["worktree", "add", "-qb", "linked", path.to_str().unwrap()],
    ] {
        assert!(
            Command::new("git")
                .current_dir(repo.path())
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.graph_visible = false;
    let mut h = Harness::new(settings);
    h.until(|a| a.projects.len() == 2 && a.git_graph.refs.len() == 5);
    h.click(47., 19.);
    h.step();
    assert!(h.app.workspace.tabs.list.is_some());
    h.snapshot("project-picker");
    let bar = difflens_ui::ui::Id::new("projects-scroll")
        .with("all")
        .with("bar");
    assert!(!(0..550).any(|x| h.app.state.hit_at(Point::new(x as f32, 100.)) == Some(bar)));
    h.key(Shortcut::new(cpui::Key::Escape));
    h.step();
    assert!(h.app.workspace.tabs.list.is_none());
    h.click(h.app.workspace.views.title_space.x - 36., 19.);
    h.step();
    h.snapshot("branch-picker");
    h.click(h.app.workspace.views.title_space.x - 36., 92.); // collapse local branches
    h.step();
    h.click(h.app.workspace.views.title_space.x - 36., 118.); // expand remote branches
    h.step();
    h.snapshot("branch-folded");
    // A non-contiguous, case-insensitive query finds local and remote branches.
    h.ctx.input.text.push_str("TpC");
    h.step();
    h.step();
    h.snapshot("branch-results");
    h.key(Shortcut::new(cpui::Key::Enter));
    h.until(|a| a.current_project().unwrap().branch_label() == "topic");
    h.click(h.app.workspace.views.title_space.x - 124., 19.);
    h.step();
    h.snapshot("worktree-picker");
    h.ctx.input.text.push_str("LkD");
    h.step();
    h.step();
    h.snapshot("worktree-search");
    h.key(Shortcut::new(cpui::Key::Enter));
    h.until(|a| a.current_project().unwrap().url == path && a.git_graph.project == a.selected);
    assert!(!h.app.workspace.settings.graph_visible);
}

#[test]
fn file_history_opens_in_graph_alongside_changes() {
    use difflens_ui::core::diff::Source;
    let repo = fixture();
    let mut settings = Settings::default();
    settings.graph_visible = false;
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    let id = h.app.workspace.selected.unwrap();
    h.app.workspace.show_history_of_path("lib.rs", id);
    h.until(|a| {
        !a.current_project().unwrap().commit_files.is_empty()
            && a.viewer
                .request
                .as_ref()
                .is_some_and(|r| matches!(r.source, Source::Commit { .. }))
            && !a.viewer.is_loading
    });
    assert!(h.app.workspace.settings.graph_visible);
    h.snapshot("file-history");
    h.click(1085., 530.);
    h.step();
    assert_eq!(
        h.app.workspace.settings.log_details,
        difflens_ui::app::settings::LogDetails::Message
    );
    h.click(990., 530.);
    h.step();
    assert_eq!(
        h.app.workspace.settings.log_details,
        difflens_ui::app::settings::LogDetails::All
    );
    h.click(365., 530.);
    h.ctx.input.text.push_str("no-matching-subject");
    h.step();
    assert_eq!(
        h.app.workspace.current_project().unwrap().log_query.text,
        "no-matching-subject"
    );
    h.until(|a| {
        a.current_project()
            .is_some_and(|p| p.commits.is_empty() && !p.is_loading_log)
    });
    h.key(Shortcut::new(cpui::Key::Escape));
    h.until(|a| {
        a.current_project()
            .is_some_and(|p| p.commits.len() == 1 && !p.commit_files.is_empty())
    });
    h.click(120., 117.);
    h.until(|a| {
        a.viewer
            .request
            .as_ref()
            .is_some_and(|r| matches!(r.source, Source::Worktree { .. }))
    });
    assert!(h.app.workspace.current_project().unwrap().history.is_some());
    h.app.workspace.run_command("view.history");
    h.step();
    assert!(!h.app.workspace.current_project().unwrap().scoped_history());
    h.app
        .workspace
        .set_layout(difflens_ui::layout::Preset::PreviewOnly);
    h.app.workspace.show_folder_history("src", id);
    h.step();
    assert!(!h.app.workspace.list_visible);
    assert!(h.app.workspace.settings.graph_visible);
}

#[test]
fn capped_graph_can_continue_in_the_same_panel() {
    use difflens_ui::app::git_graph::{MAX_COMMITS, PAGE_SIZE};
    use std::io::Write;
    use std::process::Stdio;
    let repo = fixture();
    // Create another branch past the graph limit in one Git process.
    let mut import = Command::new("git")
        .current_dir(repo.path())
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = import.stdin.take().unwrap();
    for index in 0..MAX_COMMITS {
        let date = 1_700_000_000 + index;
        writeln!(input, "commit refs/heads/long\ncommitter Test <test@example.org> {date} +0000\ndata 5\nhello\nM 100644 inline other.txt\ndata 5\n{index:05}").unwrap();
    }
    drop(input);
    assert!(import.wait().unwrap().success());
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|a| a.git_graph.rows.len() == PAGE_SIZE && !a.git_graph.is_loading);
    while h.app.workspace.git_graph.has_more {
        h.app.workspace.load_git_graph(false);
        h.until(|a| !a.git_graph.is_loading);
    }
    assert!(h.app.workspace.git_graph.is_capped);
    h.step();
    h.click(548., 693.);
    h.until(|a| {
        a.current_project()
            .is_some_and(|p| p.scoped_history() && !p.commit_files.is_empty())
    });
    assert!(h.app.workspace.settings.graph_visible);
    assert_eq!(h.app.workspace.popup, None);
    assert!(h.app.workspace.current_project().unwrap().log_all_branches);
    assert_eq!(
        h.app.workspace.current_project().unwrap().commits.len(),
        MAX_COMMITS + 1
    );
}

#[test]
fn footer_omits_commit_and_right_controls_open_their_panels() {
    use difflens_ui::app::ids;
    use difflens_ui::layout::Preset;
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    h.app.workspace.set_layout(Preset::PreviewOnly);
    h.step();
    h.click(211., 725.);
    h.step();
    assert!(!h.app.workspace.list_visible);
    h.key(Shortcut::command('k'));
    h.step();
    assert!(h.app.workspace.list_visible);
    assert_eq!(h.app.workspace.focus, Some(ids::commit_message()));
    assert!(!h.app.workspace.current_project().unwrap().is_committing);
    for (x, popup) in [(1018., Popup::Keymap), (988., Popup::Settings)] {
        h.click(x, 725.);
        h.step();
        assert_eq!(h.app.workspace.popup, Some(popup));
        if popup == Popup::Keymap {
            h.snapshot("keymap");
        }
        h.key(Shortcut::new(cpui::Key::Escape));
        h.step();
    }
}

#[test]
fn sync_buttons_grow_for_counts_and_shrink_when_up_to_date() {
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.appearance = difflens_ui::app::settings::Appearance::Light;
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0 && !a.git_graph.rows.is_empty());
    let right_edge = |h: &Harness| {
        let shot = h.target.snapshot();
        (0..400)
            .rev()
            .find(|&x| {
                (718..735).any(|y| {
                    let offset = y * shot.width as usize;
                    shot.pixels[offset + x] != shot.pixels[offset]
                })
            })
            .unwrap()
    };
    let base = right_edge(&h);
    let p = h.app.workspace.current_project_mut().unwrap();
    p.status.behind = 1234;
    p.status.ahead = 5678;
    h.step();
    h.snapshot("sync-counts");
    assert!(right_edge(&h) > base + 45);
    h.app.workspace.current_project_mut().unwrap().status.behind = 0;
    h.step();
    assert!(right_edge(&h) > base + 20);
    h.app.workspace.current_project_mut().unwrap().status.ahead = 0;
    h.step();
    assert_eq!(right_edge(&h), base);
}

#[test]
fn pull_progress_and_cancel_stay_in_the_pull_slot() {
    use difflens_ui::app::project::GitActivity;
    use difflens_ui::core::git::CancelToken;
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0 && a.git_graph.rows.len() == 1);
    h.snapshot("pull-idle");
    let token = CancelToken::new();
    let p = h.app.workspace.current_project_mut().unwrap();
    p.activity = Some(GitActivity::Pull);
    p.activity_cancel = Some(token.clone());
    h.step();
    h.step();
    h.snapshot("pull-progress");
    h.click(142., 725.);
    assert!(token.is_cancelled());
}

#[test]
fn status_pull_updates_a_clone_from_its_local_upstream() {
    use difflens_ui::app::project::GitActivity;
    use difflens_ui::core::git;
    let upstream = fixture();
    let clone = tempfile::tempdir().unwrap();
    let path = clone.path().canonicalize().unwrap();
    assert!(
        Command::new("git")
            .args(["clone", "--quiet", "--no-local"])
            .arg(upstream.path())
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("git")
            .current_dir(upstream.path())
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
                "commit",
                "-qam",
                "New greeting",
            ])
            .status()
            .unwrap()
            .success()
    );
    let mut settings = Settings::default();
    settings.projects.push(path.clone());
    let mut h = Harness::new(settings);
    h.until(|a| {
        a.current_project()
            .is_some_and(|p| p.status.upstream.is_some())
            && !a.git_graph.rows.is_empty()
    });
    h.click(28., 725.);
    h.until(|a| a.current_project().unwrap().status.behind == 1);
    h.snapshot("sync-behind");
    h.click(90., 725.);
    assert_eq!(
        h.app.workspace.current_project().unwrap().activity,
        Some(GitActivity::Pull)
    );
    h.until(|a| {
        let p = a.current_project().unwrap();
        p.activity.is_none() && p.status.behind == 0 && a.git_graph.rows.len() == 2
    });
    assert_eq!(
        fs::read(path.join("lib.rs")).unwrap(),
        fs::read(upstream.path().join("lib.rs")).unwrap()
    );
    // Push only to the temporary clone's local origin. Leave main free to update.
    git::run(upstream.path(), ["checkout", "-q", "--detach"]).unwrap();
    for branch in ["main", "topic"] {
        if branch == "topic" {
            git::run(&path, ["checkout", "-qb", "topic"]).unwrap();
        }
        git::run(
            &path,
            [
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.org",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
                "commit",
                "--allow-empty",
                "-qm",
                branch,
            ],
        )
        .unwrap();
        h.app.workspace.current_project_mut().unwrap().refresh();
        h.until(|a| {
            let status = &a.current_project().unwrap().status;
            status.branch.as_deref() == Some(branch) && status.ahead == 1
        });
        h.snapshot("sync-ahead");
        h.click(169., 725.);
        h.until(|a| a.popup == Some(Popup::Dialog));
        h.app.workspace.answer_dialog(true);
        h.until(|a| {
            let p = a.current_project().unwrap();
            p.activity.is_none() && p.status.ahead == 0 && p.status.upstream.is_some()
        });
        assert_eq!(
            git::run(&path, ["rev-parse", "HEAD"]).unwrap(),
            git::run(upstream.path(), ["rev-parse", branch]).unwrap()
        );
    }
    h.snapshot("sync-done");
}

#[test]
fn renders_repository_and_routes_shortcuts() {
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|app| app.viewer.hunk_count() > 0);
    assert_eq!(
        h.app.workspace.current_project().unwrap().changes().len(),
        1
    );
    h.snapshot("split");
    h.click(1080., 129.);
    h.ctx.input.text.push_str("编辑");
    h.step();
    h.key(Shortcut::command('s'));
    assert!(
        fs::read_to_string(repo.path().join("lib.rs"))
            .unwrap()
            .contains("编辑")
    );
    h.key(Shortcut::command('z'));
    h.key(Shortcut::command('s'));
    assert!(
        !fs::read_to_string(repo.path().join("lib.rs"))
            .unwrap()
            .contains("编辑")
    );
    h.key(Shortcut::command('v').alt());
    assert!(h.app.workspace.viewer.unified);
    h.step();
    h.snapshot("unified");
    h.key(Shortcut::command('p').shift());
    assert_eq!(h.app.workspace.popup, Some(Popup::QuickOpen));
    h.ctx.input.text.push_str("Git");
    h.step();
    assert_eq!(h.app.workspace.quick_open.field.text, "Git");
    h.key(Shortcut::new(cpui::Key::Escape));
    assert_eq!(h.app.workspace.popup, None);
    h.key(Shortcut::command(','));
    assert_eq!(h.app.workspace.popup, Some(Popup::Settings));
    h.step();
    h.snapshot("settings");
}
#[test]
fn welcomes_and_opens_ssh_dialog() {
    let mut h = Harness::new(Settings::default());
    h.step();
    h.step();
    h.snapshot("welcome");
    h.click(530., 475.);
    let dialog = h.app.workspace.dialog.as_ref().unwrap();
    assert_eq!(dialog.title, "Clone repository");
    let input = dialog.input.as_ref().unwrap();
    assert!((input.problem)("https://host/path/project.git").is_none());
    assert!((input.problem)("../project").is_some());
    h.key(Shortcut::new(cpui::Key::Escape));
    h.step();
    h.click(764., 475.);
    assert_eq!(h.app.workspace.popup, Some(Popup::Dialog));
}
#[test]
fn layout_handles_multibyte_clusters_tabs_and_newlines() {
    let fonts = cpui::FontSystem::new(&FontSet::default()).unwrap();
    let images = draw::Images::default();
    let backend = text::Typesetter {
        fonts: &fonts,
        images: &images,
        terminal: cpui::FontKind::Mono,
    };
    let style = TextStyle::new(Font::mono(14.));
    let layout = backend.layout(&TextRequest {
        text: "a\t中文\nxyz".into(),
        style,
        runs: vec![],
        bold_ranges: vec![],
    });
    assert_eq!(layout.line_count(), 2);
    assert!((layout.caret(2).x - 4. * backend.metrics(Font::mono(14.)).char_width).abs() < 0.1);
    for i in [0, 1, 2, 5, 8, 9, 10, 11, 12] {
        let c = layout.caret(i);
        assert_eq!(layout.hit_test(Point::new(c.x, c.top + 1.)), i);
    }
    assert_eq!(layout.range_rects(2..11).len(), 2);
}
#[test]
fn exports_markdown_as_pdf() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("page.pdf");
    let mut doc = difflens_ui::markdown::export::MarkdownExport::new(
        "# Demo\n\n$$x^2$$\n".into(),
        "demo.md".into(),
        None,
        None,
        None,
        13.,
        None,
    );
    pdf::write(&path, &mut doc).unwrap();
    let bytes = fs::read(path).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.4") && bytes.ends_with(b"%%EOF\n"));
    assert!(bytes.len() > 10000);
}

#[test]
fn commits_only_in_the_temporary_repository() {
    let repo = fixture();
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.org"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", ".git/disabled-hooks"),
    ] {
        assert!(
            Command::new("git")
                .current_dir(repo.path())
                .args(["config", "--local", key, value])
                .status()
                .unwrap()
                .success()
        );
    }
    let mut h = Harness::new(Settings::default());
    h.step();
    h.ctx
        .input
        .dropped
        .push(repo.path().canonicalize().unwrap());
    h.until(|app| app.viewer.hunk_count() > 0);
    h.click(110., 446.);
    h.ctx.input.text.push_str("Update greeting");
    h.step();
    assert_eq!(
        h.app
            .workspace
            .current_project()
            .unwrap()
            .commit_message
            .text,
        "Update greeting"
    );
    h.key(Shortcut::command(cpui::Key::Enter));
    h.until(|app| {
        app.current_project()
            .is_some_and(|p| p.changes().is_empty())
    });
    h.until(|app| {
        app.git_graph
            .rows
            .first()
            .is_some_and(|r| r.commit.subject == "Update greeting")
    });
    let message = Command::new("git")
        .current_dir(repo.path())
        .args(["log", "-1", "--format=%s"])
        .output()
        .unwrap()
        .stdout;
    assert_eq!(String::from_utf8_lossy(&message).trim(), "Update greeting");
}

#[test]
fn cpui_menu_uses_the_same_actions_as_the_keyboard() {
    let mut h = Harness::new(Settings::default());
    h.app.windows_chrome = true;
    h.step();
    h.click(h.app.workspace.views.title_space.x + 20., 19.);
    h.step();
    assert!(h.app.menu_open);
    h.snapshot("menu");
    h.click(h.app.workspace.views.title_space.x + 80., 78.);
    h.step();
    assert_eq!(h.app.workspace.popup, Some(Popup::Dialog));
}

#[test]
fn opens_markdown_and_switches_repository_tabs_and_history() {
    use difflens_ui::markdown::MarkdownMode;
    let (a, b) = (fixture(), fixture());
    fs::write(a.path().join("README.md"),"# DiffLens\n\n- [ ] Review\n\n$$x^2+y^2=z^2$$\n\n```mermaid\nflowchart LR\nA[Review] --> B[Commit]\n```\n").unwrap();
    let mut settings = Settings::default();
    settings.projects.extend([
        a.path().canonicalize().unwrap(),
        b.path().canonicalize().unwrap(),
    ]);
    settings.project_tabs = true;
    settings.appearance = difflens_ui::app::settings::Appearance::Light;
    let mut h = Harness::new(settings);
    h.until(|app| app.projects.len() == 2 && app.projects.iter().all(|p| !p.changes().is_empty()));
    let first = h.app.workspace.projects[0].id;
    h.app.workspace.open_file(first, "README.md".into(), None);
    h.until(|app| !app.viewer.is_loading && app.viewer.markdown_mode.is_some());
    h.app.workspace.set_markdown_mode(MarkdownMode::Rendered);
    h.step();
    h.step();
    assert!(h.app.workspace.viewer.markdown.is_some());
    h.snapshot("markdown");
    h.key(Shortcut::command('m').shift());
    assert_eq!(
        h.app.workspace.viewer.markdown_mode,
        Some(MarkdownMode::Split)
    );
    h.key(Shortcut::command(cpui::Key::PageDown));
    assert_ne!(h.app.workspace.selected, Some(first));
    h.app.workspace.toggle_git_graph();
    h.until(|app| !app.git_graph.rows.is_empty());
    assert_eq!(h.app.workspace.popup, Some(Popup::GitGraph));
    h.snapshot("graph");
}

#[test]
#[cfg(unix)]
fn terminal_executes_in_the_selected_worktree() {
    use difflens_ui::terminal::{Shell, ShellKind};
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|app| app.viewer.hunk_count() > 0);
    let id = h.app.workspace.selected.unwrap();
    let shell = Shell {
        program: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            "printf 'terminal ready\\n'; read answer; printf '%s' \"$answer\" > output.txt".into(),
        ],
        kind: ShellKind::Posix,
    };
    h.app
        .workspace
        .open_terminal_running(id, shell, false)
        .unwrap();
    h.until(|app| app.terminals.sessions.iter().any(|s| s.is_started));
    assert!(!h.app.workspace.terminals.sessions[0].has_ended);
    h.snapshot("terminal");
    h.ctx.input.text.push_str("from CPUI");
    h.step();
    h.key(Shortcut::new(cpui::Key::Enter));
    h.until(|_| repo.path().join("output.txt").exists());
    assert_eq!(
        fs::read_to_string(repo.path().join("output.txt")).unwrap(),
        "from CPUI"
    );
    h.app.workspace.terminals.terminate_all();
}

#[test]
fn folder_dialog_cancel_and_retry_delivers_one_project() {
    let repo = fixture();
    let mut h = Harness::new(Settings::default());
    h.step();
    for select in [false, true] {
        h.ctx.input.push_shortcut(Shortcut::command('n'));
        let out = h.ctx.frame(&mut h.target, &mut h.app);
        let (id, dialog) = out.file_dialog.expect("open system dialog");
        assert_eq!(dialog.kind, cpui::FileDialogKind::OpenFolder);
        let paths = if select {
            vec![repo.path().canonicalize().unwrap()]
        } else {
            vec![]
        };
        h.ctx.input.file_dialog = Some((id, paths));
        h.step();
        if !select {
            assert!(h.app.workspace.projects.is_empty());
        }
    }
    h.until(|app| app.viewer.hunk_count() > 0);
    assert_eq!(h.app.workspace.projects.len(), 1);
}

#[test]
fn swift_keymap_symbols_import_as_portable_bindings() {
    use difflens_ui::app::commands::Shortcut as Binding;
    for (mac, portable) in [
        ("⇧⌘O", "Ctrl+Shift+O"),
        ("⌥⌘→", "Ctrl+Alt+Right"),
        ("⌘↩", "Ctrl+Enter"),
    ] {
        assert_eq!(
            Binding::parse(mac).unwrap(),
            Binding::parse(portable).unwrap()
        );
    }
}

#[test]
fn dropping_a_file_keeps_the_pinned_tab_and_code_folds_are_reversible() {
    let repo = fixture();
    let root = repo.path().canonicalize().unwrap();
    let mut h = Harness::new(Settings::default());
    h.step();
    h.ctx.input.dropped.push(root.join("lib.rs"));
    h.until(|a| a.viewer.hunk_count() > 0);
    let id = h.app.workspace.selected.unwrap();
    h.app.workspace.pin_preview();
    fs::write(
        root.join("second.rs"),
        "fn second() {\n    let x = 1;\n    println!(\"{x}\");\n}\n",
    )
    .unwrap();
    h.app.workspace.open_file(id, "second.rs".into(), None);
    h.until(|a| !a.viewer.is_loading && a.can_step_viewer_tabs());
    let tabs = &h.app.workspace.current_project().unwrap().viewer_tabs;
    assert_eq!(tabs.len(), 2);
    assert!(tabs[0].pinned && !tabs[1].pinned);
    let active = difflens_ui::ui::Id::new("viewer-tab").with(tabs[1].id);
    for zoom in [Some(difflens_ui::layout::Region::Viewer), None] {
        h.double_click_viewer_title(active, zoom);
        assert_eq!(
            h.app.workspace.viewer.request.as_ref().unwrap().path,
            "second.rs"
        );
    }
    h.step();
    h.key(Shortcut::command('-').shift());
    assert!(!h.app.workspace.viewer.canvas.folded_blocks().is_empty());
    h.snapshot("folded-tabs");
    h.key(Shortcut::command('=').shift());
    assert!(h.app.workspace.viewer.canvas.folded_blocks().is_empty());
    h.key(Shortcut::new(cpui::Key::Tab).ctrl());
    h.until(|a| {
        a.viewer
            .request
            .as_ref()
            .is_some_and(|r| r.path == "lib.rs")
    });
    h.app.workspace.run_command("view.closeFile");
    h.until(|a| {
        a.viewer
            .request
            .as_ref()
            .is_some_and(|r| r.path == "second.rs")
    });
    assert!(!h.app.workspace.can_step_viewer_tabs());
}

#[test]
fn action_search_refreshes_and_git_flow_opens_in_the_current_project() {
    use difflens_ui::app::search::QuickItem;
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    h.key(Shortcut::command('p').shift());
    h.ctx.input.text.push_str("Git");
    h.step();
    let count = h.app.workspace.quick_open.items.len();
    h.ctx.input.text.push_str(" Flow");
    h.step();
    h.step();
    let items = &h.app.workspace.quick_open.items;
    assert!(count > items.len());
    assert!(items.iter().any(|i| matches!(
        i,
        QuickItem::Action {
            id: "git.flow.init",
            ..
        }
    )));
    h.snapshot("flow-actions");
    h.key(Shortcut::new(cpui::Key::Escape));
    h.app.workspace.run_command("git.flow.init");
    h.until(|a| a.popup == Some(Popup::Dialog));
    let dialog = h.app.workspace.dialog.as_ref().unwrap();
    assert_eq!(dialog.input.as_ref().unwrap().field.text, "main");
    assert_eq!(dialog.more_inputs.len(), 4);
    h.snapshot("git-flow");
    h.key(Shortcut::new(cpui::Key::Enter));
    h.until(|_| repo.path().join(".git/refs/heads/develop").is_file());
}

#[test]
fn cpui_exposes_the_api_dialog_and_hides_cli_review_in_api_mode() {
    let mut h = Harness::new(Settings::default());
    h.step();
    let app = &mut h.app.workspace;
    assert!(app.ai_web.as_ref().unwrap().post.is_some());
    app.edit_ai_api(None);
    assert!(app.dialog.as_ref().unwrap().more_inputs[0].field.masked);
    h.step();
    h.step();
    h.snapshot("ai-service");
    h.key(Shortcut::new(cpui::Key::Escape));
    let app = &mut h.app.workspace;
    app.settings.ai_api = Some(difflens_ui::ai_api::Endpoint {
        address: "http://localhost:11434/v1".into(),
        model: "test".into(),
    });
    app.use_ai_api();
    let commands = difflens_ui::app::commands::commands(app);
    assert!(commands.iter().any(|c| c.id == "git.generateMessage"));
    assert!(!commands.iter().any(|c| c.id == "git.reviewHead"));
}

#[test]
#[cfg(unix)]
fn project_script_runs_in_a_terminal_that_can_be_split_and_restored() {
    use difflens_ui::app::project_scripts::ProjectScript;
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.terminal_shell = Some("/bin/sh".into());
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    let id = h.app.workspace.selected.unwrap();
    h.app.workspace.run_command("term.editScripts");
    h.step();
    h.snapshot("scripts");
    h.key(Shortcut::new(cpui::Key::Escape));
    let job = ProjectScript::new("Check", "printf 'ok' > script-result");
    h.app.workspace.run_script(&job, id);
    h.until(|a| a.terminal_has_focus() && repo.path().join("script-result").is_file());
    assert_eq!(
        fs::read_to_string(repo.path().join("script-result")).unwrap(),
        "ok"
    );
    let tab = h.app.workspace.shown_tab().unwrap();
    h.app.workspace.toggle_maximized_terminal();
    h.until(|a| a.terminals.motion.is_none() && a.terminals.maximized);
    if cfg!(target_os = "macos") {
        h.key(Shortcut::command('d'));
        h.key(Shortcut::command('d').shift());
    } else {
        h.key(Shortcut::new('=').alt().shift());
        h.key(Shortcut::new('-').alt().shift());
    }
    h.until(|a| a.terminals.pane_rects.len() == 3);
    assert_eq!(h.app.workspace.terminals.panes_of(tab).len(), 3);
    let saved = h.app.workspace.terminal_tabs_to_save();
    assert_eq!(saved.len(), 1);
    for pane in h.app.workspace.terminals.panes_of(tab) {
        assert_eq!(pane.shell.program, "/bin/sh");
    }
    h.snapshot("terminal-panes");
    h.app.workspace.terminals.terminate_all();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.terminal_tabs = Some(saved);
    settings.terminal_visible = true;
    settings.terminal_shell = Some("/bin/sh".into());
    let mut restored = Harness::new(settings);
    restored.until(|a| a.terminals.pane_rects.len() == 3);
    assert_eq!(restored.app.workspace.terminal_tabs().len(), 1);
    restored.app.workspace.terminals.terminate_all();
}

#[test]
#[cfg(target_os = "macos")]
fn control_d_and_command_d_are_distinct_inside_a_terminal() {
    let mut input = cpui::Input::default();
    input.push_shortcut(Shortcut::new('d').ctrl());
    input.push_shortcut(Shortcut::command('d'));
    let events = input::InputState::default().events(&input, true, 0., true);
    assert!(matches!(
        &events[..],
        [
            ..,
            Event::TerminalKey {
                key: Key::Char('d'),
                ..
            },
            Event::Key {
                key: Key::Char('d'),
                ..
            }
        ]
    ));
}

#[test]
fn nerd_fonts_draw_the_prompt_icons_mono_cuts_first() {
    let installed = [
        "Segoe UI",
        "MesloLGM Nerd Font",
        "Cascadia Mono PL",
        "Hack NF",
        "MesloLGM Nerd Font Mono",
        "CaskaydiaCove NFM",
        "MesloLGM Nerd Font Propo",
        "Symbols Nerd Font Mono",
        "Cascadia Mono",
        "Consolas",
        "Nerdy Sans",
        "Info NFT",
    ];
    let order = text::ordered_icon_families(installed);
    assert_eq!(
        order,
        [
            "CaskaydiaCove NFM",
            "MesloLGM Nerd Font Mono",
            "Symbols Nerd Font Mono",
            "Hack NF",
            "MesloLGM Nerd Font",
            "MesloLGM Nerd Font Propo",
            "Cascadia Mono PL"
        ]
    );
    assert!(text::ordered_icon_families(["Consolas", "Cascadia Mono"]).is_empty());
}

#[test]
fn git_menu_lists_flow_actions_in_a_submenu() {
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.app.windows_chrome = true;
    h.until(|a| a.viewer.hunk_count() > 0);
    h.click(h.app.workspace.views.title_space.x + 221., 19.);
    h.step();
    assert!(h.app.menu_open);
    h.snapshot("git-menu");
    h.click(h.app.workspace.views.title_space.x + 397., 380.);
    h.step();
    h.snapshot("git-submenu");
    h.click(h.app.workspace.views.title_space.x + 510., 384.);
    h.until(|app| app.popup == Some(Popup::Dialog));
    assert_eq!(
        h.app.workspace.dialog.as_ref().unwrap().more_inputs.len(),
        4
    );
}

#[test]
fn generate_message_uses_the_local_service_and_populates_the_commit_box() {
    let service = mock_service::Service::start();
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.ai_api = Some(service.endpoint("/v1", "small-1"));
    settings.ai_uses_api = true;
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0 && a.projects[0].included_changes().len() == 1);
    h.app.workspace.run_command("git.generateMessage");
    h.until(|a| !a.projects[0].commit_message.text.is_empty());
    assert_eq!(
        h.app.workspace.projects[0].commit_message.text,
        "Add search ✓\n\n搜索"
    );
    h.snapshot("generated-message");
}

#[cfg(target_os = "macos")]
#[test]
fn mac_bindings_preserve_control_and_command_and_find_next() {
    use difflens_ui::app::commands::{Shortcut as Binding, commands};
    let left = Binding::parse("⌃⌘←").unwrap();
    assert_ne!(left, Binding::parse("⌘←").unwrap());
    assert_ne!(left, Binding::parse("⌃←").unwrap());
    assert_eq!(Binding::parse(&left.label()), Some(left));
    let app = Workspace::new(Settings::default());
    let list = commands(&app);
    for (id, label) in [
        ("nav.findNext", "⌘G"),
        ("nav.findPrevious", "⇧⌘G"),
        ("nav.line", "⌘L"),
        ("term.paneLeft", "⌃⌘←"),
        ("view.projects", "⌃⌘S"),
        ("nav.nextFileTab", "⌃⇥"),
        ("view.fontUp", "⌃⇧."),
        ("term.clear", "⌘K"),
    ] {
        assert_eq!(
            list.iter().find(|c| c.id == id).unwrap().shortcut,
            Binding::parse(label),
            "{id}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn mac_text_navigation_moves_by_word_line_and_document() {
    let mut h = Harness::new(Settings::default());
    h.step();
    h.key(Shortcut::command('p').shift());
    h.ctx.input.text.push_str("hello world");
    h.step();
    h.key(Shortcut::new(cpui::Key::Left).alt());
    assert_eq!(h.app.workspace.quick_open.field.caret, 6);
    h.key(Shortcut::command(cpui::Key::Left).shift());
    assert_eq!(h.app.workspace.quick_open.field.selection(), 0..6);
    h.key(Shortcut::command(cpui::Key::Down));
    assert_eq!(h.app.workspace.quick_open.field.caret, 11);
    h.key(Shortcut::new(cpui::Key::Backspace).alt());
    assert_eq!(h.app.workspace.quick_open.field.text, "hello ");
    h.key(Shortcut::command('z'));
    assert_eq!(h.app.workspace.quick_open.field.text, "hello world");
}

#[cfg(target_os = "macos")]
#[test]
fn mac_terminal_commands_target_the_focused_pane() {
    let repo = fixture();
    let mut settings = Settings::default();
    settings.terminal_shell = Some("/bin/sh".into());
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    h.key(Shortcut::command('t'));
    h.until(|a| a.terminal_has_focus());
    let original = h.app.workspace.shown_tab();
    h.key(Shortcut::command('t'));
    assert_eq!(h.app.workspace.terminal_tabs().len(), 2);
    h.key(Shortcut::new('1').alt());
    assert_eq!(h.app.workspace.shown_tab(), original);
    let left = h.app.workspace.shown_terminal();
    h.key(Shortcut::command('d'));
    h.until(|a| a.terminals.pane_rects.len() == 2);
    assert_ne!(left, h.app.workspace.shown_terminal());
    h.key(Shortcut::command(cpui::Key::Left).ctrl());
    assert_eq!(left, h.app.workspace.shown_terminal());
    h.key(Shortcut::command('w'));
    h.step();
    assert_eq!(h.app.workspace.terminals.sessions.len(), 2);
    assert_eq!(h.app.workspace.terminal_tabs().len(), 2);
    h.app.workspace.terminals.terminate_all();
}

#[test]
fn edit_menu_operates_on_the_field_that_had_focus() {
    let mut h = Harness::new(Settings::default());
    h.app.windows_chrome = true;
    h.step();
    h.key(Shortcut::command('p').shift());
    h.ctx.input.text.push_str("git");
    h.step();
    assert_eq!(h.app.workspace.quick_open.field.text, "git");
    h.click(h.app.workspace.views.title_space.x + 62., 19.);
    h.step();
    h.snapshot("edit-menu");
    h.click(h.app.workspace.views.title_space.x + 106., 49.);
    h.step();
    assert_eq!(h.app.workspace.popup, Some(Popup::QuickOpen));
    assert_eq!(h.app.workspace.quick_open.field.text, "");
    h.click(h.app.workspace.views.title_space.x + 62., 19.);
    h.step();
    h.click(h.app.workspace.views.title_space.x + 106., 74.);
    h.step();
    assert_eq!(h.app.workspace.quick_open.field.text, "git");
}

#[test]
fn pinch_only_resizes_the_code_under_the_pointer() {
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    let original = h.app.workspace.settings.font_size;
    for (x, expected) in [(40., 0.), (950., 1.)] {
        h.ctx.input.pinch = Some(cpui::Pinch {
            center: (x, 152.),
            factor: 1.22,
        });
        h.step();
        assert_eq!(h.app.workspace.settings.font_size, original + expected);
    }
    h.key(Shortcut::command('p').shift());
    h.ctx.input.pinch = Some(cpui::Pinch {
        center: (950., 152.),
        factor: 0.72,
    });
    h.step();
    assert_eq!(h.app.workspace.settings.font_size, original + 1.);
}

#[test]
#[cfg(target_os = "macos")]
fn window_shortcuts_use_cpui_and_follow_the_close_confirmation_path() {
    let mut h = Harness::new(Settings::default());
    h.step();
    assert!(
        menu::native::items(&h.app.workspace, false)
            .iter()
            .any(|i| i.id == "window.full")
    );
    for expected in [true, false] {
        h.ctx.input.push_shortcut(Shortcut::command('f').ctrl());
        let out = h.ctx.frame(&mut h.target, &mut h.app);
        assert_eq!(out.fullscreen, Some(expected));
        assert!(!h.app.workspace.viewer.find_visible);
    }
    h.ctx.input.push_shortcut(Shortcut::command('w'));
    let out = h.ctx.frame(&mut h.target, &mut h.app);
    assert!(out.request_close && !out.close_window);
}

#[test]
fn flow_menu_respects_custom_prefixes_and_pending_finishes() {
    use difflens_ui::core::git_flow::{GitFlow, Kind, Pending, State};
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    let app = &mut h.app.workspace;
    assert!(!app.can_finish_flow(Kind::Feature));
    let mut flow = GitFlow::new("main", "develop");
    flow.feature_prefix = "topic/".into();
    let p = app.current_project_mut().unwrap();
    p.flow_menu = Some(State {
        flow: Some(flow),
        pending: Some(Pending {
            branch: "release/1.0".into(),
            keep: false,
            tag_message: None,
        }),
        ..State::default()
    });
    p.status.branch = Some("topic/feature".into());
    assert!(app.can_finish_flow(Kind::Feature));
    assert!(app.can_finish_flow(Kind::Release));
    assert!(!app.can_finish_flow(Kind::Hotfix));
}

#[test]
fn reopening_an_existing_project_keeps_its_local_config() {
    use difflens_ui::core::git;
    let repo = fixture();
    let path = repo.path().canonicalize().unwrap();
    git::run(
        &path,
        ["config", "--local", "fetch.writeCommitGraph", "false"],
    )
    .unwrap();
    let config = path.join(".git/config");
    let original = fs::read(&config).unwrap();
    let mut settings = Settings::default();
    settings.projects.push(path.clone());
    let mut h = Harness::new(settings);
    h.until(|a| a.current_project().is_some_and(|p| p.has_loaded));
    h.app.workspace.add_projects(vec![path]);
    h.until(|a| !a.jobs.busy());
    assert_eq!(original, fs::read(config).unwrap());
}

#[test]
fn add_project_dialog_keeps_every_selected_repository() {
    let repos = [fixture(), fixture()];
    let mut h = Harness::new(Settings::default());
    h.step();
    h.app.workspace.present_add_project();
    let (id, _) = h.ctx.frame(&mut h.target, &mut h.app).file_dialog.unwrap();
    h.ctx.input.file_dialog = Some((
        id,
        repos
            .iter()
            .map(|r| r.path().canonicalize().unwrap())
            .collect(),
    ));
    h.step();
    h.until(|app| app.viewer.hunk_count() > 0);
    assert_eq!(h.app.workspace.projects.len(), 2);
    h.until(|app| app.projects.iter().all(|p| p.has_loaded));
    for repo in &repos {
        for key in ["gc.writeCommitGraph", "fetch.writeCommitGraph"] {
            let value = difflens_ui::core::git::run_string(
                repo.path(),
                ["config", "--local", "--get", key],
            )
            .unwrap();
            assert_eq!(value.trim(), "true");
        }
    }
}

#[test]
#[cfg(target_os = "macos")]
fn switch_font_families_without_reopening_the_viewer() {
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|app| app.viewer.hunk_count() > 0);
    let initial = h.app.workspace.viewer.canvas.font();
    h.app.workspace.choose_code_font(Some("Monaco".into()));
    h.app.workspace.choose_terminal_font(Some("Menlo".into()));
    h.step();
    assert_eq!(h.app.terminal, cpui::FontKind::Custom(0));
    assert_ne!(h.app.workspace.viewer.canvas.font(), initial);
    h.app.workspace.choose_terminal_font(None);
    h.app.workspace.choose_code_font(None);
    h.step();
    assert_eq!(h.app.workspace.viewer.canvas.font(), initial);
    assert!(h.app.workspace.viewer.hunk_count() > 0);
}

#[cfg(target_os = "macos")]
#[test]
fn mac_editor_command_arrows_and_delete_use_line_edges() {
    let repo = fixture();
    let path = repo.path().join("lib.rs");
    let original = fs::read_to_string(&path).unwrap();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    h.click(1080., 129.);
    h.key(Shortcut::command(cpui::Key::Up));
    h.key(Shortcut::command(cpui::Key::Right));
    h.key(Shortcut::command(cpui::Key::Backspace));
    h.key(Shortcut::command('s'));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        &original[original.find('\n').unwrap()..]
    );
    h.key(Shortcut::command('z'));
    h.key(Shortcut::command('s'));
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
}

#[test]
fn default_workspace_switches_between_orange_palettes() {
    use difflens_ui::app::settings::Appearance;
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|app| app.viewer.hunk_count() > 0 && app.git_graph.details.is_some());
    for (mode, name, accent) in [
        (Appearance::Light, "default-light", 0xB35017),
        (Appearance::Dark, "default-dark", 0xDA7C47),
    ] {
        h.app.workspace.settings.appearance = mode;
        h.step();
        h.step();
        h.snapshot(name);
        let shot = h.target.snapshot();
        assert!(shot.pixels.iter().any(|pixel| pixel & 0xFFFFFF == accent));
    }
}

#[test]
fn theme_picker_shows_both_default_palettes() {
    let mut h = Harness::new(Settings::default());
    h.step();
    h.key(Shortcut::command(','));
    h.app.workspace.settings_section = difflens_ui::app::settings::SettingsSection::Themes;
    h.step();
    h.step();
    assert_eq!(h.app.workspace.popup, Some(Popup::Settings));
    h.snapshot("themes");
}

#[test]
fn general_settings_do_not_scan_font_files() {
    let mut h = Harness::new(Settings::default());
    h.step();
    h.key(Shortcut::command(','));
    h.step();
    assert_eq!(h.app.workspace.popup, Some(Popup::Settings));
    assert!(h.app.workspace.font_choices.is_none());
    h.snapshot("settings-disabled-updates");
    h.app.workspace.settings_section = difflens_ui::app::settings::SettingsSection::Fonts;
    h.step();
    let (default, fonts) = h.app.workspace.font_choices.as_ref().unwrap();
    assert_eq!(default, platform::DEFAULT_MONO);
    #[cfg(target_os = "macos")]
    assert!(fonts.iter().any(|f| f == "Menlo"));
    assert!(fonts.windows(2).all(|pair| pair[0] < pair[1]));
}

#[cfg(target_os = "macos")]
#[test]
fn lightweight_icon_discovery_keeps_the_cpui_fallbacks() {
    let original = text::ordered_icon_families(
        cpui_render::installed_fonts()
            .iter()
            .map(|f| f.name.as_str()),
    );
    let names = platform::icon_families();
    for name in original {
        assert!(names.contains(&name), "missing {name}");
    }
    let (set, kind) = DiffLens::font_set(&Settings::default(), true);
    if !names.is_empty() {
        assert_eq!(kind, cpui::FontKind::Custom(0));
        let system = cpui::FontSystem::new(&set).unwrap();
        assert!(system.measure(cpui::Font::new(kind, 14.), "") > 0.);
    }
    assert!(macos::memory_mb() > 0.);
}

#[test]
fn unchanged_workspace_reuses_pixels_until_content_changes() {
    let mut h = Harness::new(Settings::default());
    for _ in 0..5 {
        h.step();
    }
    let before = h.target.snapshot().pixels.clone();
    let idle = h.ctx.frame(&mut h.target, &mut h.app);
    assert_eq!(idle.damaged, 0., "idle frame repainted");
    h.key(Shortcut::command('p').shift());
    assert!(h.target.snapshot().pixels != before);
    let previous = h.target.snapshot().pixels.clone();
    h.ctx.input.text.push_str("Git");
    h.step();
    assert!(h.target.snapshot().pixels != previous);
    h.key(Shortcut::new(cpui::Key::Escape));
    h.step();
    assert_eq!(h.app.workspace.popup, None);
}

#[test]
fn graph_detail_modes_share_the_search_row_and_keep_the_selected_commit() {
    use difflens_ui::app::settings::{Appearance, LogDetails};
    let repo = fixture();
    let mut settings = Settings::default();
    settings.appearance = Appearance::Light;
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|a| {
        a.git_graph
            .details
            .as_ref()
            .is_some_and(|d| d.branches.is_some())
    });
    let hash = h.app.workspace.git_graph.selected_commit_id.clone();
    h.app.workspace.git_graph.details.as_mut().unwrap().message =
        "Long commit message\n".repeat(30);
    h.step();
    for (x, mode, name) in [
        (1085., LogDetails::Message, "graph-message"),
        (1180., LogDetails::Files, "graph-files"),
        (990., LogDetails::All, "graph-all"),
    ] {
        h.click(x, 530.);
        h.step();
        assert_eq!(h.app.workspace.settings.log_details, mode);
        assert_eq!(h.app.workspace.git_graph.selected_commit_id, hash);
        h.snapshot(name);
    }
    h.app.workspace.toggle_git_graph();
    h.step();
    h.snapshot("expanded-details");
    h.click(1180., 135.);
    h.step();
    assert_eq!(h.app.workspace.settings.log_details, LogDetails::Files);
    h.click(1005., 196.);
    h.until(|a| a.popup.is_none() && a.viewer.request.as_ref().is_some_and(|r| {
        matches!(&r.source, difflens_ui::core::diff::Source::Commit { hash: id, .. } if Some(id) == hash.as_ref())
    }));
}

#[test]
fn graph_message_receives_wheel_over_selectable_text() {
    use difflens_ui::ui::Id;
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|a| {
        a.git_graph
            .details
            .as_ref()
            .is_some_and(|d| d.branches.is_some())
    });
    h.app.workspace.git_graph.details.as_mut().unwrap().message =
        "Long commit message\n".repeat(60);
    h.step();
    h.step();
    let id = Id::new("graph-details-scroll");
    for delta in [60., -60.] {
        h.ctx.input.pointer = Some((1000., 570.));
        h.ctx.input.scroll = delta;
        h.step();
        h.step();
        assert_eq!(h.app.workspace.views.scroll(id).offset, delta.max(0.));
    }
}

#[cfg(unix)]
#[test]
fn project_panels_follow_git_and_keep_shells_separate() {
    let first = fixture();
    let second = fixture();
    let path = second.path().join("lib.rs");
    let clean = "pub fn hello() {\n    println!(\"hello\");\n}\n";
    fs::write(&path, clean).unwrap();
    let mut settings = Settings::default();
    settings.projects.extend([
        first.path().canonicalize().unwrap(),
        second.path().canonicalize().unwrap(),
    ]);
    settings.terminal_shell = Some("/bin/sh".into());
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    let a = h.app.workspace.selected.unwrap();
    let b = h.app.workspace.projects[1].id;
    h.app.workspace.toggle_terminal();
    h.until(|a| a.terminal_has_focus());
    let shell = h.app.workspace.shown_terminal().unwrap();
    h.app.workspace.select(b);
    h.step();
    assert!(!h.app.workspace.terminals.visible);
    assert!(!h.app.workspace.list_visible);
    h.app.workspace.focus_commit_message();
    assert!(!h.app.workspace.list_visible);
    h.app.workspace.toggle_terminal();
    h.until(|a| a.terminal_has_focus());
    assert_ne!(h.app.workspace.shown_terminal(), Some(shell));
    assert_eq!(h.app.workspace.terminal_tabs().len(), 1);
    fs::write(&path, "changed").unwrap();
    h.app.workspace.refresh_current();
    h.until(|a| a.list_visible);
    fs::write(&path, clean).unwrap();
    h.app.workspace.refresh_current();
    h.until(|a| !a.list_visible);
    h.app.workspace.select(a);
    h.step();
    assert!(h.app.workspace.list_visible && h.app.workspace.terminals.visible);
    assert_eq!(h.app.workspace.shown_terminal(), Some(shell));
    assert_eq!(h.app.workspace.terminal_tabs_to_save().len(), 2);
    h.app.workspace.terminals.terminate_all();
}

#[test]
fn panel_shortcuts_toggle_independently_even_with_terminal_focus() {
    use difflens_ui::layout::Region::*;
    let repo = fixture();
    let mut settings = Settings::default();
    settings.layout = difflens_ui::layout::Preset::Columns;
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.appearance = difflens_ui::app::settings::Appearance::Light;
    #[cfg(unix)]
    {
        settings.terminal_shell = Some("/bin/sh".into());
    }
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0 && a.git_graph.details.is_some());
    h.key(Shortcut::command('5'));
    h.until(|a| a.terminal_has_focus() && !a.terminals.pane_rects.is_empty());
    h.snapshot("panels-light");
    let all = [Sidebar, List, Viewer, Graph, Terminal];
    for (key, region) in "12345".chars().zip(all) {
        h.app.workspace.focus_terminal();
        h.step();
        h.key(Shortcut::command(key));
        h.until(|a| !a.is_on(region));
        let rest: Vec<_> = all.into_iter().filter(|&r| r != region).collect();
        assert_eq!(h.app.workspace.shown_regions(), rest);
        h.key(Shortcut::command(key));
        h.until(|a| a.is_on(region));
        assert_eq!(h.app.workspace.shown_regions(), all);
    }
    h.key(Shortcut::command('0'));
    assert_eq!(h.app.workspace.shown_regions(), all);
    h.key(Shortcut::command('/'));
    h.step();
    assert_eq!(h.app.workspace.popup, Some(Popup::Keymap));
    h.snapshot("keymap-light");
    h.ctx.input.text.push_str("terminal");
    h.step();
    h.step();
    assert_eq!(h.app.workspace.keymap_filter.text, "terminal");
    h.snapshot("keymap-filtered");
    h.app.workspace.terminals.terminate_all();
}

#[test]
fn commit_draft_keeps_manual_scroll_until_editing_resumes() {
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    h.key(Shortcut::command('k'));
    h.ctx.input.text = "Review this change\n".repeat(50);
    h.step();
    h.step();
    let caret = h.app.state.ime_area.unwrap();
    h.ctx.input.pointer = Some((caret.x + 8., caret.y - 8.));
    h.ctx.input.scroll = -48.;
    h.step();
    let scrolled = h.app.state.ime_area.unwrap().y;
    assert!(scrolled > caret.y + 40.);
    h.step();
    assert_eq!(h.app.state.ime_area.unwrap().y, scrolled);
    h.ctx.input.text.push('x');
    h.step();
    assert_eq!(h.app.state.ime_area.unwrap().y, caret.y);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_shortcut_handles_full_width_comma_and_respects_rebinding() {
    let mut h = Harness::new(Settings::default());
    h.step();
    h.key(Shortcut::command('，'));
    assert_eq!(h.app.workspace.popup, Some(Popup::Settings));
    h.key(Shortcut::new(cpui::Key::Escape));
    h.app
        .workspace
        .settings
        .shortcuts
        .push(("app.settings".into(), "Ctrl+9".into()));
    h.key(Shortcut::command(','));
    assert_eq!(h.app.workspace.popup, None);
    h.key(Shortcut::command('9'));
    assert_eq!(h.app.workspace.popup, Some(Popup::Settings));
    h.app.workspace.settings.shortcuts.clear();
    h.app.workspace.present(Popup::Keymap);
    h.app.workspace.keymap_recording = Some("view.log");
    let entries = menu::native::items(&h.app.workspace, false);
    assert!(
        entries
            .iter()
            .any(|i| i.id == "app.settings" && i.shortcut.is_empty())
    );
    h.key(Shortcut::command(','));
    assert_eq!(h.app.workspace.popup, Some(Popup::Keymap));
}

#[cfg(target_os = "macos")]
#[test]
fn settings_shortcut_can_replace_a_context_menu() {
    use difflens_ui::app::MenuItem;
    let mut h = Harness::new(Settings::default());
    h.step();
    h.app
        .workspace
        .open_menu(Point::new(100., 100.), vec![MenuItem::new("Test", |_| {})]);
    h.step();
    h.key(Shortcut::command(','));
    assert_eq!(h.app.workspace.popup, Some(Popup::Settings));
    assert!(h.app.workspace.menu.is_none());
}

#[test]
fn picker_rows_leave_room_for_scrollbar_and_footer() {
    use difflens_ui::ui::Id;
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.prominent_scrollbars = true;
    let mut h = Harness::new(settings);
    h.until(|a| !a.git_graph.refs.is_empty());
    let branch = h.app.workspace.git_graph.refs[0].clone();
    for i in 1..20 {
        let mut item = branch.clone();
        item.name = format!("refs/heads/topic-{i}");
        item.short_name = format!("topic-{i}");
        item.is_head = false;
        h.app.workspace.git_graph.refs.push(item);
    }
    h.click(h.app.workspace.views.title_space.x - 36., 19.);
    h.step();
    h.snapshot("branch-scroll");
    let at = |x: i32, y: i32| h.app.state.hit_at(Point::new(x as f32, y as f32));
    let item = Id::new("branch-picker-item").with(&branch.name);
    let bar = Id::new("branch-picker-scroll").with("bar");
    let add = Id::new("picker-new").with("New Branch…");
    let x = h.app.workspace.views.title_space.x as i32;
    let y = (40..450).find(|&y| at(x, y) == Some(item)).unwrap() + 10;
    let end = (x..1240).rfind(|&x| at(x, y) == Some(item)).unwrap();
    let track = (x..1240).find(|&x| at(x, y) == Some(bar)).unwrap();
    let last = (40..500).rfind(|&y| at(track, y) == Some(bar)).unwrap();
    let footer = (40..500).find(|&y| at(x, y) == Some(add)).unwrap();
    assert!(track - end >= 4, "no gap between row and scrollbar");
    assert!(footer - last >= 10, "list touches the footer divider");
}

#[test]
fn panel_digits_zoom_one_panel_and_restore_hidden_panels_and_tabs() {
    use difflens_ui::layout::Region::*;
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.graph_visible = false;
    settings.dock_split = Some(false);
    #[cfg(unix)]
    {
        settings.terminal_shell = Some("/bin/sh".into());
    }
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    let original = h.app.workspace.shown_regions();
    let sizes = h.app.workspace.settings.sizes;
    for (key, panel) in "12345"
        .chars()
        .zip([Sidebar, List, Viewer, Graph, Terminal])
    {
        h.zoom_panel(key);
        assert_eq!(h.app.workspace.shown_regions(), [panel]);
        assert_eq!(h.app.workspace.keyboard_region(), Some(panel));
        assert!(!h.app.workspace.settings.graph_visible);
        assert!(!h.app.workspace.settings.terminal_visible);
        h.zoom_panel(key);
        assert_eq!(h.app.workspace.shown_regions(), original);
        assert_eq!(h.app.workspace.settings.sizes, sizes);
        assert!(!h.app.workspace.files_tab);
    }
    let session = h.app.workspace.shown_terminal().unwrap();
    h.ctx.input.command = true;
    h.key(Shortcut::command('5'));
    h.ctx.input.command = false;
    h.step();
    h.until(|a| a.terminal_has_focus());
    assert_eq!(h.app.workspace.shown_terminal(), Some(session));
    let original = h.app.workspace.shown_regions();
    h.zoom_panel('4');
    assert_eq!(h.app.workspace.shown_regions(), [Graph]);
    h.zoom_panel('4');
    assert_eq!(h.app.workspace.shown_regions(), original);
    assert!(h.app.workspace.terminal_has_focus());
    h.app.workspace.terminals.terminate_all();
}

#[test]
fn project_switch_keeps_zoom_and_restores_the_destination_layout() {
    use difflens_ui::layout::Region::*;
    let first = fixture();
    let second = fixture();
    let mut settings = Settings::default();
    settings.projects.extend([
        first.path().canonicalize().unwrap(),
        second.path().canonicalize().unwrap(),
    ]);
    settings.graph_visible = false;
    #[cfg(unix)]
    {
        settings.terminal_shell = Some("/bin/sh".into());
    }
    let mut h = Harness::new(settings);
    h.until(|a| {
        a.viewer.hunk_count() > 0 && a.projects.iter().all(|p| !p.changed_files().is_empty())
    });
    let first_id = h.app.workspace.selected.unwrap();
    let second_id = h.app.workspace.projects[1].id;
    let original = h.app.workspace.shown_regions();
    let sizes = h.app.workspace.settings.sizes;
    for (key, panel) in "12345"
        .chars()
        .zip([Sidebar, List, Viewer, Graph, Terminal])
    {
        h.zoom_panel(key);
        assert_eq!(h.app.workspace.shown_regions(), [panel]);
        let shell = h.app.workspace.shown_terminal();
        h.app.workspace.select_project_offset(1);
        h.step();
        assert_eq!(h.app.workspace.selected, Some(second_id));
        assert_eq!(h.app.workspace.shown_regions(), [panel]);
        assert_eq!(h.app.workspace.keyboard_region(), Some(panel));
        if panel == Terminal {
            assert!(h.app.workspace.shown_terminal().is_some());
            assert_ne!(h.app.workspace.shown_terminal(), shell);
            assert!(!h.app.workspace.settings.terminal_visible);
        }
        h.zoom_panel(key);
        assert_eq!(h.app.workspace.shown_regions(), original);
        assert_eq!(h.app.workspace.settings.sizes, sizes);
        h.zoom_panel(key);
        h.click(47., 19.);
        h.step();
        let row = difflens_ui::ui::Id::new("project-row").with(first_id);
        let y = (60..240)
            .find(|&y| h.app.state.hit_at(Point::new(100., y as f32)) == Some(row))
            .expect("first project in the project picker");
        h.click(100., y as f32 + 8.);
        h.step();
        assert_eq!(h.app.workspace.selected, Some(first_id));
        assert_eq!(h.app.workspace.shown_regions(), [panel]);
        assert_eq!(h.app.workspace.keyboard_region(), Some(panel));
        assert_eq!(h.app.workspace.shown_terminal(), shell);
        h.zoom_panel(key);
        assert_eq!(h.app.workspace.shown_regions(), original);
    }
    h.app.workspace.terminals.terminate_all();
}

#[test]
fn zoom_survives_a_clean_project_and_ends_when_the_last_project_closes() {
    use difflens_ui::layout::Region::*;
    let first = fixture();
    let second = fixture();
    fs::write(
        second.path().join("lib.rs"),
        "pub fn hello() {\n    println!(\"hello\");\n}\n",
    )
    .unwrap();
    let mut settings = Settings::default();
    settings.projects.extend([
        first.path().canonicalize().unwrap(),
        second.path().canonicalize().unwrap(),
    ]);
    #[cfg(unix)]
    {
        settings.terminal_shell = Some("/bin/sh".into());
    }
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    let a = h.app.workspace.selected.unwrap();
    let b = h.app.workspace.projects[1].id;
    h.app.workspace.focus_terminal();
    h.until(|a| a.terminal_has_focus());
    let shell = h.app.workspace.shown_terminal();
    h.zoom_panel('2');
    h.app.workspace.select(b);
    h.step();
    assert_eq!(h.app.workspace.shown_regions(), [List]);
    h.zoom_panel('2');
    assert!(!h.app.workspace.list_visible);
    assert!(!h.app.workspace.terminals.visible);
    h.zoom_panel('5');
    h.app.workspace.select(a);
    h.step();
    assert_eq!(h.app.workspace.shown_regions(), [Terminal]);
    assert_eq!(h.app.workspace.shown_terminal(), shell);
    h.zoom_panel('5');
    assert!(h.app.workspace.terminals.visible);
    h.zoom_panel('4');
    h.app.workspace.remove_project(b);
    h.app.workspace.remove_project(a);
    h.step();
    assert_eq!(h.app.workspace.maximized_panel(), None);
    assert!(h.app.workspace.shown_regions().contains(&Viewer));
}

#[test]
fn standalone_files_header_merges_back_into_the_files_tab() {
    use difflens_ui::{layout::Preset, ui::Id};
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.layout = Preset::Columns;
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    h.snapshot("files-header");
    let files = h.header_x(Id::new("tab").with("Files"));
    let filter = h.header_x(Id::new("tree-filter"));
    let locate = h.header_x(Id::new("tree-locate"));
    let merge = h.header_x(Id::new("combine-navigation"));
    assert!(files < filter && filter < locate && locate < merge);
    assert!(
        !(78..150).any(
            |y| h.app.state.hit_at(Point::new(35., y as f32)) == Some(Id::new("tree-path-bar"))
        )
    );
    h.click(merge, 58.);
    h.step();
    assert!(h.app.workspace.combined_sidebar && h.app.workspace.files_tab);
    assert_eq!(h.app.workspace.settings.layout, Preset::Combined);
    let split = h.header_x(Id::new("separate-navigation"));
    assert!(h.header_x(Id::new("tree-locate")) < split);
    h.target = Offscreen::new(760., 540., 1.).unwrap();
    h.step();
    h.step();
    h.snapshot("files-narrow");
    let filter = h.header_x(Id::new("tree-search"));
    let more = h.header_x(Id::new("tree-options"));
    let split = h.header_x(Id::new("separate-navigation"));
    assert!(filter < more && more < split);
    h.click(filter, 58.);
    h.ctx.input.text.push_str("lib");
    h.step();
    assert_eq!(
        h.app.workspace.current_project().unwrap().tree_filter.text,
        "lib"
    );
    h.click(split, 58.);
    h.step();
    assert_eq!(h.app.workspace.settings.layout, Preset::Columns);
}

#[test]
fn panel_double_clicks_work_in_both_layouts_and_the_status_bar() {
    use difflens_ui::layout::{Preset, Region::*};
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    #[cfg(unix)]
    {
        settings.terminal_shell = Some("/bin/sh".into());
    }
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0 && !a.git_graph.rows.is_empty());
    let double = |h: &mut Harness, x, y| {
        h.click(x, y);
        h.click(x, y);
        h.step();
    };
    for preset in [Preset::Combined, Preset::Columns] {
        h.app.workspace.set_layout(preset);
        h.step();
        h.step();
        let original = h.app.workspace.shown_regions();
        let changes_x = if preset == Preset::Columns { 331. } else { 88. };
        for (panel, x, y) in [
            (Sidebar, 28., 58.),
            (List, changes_x, 58.),
            (Graph, 1076., 725.),
            (Terminal, 1162., 725.),
        ] {
            double(&mut h, x, y);
            assert_eq!(h.app.workspace.shown_regions(), [panel]);
            assert!(h.app.workspace.panel_active(panel));
            let restore_x = if panel == List && preset == Preset::Columns {
                33.
            } else {
                x
            };
            double(&mut h, restore_x, y);
            assert_eq!(h.app.workspace.shown_regions(), original);
            assert_eq!(h.app.workspace.settings.layout, preset);
            assert!(!h.app.workspace.files_tab);
        }
    }
    h.app.workspace.terminals.terminate_all();
}

#[test]
fn single_panel_keys_reveal_other_panels_from_zoom_and_follow_rebindings() {
    use difflens_ui::layout::Region::*;
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.graph_visible = false;
    settings
        .shortcuts
        .push(("view.log".into(), "Ctrl+9".into()));
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    h.ctx.input.command = true;
    h.key(Shortcut::command('1'));
    h.key(Shortcut::command('1'));
    assert_eq!(h.app.workspace.shown_regions(), [Sidebar]);
    h.ctx.input.command = false;
    h.key(Shortcut::command('9'));
    h.until(|a| a.panel_active(Graph));
    h.ctx.input.command = true;
    h.key(Shortcut::command('9'));
    h.key(Shortcut::command('9'));
    assert_eq!(h.app.workspace.shown_regions(), [Graph]);
    h.ctx.input.command = false;
    h.key(Shortcut::command('2'));
    h.step();
    assert!(h.app.workspace.panel_active(List));
    assert!(h.app.workspace.panel_active(Graph));
    h.key(Shortcut::command('4'));
    assert!(h.app.workspace.panel_active(Graph));
}

#[test]
fn dock_singles_wait_100ms_and_viewer_path_toggles_zoom() {
    use difflens_ui::{layout::Region::*, ui::Id};
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.graph_visible = false;
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    let original = h.app.workspace.shown_regions();
    let start = Instant::now();
    h.ctx.input.command = true;
    h.key(Shortcut::command('4'));
    assert!(!h.app.workspace.panel_active(Graph));
    h.ctx.input.command = false;
    h.step();
    assert!(!h.app.workspace.panel_active(Graph));
    h.until(|a| a.panel_active(Graph));
    assert!(start.elapsed() >= std::time::Duration::from_millis(100));
    let start = Instant::now();
    h.click(1080., 725.);
    assert!(h.app.workspace.panel_active(Graph));
    h.until(|a| !a.panel_active(Graph));
    assert!(start.elapsed() >= std::time::Duration::from_millis(100));
    assert_eq!(h.app.workspace.shown_regions(), original);
    for zoom in [Some(Viewer), None] {
        h.double_click_viewer_title(Id::new("viewer-path"), zoom);
    }
    h.app.workspace.close_viewer_file();
    h.until(|a| a.viewer.request.is_none());
    for zoom in [Some(Viewer), None] {
        h.double_click_viewer_title(Id::new("viewer-project"), zoom);
    }
    assert_eq!(h.app.workspace.shown_regions(), original);
}

#[test]
fn explicit_columns_survive_hiding_both_navigation_panels() {
    use difflens_ui::layout::{Preset, Region::*};
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.layout = Preset::Columns;
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    for (close, open) in [("21", "21"), ("12", "12"), ("21", "12"), ("12", "21")] {
        for key in close.chars() {
            h.key(Shortcut::command(key));
            h.step();
        }
        assert!(!h.app.workspace.sidebar_visible && !h.app.workspace.list_visible);
        for key in open.chars() {
            h.key(Shortcut::command(key));
            h.step();
        }
        assert_eq!(h.app.workspace.settings.layout, Preset::Columns);
        assert!(!h.app.workspace.combined_sidebar);
        assert!(h.app.workspace.panel_active(Sidebar) && h.app.workspace.panel_active(List));
    }
}

#[test]
fn file_toolbar_spacing_search_and_recursive_expand() {
    use difflens_ui::ui::Id;
    let repo = fixture();
    for path in ["src/nested/a.rs", "src/b.rs", "docs/sub/file.md"] {
        let file = repo.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "content").unwrap();
    }
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    settings.show_ignored_files = true;
    settings.follow_file = true;
    settings.combined_width = Some(360.);
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0);
    h.click(28., 58.);
    h.until(|a| a.current_project().unwrap().tree_index().is_some());
    let mut end = 0;
    for id in [
        "tree-filter",
        "tree-ignored",
        "tree-locate",
        "tree-collapse",
        "separate-navigation",
    ] {
        let matches = |&x: &i32| h.app.state.hit_at(Point::new(x as f32, 58.)) == Some(Id::new(id));
        let start = (0..400).find(matches).unwrap();
        assert!(start - end >= 5, "missing gap before {id}");
        end = (0..400).rfind(matches).unwrap();
    }
    h.snapshot("files-spaced");
    let x = h.header_x(Id::new("tree-collapse"));
    for expand in [true, false, true] {
        h.click(x, 58.);
        h.step();
        let rows = h.app.workspace.current_project().unwrap().tree_rows();
        assert_eq!(rows.iter().any(|r| r.path == "src/nested/a.rs"), expand);
        assert_eq!(rows.iter().any(|r| r.path == "docs/sub/file.md"), expand);
    }
    h.app.workspace.settings.combined_width = Some(284.);
    h.step();
    h.snapshot("files-buttons");
    h.click(h.header_x(Id::new("tree-search")), 58.);
    h.step();
    assert_eq!(h.app.workspace.focus, Some(Id::new("tree-filter")));
    h.ctx.input.text.push_str("nested");
    h.step();
    h.app.workspace.settings.combined_width = Some(390.);
    h.step();
    h.header_x(Id::new("tree-filter"));
    assert_eq!(
        h.app.workspace.current_project().unwrap().tree_filter.text,
        "nested"
    );
}

#[test]
fn double_click_keeps_the_outgoing_dock_visible_until_zoom() {
    use difflens_ui::{layout::Region::*, ui::Id};
    let repo = fixture();
    let mut settings = Settings::default();
    settings.projects.push(repo.path().canonicalize().unwrap());
    #[cfg(unix)]
    {
        settings.terminal_shell = Some("/bin/sh".into());
    }
    let mut h = Harness::new(settings);
    h.until(|a| a.viewer.hunk_count() > 0 && !a.git_graph.rows.is_empty());
    let search = Point::new(500., 530.);
    assert_eq!(h.app.state.hit_at(search), Some(Id::new("graph-search")));
    h.click(1076., 725.);
    assert!(h.app.workspace.panel_active(Graph));
    h.step();
    assert_eq!(h.app.state.hit_at(search), Some(Id::new("graph-search")));
    h.click(1076., 725.);
    h.step();
    assert_eq!(h.app.workspace.shown_regions(), [Graph]);
    h.key(Shortcut::command('5'));
    assert_eq!(h.app.workspace.shown_regions(), [Graph]);
    assert!(h.app.workspace.shown_terminal().is_none());
    h.until(|a| a.terminal_has_focus() && !a.terminals.pane_rects.is_empty());
    let pane = h.app.workspace.terminals.pane_rects[0];
    h.click(1162., 725.);
    assert!(h.app.workspace.panel_active(Terminal));
    h.step();
    assert_eq!(h.app.workspace.terminals.pane_rects.first(), Some(&pane));
    h.click(1162., 725.);
    h.step();
    assert_eq!(h.app.workspace.shown_regions(), [Terminal]);
    assert_eq!(h.app.workspace.terminals.pane_rects[0].0, pane.0);
    h.app.workspace.terminals.terminate_all();
}

#[test]
fn updates_cannot_be_invoked_or_rebound() {
    use difflens_ui::app::{
        commands,
        search::{QuickItem, QuickOpenMode},
    };
    let mut settings = Settings::default();
    settings
        .shortcuts
        .push(("help.updates".into(), "Ctrl+9".into()));
    let mut h = Harness::new(settings);
    h.step();
    assert!(
        !commands::commands(&h.app.workspace)
            .iter()
            .any(|cmd| cmd.id == "help.updates")
    );
    h.key(Shortcut::command('9'));
    h.app.workspace.run_command("help.updates");
    assert!(h.app.workspace.popup.is_none() && h.app.workspace.toast.is_none());
    assert!(
        !h.app
            .workspace
            .settings
            .recent_actions
            .iter()
            .any(|id| id == "help.updates")
    );
    h.app.workspace.show_quick_open(QuickOpenMode::Actions);
    h.step();
    assert!(
        !h.app.workspace.quick_open.items.iter().any(|item| matches!(
            item,
            QuickItem::Action {
                id: "help.updates",
                ..
            }
        ))
    );
}
