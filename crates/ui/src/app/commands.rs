//! Every user-invocable action in one table, which feeds the keyboard, Find Action and the keymap reference, so a
//! shortcut can never be documented one way and bound another. The primary modifier is Command on macOS and Ctrl on Windows.

use crate::layout::{Preset, Region};
use std::time::{Duration, Instant};

use super::git_flow::{finish_title, start_title};
use super::project::ProjectTab;
use super::search::QuickOpenMode;
use super::{ids, App, Popup};
use crate::core::git_flow::Kind;
use crate::core::lang::l;
use crate::icons::Icon;
use crate::input::{Event, Key, Modifiers};
use crate::pane_tree::{PaneAxis, PaneDirection};
use crate::ui::Ui;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    File,
    View,
    Navigate,
    Git,
    Terminal,
}

impl Group {
    pub const ALL: [Group; 5] = [Group::File, Group::View, Group::Navigate, Group::Git, Group::Terminal];

    pub fn title(self) -> String {
        match self {
            Group::File => l("File", "文件"),
            Group::View => l("View", "视图"),
            Group::Navigate => l("Navigate", "导航"),
            Group::Git => "Git".into(),
            Group::Terminal => l("Terminal", "终端"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub key: Key,
    pub mods: Modifiers,
}

impl Shortcut {
    pub fn label(&self) -> String {
        let mut out = String::new();
        if self.mods.mac_control {
            out.push_str("MacControl+");
        }
        if self.mods.ctrl {
            out.push_str("Ctrl+");
        }
        if self.mods.alt {
            out.push_str("Alt+");
        }
        if self.mods.shift {
            out.push_str("Shift+");
        }
        out.push_str(&key_name(self.key));
        out
    }

    /// Display and export macOS shortcuts with the same symbols as the original keymap.
    pub fn display(&self) -> String {
        if !cfg!(target_os = "macos") { return self.label(); }
        let mut out = String::new();
        for (enabled, sign) in [(self.mods.mac_control, '⌃'), (self.mods.alt, '⌥'), (self.mods.shift, '⇧'), (self.mods.ctrl, '⌘')] {
            if enabled { out.push(sign); }
        }
        match self.key {
            Key::Tab => out.push('⇥'), Key::Enter => out.push('↩'), Key::Escape => out.push('⎋'),
            Key::Backspace => out.push('⌫'), Key::Delete => out.push('⌦'), Key::Home => out.push('↖'),
            Key::End => out.push('↘'), Key::PageUp => out.push('⇞'), Key::PageDown => out.push('⇟'),
            key => out.push_str(&key_name(key)),
        }
        out
    }

    /// The shortcut a label names, as `label` writes it: "Ctrl+Shift+K", "F4", "Alt+←", "Ctrl++" (#74).
    pub fn parse(text: &str) -> Option<Shortcut> {
        let text = text.trim();
        // Swift DiffLens exports shortcut symbols, while the Rust edition uses Ctrl+Alt+…
        if text.starts_with(['⌘', '⌥', '⇧', '⌃']) {
            let key = text.trim_start_matches(['⌘', '⌥', '⇧', '⌃']);
            let prefix = &text[..text.len()-key.len()];
            let physical = cfg!(target_os = "macos") && prefix.contains('⌃');
            let mut mods = mods(prefix.contains('⌘') || (!physical && prefix.contains('⌃')), prefix.contains('⌥'), prefix.contains('⇧'));
            mods.mac_control = physical;
            let key = key_named(if key == "+" { key } else { key.trim_start_matches('+') })?;
            return Some(Shortcut { key, mods });
        }
        let (front, key) = match text.strip_suffix('+') {
            Some(rest) if rest.is_empty() || rest.ends_with('+') => (rest.strip_suffix('+').unwrap_or(""), "+"),
            _ => text.rsplit_once('+').unwrap_or(("", text)),
        };
        let mut mods = NONE;
        for part in front.split('+').filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => mods.ctrl = true,
                "maccontrol" if cfg!(target_os = "macos") => mods.mac_control = true,
                "maccontrol" => mods.ctrl = true,
                "alt" => mods.alt = true,
                "shift" => mods.shift = true,
                _ => return None,
            }
        }
        Some(Shortcut { key: key_named(key)?, mods })
    }
}

/// The key `key_name` names, also by its English name ("Left").
pub fn key_named(name: &str) -> Option<Key> {
    let key = match name {
        "↖" => Key::Home, "↘" => Key::End, "↩" => Key::Enter, "⇥" => Key::Tab,
        "⌫" => Key::Backspace, "⌦" => Key::Delete, "⎋" => Key::Escape, "⇞" => Key::PageUp, "⇟" => Key::PageDown,
        "Enter" => Key::Enter,
        "Esc" | "Escape" => Key::Escape,
        "Tab" => Key::Tab,
        "Backspace" => Key::Backspace,
        "Delete" | "Del" => Key::Delete,
        "Insert" | "Ins" => Key::Insert,
        "←" | "Left" => Key::Left,
        "→" | "Right" => Key::Right,
        "↑" | "Up" => Key::Up,
        "↓" | "Down" => Key::Down,
        "Home" => Key::Home,
        "End" => Key::End,
        "PgUp" | "PageUp" => Key::PageUp,
        "PgDn" | "PageDown" => Key::PageDown,
        "Space" => Key::Space,
        _ => {
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if !c.is_whitespace() => Key::Char(c.to_ascii_lowercase()),
                (Some('F' | 'f'), Some(_)) => match name[1..].parse::<u8>() {
                    Ok(n @ 1..=24) => Key::F(n),
                    _ => return None,
                },
                _ => return None,
            }
        }
    };
    Some(key)
}

pub fn key_name(key: Key) -> String {
    match key {
        Key::Enter => "Enter".into(),
        Key::Escape => "Esc".into(),
        Key::Tab => "Tab".into(),
        Key::Backspace => "Backspace".into(),
        Key::Delete => "Delete".into(),
        Key::Insert => "Insert".into(),
        Key::Left => "←".into(),
        Key::Right => "→".into(),
        Key::Up => "↑".into(),
        Key::Down => "↓".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::PageUp => "PgUp".into(),
        Key::PageDown => "PgDn".into(),
        Key::Space => "Space".into(),
        Key::Shift => "Shift".into(),
        Key::Char(c) => c.to_ascii_uppercase().to_string(),
        Key::F(n) => format!("F{n}"),
    }
}

/// "Git Flow: Start Feature…", as Find Action and the keymap list it (#116).
fn flow_title(title: String) -> String {
    format!("Git Flow{}{title}", l(": ", "："))
}

pub struct Command {
    pub id: &'static str,
    pub title: String,
    pub icon: Icon,
    pub group: Group,
    pub shortcut: Option<Shortcut>,
    /// A second key for the same thing (F5 beside Ctrl+R), bound but not shown.
    pub also: Option<Shortcut>,
    /// Shown instead of the shortcut's own label, for keys handled elsewhere (double Shift, Delete in a list).
    pub label: Option<String>,
    pub separator_before: bool,
    /// Its key counts only while a terminal has the keyboard, and there comes before the program's and any other
    /// command's (the panes', #121).
    pub in_terminal: bool,
    pub action: fn(&mut App),
}

impl Command {
    fn new(id: &'static str, title: String, icon: Icon, group: Group, action: fn(&mut App)) -> Self {
        Command { id, title, icon, group, shortcut: None, also: None, label: None, separator_before: false, in_terminal: false, action }
    }

    fn key(mut self, key: Key, mods: Modifiers) -> Self {
        self.shortcut = Some(Shortcut { key, mods });
        self
    }

    fn also(mut self, key: Key, mods: Modifiers) -> Self {
        self.also = Some(Shortcut { key, mods });
        self
    }

    fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    fn sep(mut self) -> Self {
        self.separator_before = true;
        self
    }

    fn in_terminal(mut self) -> Self {
        self.in_terminal = true;
        self
    }

    pub fn shortcut_label(&self) -> String {
        if let Some(label) = &self.label {
            return Shortcut::parse(label).map_or_else(|| label.clone(), |s| s.display());
        }
        self.shortcut.map(|s| s.display()).unwrap_or_default()
    }

    #[cfg(test)]
    pub fn for_test(id: &'static str, shortcut: Option<Shortcut>) -> Self {
        Command { shortcut, ..Command::new(id, String::new(), Icon::Settings, Group::File, |_| {}) }
    }

    /// Its keys are handled outside the table (double Shift, Delete in a list), so they can't be changed (#74).
    pub fn fixed(&self) -> bool {
        self.label.is_some()
    }

    pub fn matches(&self, key: Key, mods: Modifiers) -> bool {
        let hit = |s: &Option<Shortcut>| s.is_some_and(|s| s.key == key && s.mods == mods);
        hit(&self.shortcut) || hit(&self.also)
    }
}

const fn mods(ctrl: bool, alt: bool, shift: bool) -> Modifiers {
    Modifiers { ctrl, shift, alt, mac_control: false }
}

const CTRL: Modifiers = mods(true, false, false);
const ALT: Modifiers = mods(false, true, false);
const SHIFT: Modifiers = mods(false, false, true);
const CTRL_SHIFT: Modifiers = mods(true, false, true);
const CTRL_ALT: Modifiers = mods(true, true, false);
const ALT_SHIFT: Modifiers = mods(false, true, true);
const CTRL_ALT_SHIFT: Modifiers = mods(true, true, true);
const NONE: Modifiers = mods(false, false, false);

/// Every command, in menu order.
fn layout_title(preset: Preset) -> String {
    l("Layout: ", "布局：") + &preset.title()
}

/// Every command, with the user's own shortcuts (#74) in place of the defaults.
pub fn commands(app: &App) -> Vec<Command> {
    let mut list = default_commands(app);
    super::keymap::apply_shortcuts(&mut list, &app.settings.shortcuts);
    list
}

/// Every command with its default shortcut.
pub fn default_commands(app: &App) -> Vec<Command> {
    use Group::*;
    use Key::{Char, F};
    let mut list = vec![
        // File
        Command::new("project.add", l("Add Project…", "添加项目…"), Icon::FolderOpen, File, |a| a.present_add_project()).key(Char('n'), CTRL),
        Command::new("project.clone", l("Clone Repository…", "克隆仓库…"), Icon::FolderOpen, File, |a| a.present_clone()),
        Command::new("project.addSSH", l("Add Repository over SSH…", "通过 SSH 添加仓库…"), Icon::Globe, File, |a| a.present_add_ssh_project()),
        Command::new("project.openWindow", l("Open Folder in New Window…", "在新窗口中打开文件夹…"), Icon::FolderOpen, File, |a| {
            a.present_open_window()
        }).key(Char('o'), CTRL),
        Command::new("git.refresh", l("Refresh", "刷新"), Icon::ArrowClockwise, File, |a| a.refresh_current())
            .key(Char('r'), CTRL)
            .also(F(5), NONE),
        // Edits are written on their own a moment after typing stops; this writes them now.
        Command::new("file.save", l("Save", "保存"), Icon::ArrowDownload, File, |a| a.viewer.save_now()).key(Char('s'), CTRL),
        Command::new("file.exportHTML", l("Export as HTML…", "导出为 HTML…"), Icon::Globe, File, |a| a.present_markdown_export(false)).sep(),
        Command::new("file.exportPDF", l("Export as PDF…", "导出为 PDF…"), Icon::DocumentText, File, |a| a.present_markdown_export(true)),
        Command::new("file.reveal", l("Reveal in File Manager", "在文件管理器中显示"), Icon::Folder, File, |a| a.reveal_in_explorer()).sep(),
        // A focused terminal keeps F4 for its program (see `terminal_keeps`).
        Command::new("file.openInEditor", app.open_in_editor_title(), Icon::Edit, File, |a| a.open_in_editor()).key(F(4), NONE),
        // The whole project, as an IDE opens it; Shift+F4 too is a focused terminal's.
        Command::new("project.openInEditor", app.open_project_in_editor_title(), Icon::Open, File, |a| a.open_project_in_editor())
            .key(F(4), SHIFT),
        Command::new("file.copyPath", l("Copy Path", "复制路径"), Icon::Copy, File, |a| a.copy_path(false)).key(Char('c'), CTRL_SHIFT),
        Command::new("file.copyReference", l("Copy Path with Line Number", "复制路径和行号"), Icon::Copy, File, |a| a.copy_path(true))
            .key(Char('c'), CTRL_ALT_SHIFT),
        // #115: as `git diff` writes it, for a chat with an AI. No key of its own; one can be given in Settings (#74).
        Command::new("file.copyChange", l("Copy Current Change", "复制当前这处变更"), Icon::Copy, File, |a| a.copy_current_change()),
        Command::new("app.settings", l("Settings…", "设置…"), Icon::Settings, File, |a| a.present(Popup::Settings)).key(Char(','), CTRL).sep(),
        // View
        #[cfg(not(target_os = "macos"))]
        Command::new("view.menuBar", l("Menu Bar", "菜单栏"), Icon::List, View, |a| {
            a.settings.menu_bar_visible = !a.settings.menu_bar_visible;
            a.settings.save();
        }).key(Char('b'), CTRL_SHIFT),
        // Numbered in reading order, independent of which panel currently owns the keyboard.
        Command::new("view.files", l("Project Files", "项目文件"), Icon::Folder, View, |a| a.toggle_file_tree()).key(Char('1'), CTRL),
        Command::new("view.changes", l("Local Changes", "本地变更"), Icon::TextBulletListTree, View, |a| a.toggle_tab(ProjectTab::Changes)).key(Char('2'), CTRL),
        Command::new("view.viewer", l("File Preview", "文件预览"), Icon::Document, View, |a| a.toggle_viewer()).key(Char('3'), CTRL),
        Command::new("view.log", l("Commit Graph", "提交树"), Icon::BranchFork, View, |a| a.toggle_graph_panel()).key(Char('4'), CTRL),
        Command::new("view.terminal", l("Terminal", "终端"), Icon::WindowConsole, View, |a| a.toggle_terminal()).key(Char('5'), CTRL),
        Command::new("view.projects", l("Focus Project Files", "聚焦项目文件"), Icon::PanelLeft, View, |a| a.focus_tree()).key(Char('b'), CTRL).sep(),
        Command::new("view.history", l("Commit History", "提交历史"), Icon::History, View, |a| a.show_full_history()).key(Char('h'), CTRL_SHIFT),
        Command::new("view.maximize", l("Expand or Restore Preview", "展开或还原预览"), Icon::ArrowMaximize, View, |a| a.toggle_maximize_viewer())
            .key(F(12), CTRL_SHIFT),
        // No key of its own, as on the Mac (where Cmd+W closes the window); in a terminal Ctrl+W takes back a word. One
        // can be given in Settings (#74).
        Command::new("view.closeFile", l("Close File", "关闭文件"), Icon::Dismiss, View, |a| a.close_viewer_file()),
        // Each floor plan (#43), by name: "Layout: Terminal Right".
        Command::new("view.layout.standard", layout_title(Preset::Standard), Icon::Window, View, |a| a.set_layout(Preset::Standard)),
        Command::new("view.layout.combined", layout_title(Preset::Combined), Icon::Window, View, |a| a.set_layout(Preset::Combined)),
        Command::new("view.layout.columns", layout_title(Preset::Columns), Icon::Window, View, |a| a.set_layout(Preset::Columns)),
        Command::new("view.layout.withoutChanges", layout_title(Preset::WithoutChanges), Icon::Window, View, |a| a.set_layout(Preset::WithoutChanges)),
        Command::new("view.layout.previewOnly", layout_title(Preset::PreviewOnly), Icon::Window, View, |a| a.set_layout(Preset::PreviewOnly)),
        Command::new("view.unified", l("Toggle Side-by-Side / Unified", "切换 并排 / 合并 视图"), Icon::SplitHorizontal, View, |a| a.toggle_unified())
            .key(Char('v'), CTRL_ALT)
            .sep(),
        Command::new("view.whitespace", l("Ignore Whitespace", "忽略空白差异"), Icon::TextWholeWord, View, |a| a.toggle_whitespace())
            .key(Char('w'), CTRL_ALT),
        Command::new(
            "view.markdown",
            l("Switch Markdown View: Rendered / Side by Side / Source", "切换 Markdown 视图：渲染 / 并排 / 源码"),
            Icon::DocumentText,
            View,
            |a| a.cycle_markdown_mode(),
        )
        .key(Char('m'), CTRL_SHIFT),
        Command::new("view.wrap", l("Soft-Wrap Lines", "自动换行"), Icon::TextWrap, View, |a| a.toggle_wrap()).key(Char('w'), CTRL_ALT_SHIFT),
        Command::new("view.fold", l("Collapse Unchanged Lines", "折叠未变更的行"), Icon::ArrowMinimizeVertical, View, |a| a.toggle_folding()).key(Char('i'), CTRL_SHIFT),
        // Blocks of code (#114), with the IDE's keys. Where Shift+= types "+" and Shift+- "_" (Linux), those come too,
        // and so does the keypad's plus.
        Command::new("view.foldBlock", l("Collapse Block", "折叠代码块"), Icon::ChevronRight, View, |a| a.viewer.canvas.fold_block_at_caret())
            .key(Char('-'), CTRL),
        Command::new("view.unfoldBlock", l("Expand Block", "展开代码块"), Icon::ChevronDown, View, |a| a.viewer.canvas.unfold_block_at_caret())
            .key(Char('='), CTRL)
            .also(Char('+'), CTRL),
        Command::new("view.foldAll", l("Collapse All Blocks", "全部折叠"), Icon::ChevronRight, View, |a| a.viewer.canvas.fold_all_blocks())
            .key(Char('-'), CTRL_SHIFT)
            .also(Char('_'), CTRL_SHIFT),
        Command::new("view.unfoldAll", l("Expand All Blocks", "全部展开"), Icon::ChevronDown, View, |a| a.viewer.canvas.unfold_all_blocks())
            .key(Char('='), CTRL_SHIFT)
            .also(Char('+'), CTRL_SHIFT),
        Command::new("view.flat", l("Toggle Tree / Flat List", "切换 目录树 / 平铺列表"), Icon::List, View, |a| {
            a.settings.flat_list = !a.settings.flat_list;
            a.settings.save();
        }),
        Command::new("view.fontUp", l("Increase Font Size", "增大字号"), Icon::TextCaseTitle, View, |a| a.change_code_font_size(1.0))
            .key(Char('.'), CTRL_SHIFT)
            .sep(),
        Command::new("view.fontDown", l("Decrease Font Size", "减小字号"), Icon::TextCaseTitle, View, |a| a.change_code_font_size(-1.0))
            .key(Char(','), CTRL_SHIFT),
        Command::new("view.uiFontUp", l("Increase Interface Font Size", "增大界面字号"), Icon::Add, View, |a| a.change_interface_font_size(1.0)),
        Command::new("view.uiFontDown", l("Decrease Interface Font Size", "减小界面字号"), Icon::Subtract, View, |a| a.change_interface_font_size(-1.0)),
        Command::new("view.theme", l("Switch Light / Dark Theme", "切换 浅色 / 深色 主题"), Icon::Circle, View, |a| {
            a.settings.appearance = if a.is_dark() { super::settings::Appearance::Light } else { super::settings::Appearance::Dark };
            a.settings.save();
        }),
        // Navigate
        Command::new("nav.everywhere", l("Search Everywhere", "随处搜索"), Icon::Search, Navigate, |a| a.show_quick_open(QuickOpenMode::All))
            .label(l("Double Shift", "双击 Shift")),
        Command::new("nav.file", l("Go to File…", "查找文件…"), Icon::Document, Navigate, |a| a.show_quick_open(QuickOpenMode::Files))
            .key(Char('p'), CTRL),
        Command::new("nav.findInPath", l("Find in Files…", "在文件中查找…"), Icon::Search, Navigate, |a| a.show_find_in_path())
            .key(Char('f'), CTRL_SHIFT),
        Command::new("nav.action", l("Find Action…", "查找操作…"), Icon::Keyboard, Navigate, |a| a.show_quick_open(QuickOpenMode::Actions))
            .key(Char('p'), CTRL_SHIFT),
        Command::new("nav.recent", l("Recent Files", "最近的文件"), Icon::History, Navigate, |a| a.show_quick_open(QuickOpenMode::Recent))
            .key(Char('e'), CTRL),
        Command::new("nav.line", l("Go to Line…", "跳转到行…"), Icon::ArrowRight, Navigate, |a| a.show_go_to_line()).key(Char('l'), CTRL),
        Command::new("nav.outline", l("Markdown Outline…", "Markdown 大纲…"), Icon::TextBulletListTree, Navigate, |a| a.show_outline()).key(F(12), CTRL),
        Command::new("nav.find", l("Find in File…", "在文件中查找…"), Icon::Search, Navigate, |a| a.show_find()).key(Char('f'), CTRL),
        Command::new("nav.findNext", l("Find Next", "查找下一个"), Icon::ArrowDown, Navigate, |a| a.step_find(1)).key(F(3), NONE),
        Command::new("nav.findPrevious", l("Find Previous", "查找上一个"), Icon::ArrowUp, Navigate, |a| a.step_find(-1)).key(F(3), SHIFT),
        Command::new("nav.nextDiff", l("Next Difference", "下一处差异"), Icon::ArrowDown, Navigate, |a| a.viewer.step_difference(1))
            .key(F(7), NONE)
            .sep(),
        Command::new("nav.prevDiff", l("Previous Difference", "上一处差异"), Icon::ArrowUp, Navigate, |a| a.viewer.step_difference(-1))
            .key(F(7), SHIFT),
        // In the IDE these keys mean "next tab" wherever you are; with a terminal focused they walk the terminals.
        Command::new("nav.nextFile", l("Compare Next File", "下一个文件"), Icon::ArrowRight, Navigate, |a| {
            if !a.cycle_terminal(1) {
                a.step_file_or_toast(1);
            }
        })
        .key(Key::Right, ALT),
        Command::new("nav.prevFile", l("Compare Previous File", "上一个文件"), Icon::ArrowLeft, Navigate, |a| {
            if !a.cycle_terminal(-1) {
                a.step_file_or_toast(-1);
            }
        })
        .key(Key::Left, ALT),
        // The files open above the viewer (#120), as an editor steps its tabs; a terminal with the keyboard keeps these
        // keys for its own tabs (handle_shortcuts).
        Command::new("nav.nextFileTab", l("Next File Tab", "下一个文件标签"), Icon::ArrowRight, Navigate, |a| a.step_viewer_tab(1))
            .key(Key::Tab, CTRL),
        Command::new("nav.prevFileTab", l("Previous File Tab", "上一个文件标签"), Icon::ArrowLeft, Navigate, |a| a.step_viewer_tab(-1))
            .key(Key::Tab, CTRL_SHIFT),
        Command::new("nav.locate", l("Select Opened File in Tree", "在文件树中定位当前文件"), Icon::Target, Navigate, |a| a.locate_in_tree())
            .key(F(1), ALT),
        Command::new("view.ignoredFiles", l("Show Ignored Files in Tree", "在文件树中显示被忽略的文件"), Icon::Eye, View, |a| a.toggle_ignored_files()),
        Command::new("nav.showDiff", l("Show Diff", "查看差异"), Icon::ArrowSwap, Navigate, |a| a.focus_viewer()).key(Char('d'), CTRL).sep(),
        Command::new("nav.nextProject", l("Next Project", "下一个项目"), Icon::ChevronDown, Navigate, |a| a.select_project_offset(1))
            .key(Char(']'), CTRL_ALT),
        Command::new("nav.prevProject", l("Previous Project", "上一个项目"), Icon::ChevronRight, Navigate, |a| a.select_project_offset(-1))
            .key(Char('['), CTRL_ALT),
        // As in a browser, while the projects show as tabs (#64); else the keys go on to the view with the keyboard.
        Command::new("nav.nextTab", l("Next Project Tab", "下一个项目标签"), Icon::ArrowRight, Navigate, |a| a.select_tab_offset(1))
            .key(Key::PageDown, CTRL),
        Command::new("nav.prevTab", l("Previous Project Tab", "上一个项目标签"), Icon::ArrowLeft, Navigate, |a| a.select_tab_offset(-1))
            .key(Key::PageUp, CTRL),
        Command::new("help.keymap", l("Keymap…", "快捷键…"), Icon::Keyboard, Navigate, |a| a.present(Popup::Keymap))
            .key(Char('/'), CTRL)
            .sep(),
        // Git. DiffLens reads the repository and otherwise leaves it alone; these are the exceptions.
        Command::new("git.commit", l("Commit…", "提交…"), Icon::CheckmarkCircle, Git, |a| a.commit_shortcut()).key(Char('k'), CTRL),
        Command::new("git.commitPush", l("Commit and Push…", "提交并推送…"), Icon::ArrowUpload, Git, |a| a.commit_current(true))
            .key(Char('k'), CTRL_ALT),
        Command::new("git.amend", l("Amend Last Commit", "修改上次提交 (Amend)"), Icon::Edit, Git, |a| a.toggle_amend()),
        Command::new("git.stagingArea", l("Use the Staging Area (On/Off)", "使用暂存区（开 / 关）"), Icon::Archive, Git, |a| {
            let on = !a.settings.use_staging_area;
            a.set_staging_area(on)
        }),
        Command::new("git.undoCommit", l("Undo Last Commit", "撤销上次提交"), Icon::ArrowUndo, Git, |a| a.undo_last_commit()),
        Command::new("git.generateMessage", l("Generate Commit Message with AI", "用 AI 生成提交说明"), Icon::TextGrammarWand, Git, |a| {
            a.generate_commit_message()
        }),
        Command::new("git.reviewHead", l("Review Last Commit with AI", "用 AI 审查上次提交"), Icon::Search, Git, |a| a.review_last_commit()),
        Command::new("git.push", l("Push…", "推送…"), Icon::ArrowUp, Git, |a| a.push()).key(Char('k'), CTRL_SHIFT).sep(),
        Command::new("git.pull", l("Update Project (Pull)", "更新项目 (拉取)"), Icon::ArrowDown, Git, |a| a.pull()).key(Char('p'), CTRL_ALT),
        Command::new("git.fetch", l("Fetch", "获取远程更新"), Icon::ArrowSync, Git, |a| a.fetch()).key(Char('f'), CTRL_ALT),
        Command::new("git.remotes", l("Manage Remotes…", "管理远程仓库…"), Icon::Globe, Git, |a| a.manage_remotes()),
        Command::new("git.newBranch", l("New Branch…", "新建分支…"), Icon::Branch, Git, |a| a.new_branch()).key(Char('n'), CTRL_ALT),
        Command::new("git.renameBranch", l("Rename Current Branch…", "重命名当前分支…"), Icon::Edit, Git, |a| a.rename_current_branch()),
        // Git Flow (#116): no menu bar here, so Find Action and the keymap list them under one prefix.
        Command::new("git.flow.init", flow_title(l("Initialize…", "初始化…")), Icon::BranchFork, Git, |a| a.init_git_flow()).sep(),
        Command::new("git.flow.start.feature", flow_title(start_title(Kind::Feature)), Icon::BranchFork, Git, |a| a.start_flow(Kind::Feature)),
        Command::new("git.flow.finish.feature", flow_title(finish_title(Kind::Feature)), Icon::Merge, Git, |a| a.finish_flow(Kind::Feature)),
        Command::new("git.flow.start.release", flow_title(start_title(Kind::Release)), Icon::BranchFork, Git, |a| a.start_flow(Kind::Release)),
        Command::new("git.flow.finish.release", flow_title(finish_title(Kind::Release)), Icon::Merge, Git, |a| a.finish_flow(Kind::Release)),
        Command::new("git.flow.start.hotfix", flow_title(start_title(Kind::Hotfix)), Icon::BranchFork, Git, |a| a.start_flow(Kind::Hotfix)),
        Command::new("git.flow.finish.hotfix", flow_title(finish_title(Kind::Hotfix)), Icon::Merge, Git, |a| a.finish_flow(Kind::Hotfix)),
        Command::new("git.stash", l("Stash Changes…", "Stash 改动…"), Icon::Archive, Git, |a| a.stash_changes()).sep(),
        Command::new("git.stashes", l("Stashes…", "Stash 列表…"), Icon::Archive, Git, |a| a.show_stashes()),
        Command::new("git.continue", l("Continue Merge / Rebase", "继续合并 / 变基"), Icon::ArrowRight, Git, |a| a.continue_operation()).sep(),
        Command::new("git.abort", l("Abort Merge / Rebase…", "中止合并 / 变基…"), Icon::DismissCircle, Git, |a| a.abort_operation()),
        Command::new("git.graph", l("Branches and Git Graph…", "分支与 Git 树…"), Icon::BranchFork, Git, |a| a.toggle_git_graph())
            .key(Char('g'), CTRL_ALT)
            .sep(),
        Command::new("git.annotate", l("Annotate with Git Blame", "逐行追溯 (Blame)"), Icon::Person, Git, |a| a.viewer.toggle_annotate()).sep(),
        Command::new("git.history", l("Show History for Current File", "查看当前文件的历史"), Icon::History, Git, |a| {
            a.show_history_for_current_file()
        }).key(Char('h'), CTRL_ALT_SHIFT),
        Command::new("git.historySelection", l("Show History for Selection", "查看所选内容的历史"), Icon::History, Git, |a| {
            a.show_history_for_selection()
        }),
        Command::new("git.compare", l("Compare with Branch…", "与分支比较…"), Icon::ArrowSwap, Git, |a| a.show_compare_picker()),
        Command::new("git.endCompare", l("Stop Comparing", "退出比较"), Icon::DismissCircle, Git, |a| a.end_comparison()),
        Command::new("git.rollback", l("Rollback…", "回滚…"), Icon::ArrowUndo, Git, |a| a.rollback_in_context()).key(Char('z'), CTRL_ALT).sep(),
        Command::new("git.rollbackHunk", l("Rollback Current Change", "回滚当前这处变更"), Icon::ArrowUndo, Git, |a| a.rollback_current_hunk()),
        Command::new("git.delete", l("Delete New Files…", "删除新增的文件…"), Icon::Delete, Git, |a| a.delete_in_context()).label("Delete"),
        Command::new("git.undo", l("Undo Rollback / Delete", "撤销回滚 / 删除"), Icon::ArrowCounterclockwise, Git, |a| a.undo_edit())
            .label("Ctrl+Z")
            .sep(),
    ];
    if app.has_terminal() {
        list.extend([
            Command::new("term.new", l("New Terminal Tab", "新建终端标签"), Icon::Add, Terminal, |a| a.open_terminal_in_current_project())
                .key(Char('t'), CTRL_SHIFT),
            Command::new("term.newHome", l("New Terminal Tab in Home Folder", "在主目录新建终端标签"), Icon::Add, Terminal, |a| {
                a.open_terminal_home();
            }),
            // As in the IDE (Maximize Tool Window): the terminals fill the window, and go back. Shift+' types " on Linux.
            Command::new("term.maximize", l("Maximize Terminal", "最大化终端"), Icon::ArrowMaximize, Terminal, |a| a.toggle_maximized_terminal())
                .key(Char('\''), CTRL_SHIFT)
                .also(Char('"'), CTRL_SHIFT),
            // Ctrl+Tab and Alt+1–9 pick tabs while a terminal has the keyboard (handle_shortcuts).
            Command::new("term.nextTab", l("Next Terminal Tab", "下一个终端标签"), Icon::ArrowDown, Terminal, |a| {
                a.cycle_terminal(1);
            })
            .label(if cfg!(target_os = "linux") { "Ctrl+PgDn" } else if cfg!(target_os = "macos") { "⌃⇥" } else { "Ctrl+Tab" }),
            Command::new("term.prevTab", l("Previous Terminal Tab", "上一个终端标签"), Icon::ArrowUp, Terminal, |a| {
                a.cycle_terminal(-1);
            })
            .label(if cfg!(target_os = "linux") { "Ctrl+PgUp" } else if cfg!(target_os = "macos") { "⌃⇧⇥" } else { "Ctrl+Shift+Tab" }),
            // Panes of a tab (#121), divided with Windows Terminal's keys, which Linux names by what Shift types. Its
            // Alt+arrows between panes walk the tabs here already, so Shift goes with them.
            Command::new("term.splitRight", l("Split Terminal Right", "终端向右分屏"), Icon::SplitVertical, Terminal, |a| {
                a.split_terminal(PaneAxis::Row);
            })
            .key(Char('='), ALT_SHIFT)
            .also(Char('+'), ALT_SHIFT)
            .in_terminal()
            .sep(),
            Command::new("term.splitDown", l("Split Terminal Down", "终端向下分屏"), Icon::SplitHorizontal, Terminal, |a| {
                a.split_terminal(PaneAxis::Column);
            })
            .key(Char('-'), ALT_SHIFT)
            .also(Char('_'), ALT_SHIFT)
            .in_terminal(),
            Command::new("term.paneLeft", l("Go to Terminal Pane on the Left", "切到左边的终端分屏"), Icon::ArrowLeft, Terminal, |a| {
                a.move_terminal_focus(PaneDirection::Left)
            })
            .key(Key::Left, ALT_SHIFT)
            .in_terminal(),
            Command::new("term.paneRight", l("Go to Terminal Pane on the Right", "切到右边的终端分屏"), Icon::ArrowRight, Terminal, |a| {
                a.move_terminal_focus(PaneDirection::Right)
            })
            .key(Key::Right, ALT_SHIFT)
            .in_terminal(),
            Command::new("term.paneUp", l("Go to Terminal Pane Above", "切到上边的终端分屏"), Icon::ArrowUp, Terminal, |a| {
                a.move_terminal_focus(PaneDirection::Up)
            })
            .key(Key::Up, ALT_SHIFT)
            .in_terminal(),
            Command::new("term.paneDown", l("Go to Terminal Pane Below", "切到下边的终端分屏"), Icon::ArrowDown, Terminal, |a| {
                a.move_terminal_focus(PaneDirection::Down)
            })
            .key(Key::Down, ALT_SHIFT)
            .in_terminal(),
            Command::new("term.nextPane", l("Next Terminal Pane", "下一个终端分屏"), Icon::ArrowRight, Terminal, |a| a.step_terminal_pane(1))
                .in_terminal(),
            Command::new("term.prevPane", l("Previous Terminal Pane", "上一个终端分屏"), Icon::ArrowLeft, Terminal, |a| a.step_terminal_pane(-1))
                .in_terminal(),
            Command::new("term.focus", l("Focus Terminal", "聚焦终端"), Icon::WindowConsole, Terminal, |a| a.focus_terminal()).key(Char('j'), CTRL_SHIFT),
            Command::new("term.editScripts", l("Edit Project Scripts…", "编辑项目脚本…"), Icon::Play, Terminal, |a| a.edit_current_scripts()).key(Char('j'), CTRL_ALT),
            Command::new("term.insertPath", l("Insert File Path into Terminal", "把当前文件路径插入终端"), Icon::TextExpand, Terminal, |a| {
                a.insert_reference_in_terminal()
            })
            .key(Char('t'), CTRL_ALT),
            // No key of its own: in a terminal, Ctrl+K belongs to the shell (delete to the end of the line) and Ctrl+L
            // clears the screen there already, as in Windows Terminal.
            Command::new("term.clear", l("Clear Terminal", "清空终端"), Icon::Dismiss, Terminal, |a| a.clear_terminal()).sep(),
            Command::new("term.close", l("Close Terminal Pane or Tab", "关闭终端分屏或标签"), Icon::DismissCircle, Terminal, |a| a.close_terminal())
                .label("Ctrl+Shift+W"),
        ]);
    } else {
        list.retain(|c| c.id != "view.terminal");
    }
    // Native navigation, editing and terminal conventions on macOS.
    #[cfg(target_os = "macos")]
    for command in &mut list {
        let (key, mods) = match command.id {
            "view.projects" => (Char('s'), Modifiers { mac_control: true, ..CTRL }),
            "view.fontUp" => (Char('.'), Modifiers { mac_control: true, ..SHIFT }),
            "view.fontDown" => (Char(','), Modifiers { mac_control: true, ..SHIFT }),
            "nav.findNext" => (Char('g'), CTRL),
            "nav.findPrevious" => (Char('g'), CTRL_SHIFT),
            "nav.nextFileTab" => (Key::Tab, Modifiers { mac_control: true, ..NONE }),
            "nav.prevFileTab" => (Key::Tab, Modifiers { mac_control: true, ..SHIFT }),
            "term.paneLeft" => (Key::Left, Modifiers { mac_control: true, ..CTRL }),
            "term.paneRight" => (Key::Right, Modifiers { mac_control: true, ..CTRL }),
            "term.paneUp" => (Key::Up, Modifiers { mac_control: true, ..CTRL }),
            "term.paneDown" => (Key::Down, Modifiers { mac_control: true, ..CTRL }),
            "term.clear" => (Char('k'), CTRL),
            "term.close" => (Char('w'), CTRL),
            "nav.nextFile" => (Char(']'), CTRL_SHIFT),
            "nav.prevFile" => (Char('['), CTRL_SHIFT),
            "nav.nextTab" => (Key::Right, CTRL_ALT),
            "nav.prevTab" => (Key::Left, CTRL_ALT),
            "term.new" => (Char('t'), CTRL),
            "term.splitRight" => (Char('d'), CTRL),
            "term.splitDown" => (Char('d'), CTRL_SHIFT),
            "term.nextPane" => (Char(']'), CTRL),
            "term.prevPane" => (Char('['), CTRL),
            _ => continue,
        };
        if matches!(command.id, "term.clear" | "term.close") {
            command.in_terminal = true;
            command.label = None;
        }
        // Option-arrows belong to the editor and terminal. Command-G belongs to Find Next.
        match command.id {
            "nav.nextFile" | "nav.prevFile" | "nav.line" | "nav.nextFileTab" | "nav.prevFileTab" => command.also = None,
            _ if command.id.starts_with("term.split") || command.also.is_none() => command.also = command.shortcut,
            _ => {}
        }
        command.shortcut = Some(Shortcut { key, mods });
    }
    if !app.settings.offers_review() {
        list.retain(|c| c.id != "git.reviewHead");
    }
    list
}

/// Whether a key pressed in a terminal goes to the program running there rather than to a DiffLens command.
fn terminal_keeps(key: Key, mods: Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        return !mods.ctrl && !mods.mac_control && !matches!(key, Key::F(_));
    }
    match (mods.ctrl, mods.alt, mods.shift) {
        (true, false, false) if matches!(key, Key::Char('1'..='5')) => false,
        (true, false, true) => matches!(key, Key::Char('c') | Key::Char('v')),
        (true, true, _) => false,
        (false, true, _) => !matches!(key, Key::Char('0'..='9') | Key::Left | Key::Right | Key::F(_)),
        _ => true,
    }
}

/// Whether a command can run now; while it can't, its keys go on to the view with the keyboard.
pub fn ready(app: &App, id: &str) -> bool {
    match id {
        "view.changes" | "view.log" | "view.terminal" | "term.new" | "term.newHome" | "term.focus" | "term.maximize" => app.current_project().is_some() && !app.needs_missing_git(),
        "nav.nextTab" | "nav.prevTab" => app.uses_tabs(),
        "nav.nextFileTab" | "nav.prevFileTab" => app.can_step_viewer_tabs(),
        "view.closeFile" | "file.copyPath" | "file.copyReference" => app.viewer.request.is_some(),
        "file.openInEditor" => !app.terminal_has_focus() && app.viewer.request.is_some(),
        "project.openInEditor" => !app.terminal_has_focus() && app.current_project().is_some(),
        "term.editScripts" => app.selected.is_some_and(|id| app.can_run_scripts(id)),
        "term.splitRight" | "term.splitDown" | "term.close" => app.terminal_has_focus(),
        "git.flow.finish.feature" => app.can_finish_flow(Kind::Feature),
        "git.flow.finish.release" => app.can_finish_flow(Kind::Release),
        "git.flow.finish.hotfix" => app.can_finish_flow(Kind::Hotfix),
        id if id.starts_with("git.flow.") => app.current_project().is_some(),
        "term.paneLeft" | "term.paneRight" | "term.paneUp" | "term.paneDown" | "term.nextPane" | "term.prevPane" => app.can_move_between_panes(),
        // Code folds where code shows: not in Markdown shown only as it reads.
        "view.foldBlock" | "view.unfoldBlock" | "view.foldAll" | "view.unfoldAll" => {
            app.viewer.canvas.can_fold_code() && app.viewer.markdown_mode != Some(crate::markdown::MarkdownMode::Rendered)
        }
        _ => true,
    }
}

/// How long the second Shift may follow the first.
const DOUBLE_SHIFT: Duration = Duration::from_millis(400);

/// Whether `event` makes a double Shift: Shift pressed a second time, soon, with nothing typed, pressed or clicked
/// since the first. `last_shift` is when the first was. Text counts as typed: on Linux an input method takes the keys
/// of what it commits, so the Shift of "+" and the Shift of "C" in "+ C" come with no key between them, only text.
fn double_shift(last_shift: &mut Option<Instant>, event: &Event, now: Instant, asking: bool) -> bool {
    match event {
        Event::Key { key: Key::Shift, mods, repeat } => {
            if *repeat || *mods != SHIFT || asking {
                return false;
            }
            if last_shift.is_some_and(|t| now.duration_since(t) < DOUBLE_SHIFT) {
                *last_shift = None;
                return true;
            }
            *last_shift = Some(now);
            false
        }
        Event::Key { .. } | Event::Text(_) | Event::Preedit { .. } | Event::MouseDown { .. } => {
            *last_shift = None;
            false
        }
        _ => false,
    }
}

/// Runs the command bound to this frame's key press, before any view sees it.
pub fn handle_shortcuts(app: &mut App, ui: &mut Ui) {
    if app.panel_repeat(ui) { return; }
    let Some(event) = ui.event.clone() else { return };
    // A new shortcut being pressed in the keymap (#74) is the keymap's.
    if app.keymap_recording.is_some() && app.popup == Some(Popup::Keymap) {
        return;
    }
    if double_shift(&mut app.last_shift, &event, Instant::now(), app.popup == Some(Popup::Dialog)) {
        app.show_quick_open(QuickOpenMode::All);
        ui.consume();
        return;
    }
    let Event::Key { key, mods, repeat } = event else { return };
    if key == Key::Shift {
        return;
    }
    if app.popup == Some(Popup::Dialog) || ui.is_consumed() {
        return;
    }
    // Settings can replace a context menu, just as it can from the application menu.
    if app.menu.is_some() {
        if commands(app).iter().any(|c| c.id == "app.settings" && c.matches(key, mods)) {
            ui.consume();
            app.note_action("app.settings");
            app.present(Popup::Settings);
        }
        return;
    }
    let in_text = ui.focus_is_text();
    let in_editor = app.viewer_has_focus() && app.viewer.canvas.editor.is_some();
    match (key, mods) {
        // In text, Ctrl+Z is the text's own; in the editor, its undo first, then the last rollback or delete.
        (Key::Char('z'), CTRL) => {
            if in_text || (in_editor && app.viewer.canvas.can_undo()) {
                return;
            }
            ui.consume();
            app.undo_in_context();
            return;
        }
        // Delete acts on files only where files are selected.
        (Key::Delete, NONE) | (Key::Backspace, NONE) if key == Key::Delete || cfg!(target_os = "macos") => {
            let in_list = app.focus == Some(ids::list()) || app.focus == Some(ids::tree());
            if in_list && !in_text {
                ui.consume();
                app.delete_in_context();
            }
            return;
        }
        (Key::Down | Key::Up, m) if cfg!(target_os = "macos") && m.mac_control && m.alt && m.shift && !m.ctrl => {
            ui.consume();
            app.viewer.step_difference(if key == Key::Down { 1 } else { -1 });
            return;
        }
        (Key::Char('w'), CTRL_SHIFT) if app.terminal_has_focus() => {
            ui.consume();
            app.close_terminal();
            return;
        }
        // The tab keys, as in the platform's terminals, while a terminal has the keyboard.
        _ if app.terminal_has_focus() && super::terminal::tab_key(key, mods).is_some() => {
            ui.consume();
            match super::terminal::tab_key(key, mods) {
                Some(super::terminal::TabKey::Number(n)) => app.select_terminal_number(n),
                Some(super::terminal::TabKey::Step(delta)) => {
                    app.cycle_terminal(delta);
                }
                None => {}
            }
            return;
        }
        // The panes' keys (#121), before the program in the terminal sees them.
        _ if app.terminal_has_focus() && (!mods.none() || matches!(key, Key::F(_))) => {
            let found = commands(app).into_iter().find(|c| c.in_terminal && c.matches(key, mods) && ready(app, c.id));
            if let Some(command) = found {
                ui.consume();
                app.note_action(command.id);
                (command.action)(app);
                return;
            }
            if terminal_keeps(key, mods) {
                return;
            }
        }
        // A terminal takes typing, Ctrl+letters and F-keys for its program; Alt with a digit, an arrow or an F-key,
        // and Ctrl+Shift or Ctrl+Alt chords still reach DiffLens (Ctrl+Shift+C and V copy and paste in the terminal).
        _ if app.terminal_has_focus() && terminal_keeps(key, mods) => return,
        // Bold in the Markdown editor; elsewhere Ctrl+B focuses project files.
        (Key::Char('b'), CTRL) if app.focus == Some(ids::markdown()) => return,
        // Find in the file belongs to the viewer; in another field Ctrl+F is left alone.
        (Key::Char('f'), CTRL) | (Key::F(3), _) if in_text && app.focus != Some(ids::find_field()) => return,
        // A text field takes plain keys; F-keys and modified keys still reach the commands.
        _ if in_text && mods.none() && !matches!(key, Key::F(_)) => return,
        _ => {}
    }
    let list = commands(app);
    let Some(command) = list.iter().find(|c| !c.in_terminal && c.matches(key, mods)) else { return };
    if !ready(app, command.id) {
        return;
    }
    ui.consume();
    app.note_action(command.id);
    let region = match command.id {
        "view.files" => Some(Region::Sidebar),
        "view.changes" => Some(Region::List),
        "view.viewer" => Some(Region::Viewer),
        "view.log" => Some(Region::Graph),
        "view.terminal" => Some(Region::Terminal),
        _ => None,
    };
    if let Some(region) = region.filter(|_| app.popup.is_none() && app.current_project().is_some()) {
        use super::layout_actions::PanelTrigger;
        if repeat { return; }
        if matches!(key, Key::Char('0'..='9')) && mods.ctrl && ui.st.held.ctrl {
            app.press_panel(ui, region, PanelTrigger::Key(Shortcut { key, mods }), command.action);
            return;
        }
        if matches!(region, Region::Graph | Region::Terminal) {
            app.press_panel(ui, region, PanelTrigger::Single, command.action);
            return;
        }
    }
    (command.action)(app);
}

impl App {
    /// Remembers what was run from the keyboard or Find Action, for the recent list in Find Action.
    pub fn note_action(&mut self, id: &str) {
        let actions = &mut self.settings.recent_actions;
        actions.retain(|a| a != id);
        actions.insert(0, id.to_string());
        actions.truncate(8);
    }

    pub fn run_command(&mut self, id: &str) {
        let list = commands(self);
        if let Some(command) = list.iter().find(|c| c.id == id) {
            let action = command.action;
            self.note_action(id);
            self.settings.save();
            action(self);
        }
    }

    pub fn step_file_or_toast(&mut self, delta: i32) {
        if !self.step_file(delta) {
            self.show_toast(if delta > 0 { l("No more changed files", "没有更多变更文件了") } else { l("Already at the first file", "已经是第一个文件") });
        }
    }

    pub fn show_find(&mut self) {
        if !self.viewer.is_text_document() {
            return;
        }
        self.viewer.show_find();
        self.focus_request = Some(ids::find_field());
    }

    pub fn step_find(&mut self, delta: i32) {
        if self.viewer.find_visible {
            self.viewer.step_find(delta);
        } else {
            self.show_find();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_shift_is_two_shifts_with_nothing_typed_between() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let shift = Event::Key { key: Key::Shift, mods: SHIFT, repeat: false };
        let mut last = None;
        assert!(!double_shift(&mut last, &shift, at(0), false));
        assert!(double_shift(&mut last, &shift, at(200), false));
        assert!(!double_shift(&mut last, &shift, at(300), false), "a third starts again");
        // Too slow.
        let mut last = None;
        assert!(!double_shift(&mut last, &shift, at(0), false));
        assert!(!double_shift(&mut last, &shift, at(500), false));
        // "+ C" typed on Linux: the Shift of "+", the text an input method commits, the Shift of "C".
        let mut last = None;
        assert!(!double_shift(&mut last, &shift, at(0), false));
        assert!(!double_shift(&mut last, &Event::Text("+ ".into()), at(60), false));
        assert!(!double_shift(&mut last, &shift, at(120), false));
        // A key or a click between.
        let mut last = None;
        assert!(!double_shift(&mut last, &shift, at(0), false));
        assert!(!double_shift(&mut last, &Event::Key { key: Key::Char('a'), mods: SHIFT, repeat: false }, at(50), false));
        assert!(!double_shift(&mut last, &shift, at(100), false));
        // Held down, or with Ctrl, or while a question waits for its answer: none counts.
        let mut last = None;
        assert!(!double_shift(&mut last, &shift, at(0), false));
        assert!(!double_shift(&mut last, &Event::Key { key: Key::Shift, mods: SHIFT, repeat: true }, at(100), false));
        assert!(double_shift(&mut last, &shift, at(200), false));
        let mut last = None;
        assert!(!double_shift(&mut last, &shift, at(0), true));
        assert!(!double_shift(&mut last, &shift, at(100), true));
    }
}
