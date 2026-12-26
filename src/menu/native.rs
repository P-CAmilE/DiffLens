//! Use the same command IDs, availability, checked state and bindings as the Windows menu.
use super::*;
use crate::macos;

#[derive(PartialEq)]
pub(crate) struct Item {
    pub depth: i32,
    pub title: String,
    pub id: &'static str,
    pub shortcut: String,
    pub enabled: bool,
    pub checked: bool,
}

impl Item {
    fn new(depth: i32, title: String, id: &'static str, shortcut: &str) -> Self {
        Self {
            depth,
            title,
            id,
            shortcut: shortcut.into(),
            enabled: true,
            checked: false,
        }
    }

    fn group(title: String) -> Self {
        Self::new(0, title, "", "")
    }
    fn line(depth: i32) -> Self {
        Self::new(depth, String::new(), "", "")
    }

    fn command(app: &App, c: &Command, depth: i32) -> Self {
        let mut label = title(c).to_owned();
        if c.id == "nav.everywhere" {
            label.push_str(&format!("    {}", c.shortcut_label()));
        }
        Self {
            depth,
            title: label,
            id: c.id,
            shortcut: c.shortcut_label(),
            enabled: !disabled(app, c),
            checked: checked(app, c),
        }
    }
}

const EDIT: [(&str, &str, &str, char, bool); 6] = [
    ("Undo", "撤销", "edit.undo", 'z', false),
    ("Redo", "重做", "edit.redo", 'z', true),
    ("Cut", "剪切", "edit.cut", 'x', false),
    ("Copy", "复制", "edit.copy", 'c', false),
    ("Paste", "粘贴", "edit.paste", 'v', false),
    ("Select All", "全选", "edit.all", 'a', false),
];

fn find(id: &str) -> bool {
    matches!(id, "nav.find" | "nav.findNext" | "nav.findPrevious")
}

pub(crate) fn items(app: &App, full: bool) -> Vec<Item> {
    let commands = commands::commands(app);
    let mut out = vec![
        Item::group("DiffLens".into()),
        Item::new(1, l("About DiffLens", "关于 DiffLens"), "app.about", ""),
        Item::line(1),
    ];
    if let Some(settings) = commands.iter().find(|c| c.id == "app.settings") {
        let mut item = Item::command(app, settings, 1);
        if app.popup == Some(Popup::Keymap) && app.keymap_recording.is_some() {
            item.shortcut.clear();
        }
        out.push(item);
    }
    out.extend([
        Item::line(1),
        Item::new(1, l("Services", "服务"), "menu.services", ""),
        Item::line(1),
        Item::new(1, l("Hide DiffLens", "隐藏 DiffLens"), "app.hide", ""),
        Item::new(1, l("Hide Others", "隐藏其他应用"), "app.hideOthers", ""),
        Item::new(1, l("Show All", "显示全部"), "app.showAll", ""),
        Item::line(1),
        Item::new(1, l("Quit DiffLens", "退出 DiffLens"), "window.quit", "⌘Q"),
    ]);
    for group in Group::ALL {
        out.push(Item::group(group.title()));
        let shown: Vec<_> = commands
            .iter()
            .filter(|c| {
                c.group == group && !find(c.id) && !matches!(c.id, "view.menuBar" | "app.settings")
            })
            .collect();
        for block in shown.chunk_by(|a, b| submenu(a.id) == submenu(b.id)) {
            let sub = submenu(block[0].id);
            if block[0].separator_before && out.last().is_some_and(|item| item.depth > 0) {
                out.push(Item::line(1));
            }
            if let Some((en, zh)) = sub {
                out.push(Item::new(1, l(en, zh), "", ""));
            }
            let depth = if sub.is_some() { 2 } else { 1 };
            for (i, c) in block.iter().enumerate() {
                if i > 0 && c.separator_before {
                    out.push(Item::line(depth));
                }
                out.push(Item::command(app, c, depth));
            }
        }
        if group == Group::Navigate {
            let mut updates =
                Item::new(1, l("Check for Updates…", "检查更新…"), "help.updates", "");
            updates.enabled = false;
            out.push(updates);
        }
        if group == Group::File {
            out.push(Item::group(l("Edit", "编辑")));
            for (en, zh, id, key, shift) in EDIT {
                if key == 'x' {
                    out.push(Item::line(1));
                }
                let shortcut = format!(
                    "{}⌘{}",
                    if shift { "⇧" } else { "" },
                    key.to_ascii_uppercase()
                );
                out.push(Item::new(1, l(en, zh), id, &shortcut));
            }
            out.push(Item::line(1));
            out.extend(
                commands
                    .iter()
                    .filter(|c| find(c.id))
                    .map(|c| Item::command(app, c, 1)),
            );
        }
    }
    out.extend([
        Item::group(l("Window", "窗口")),
        Item::new(1, l("Minimize", "最小化"), "window.minimize", "⌘M"),
        Item::new(1, l("Zoom", "缩放"), "window.zoom", ""),
        Item::new(
            1,
            if full {
                l("Exit Full Screen", "退出全屏")
            } else {
                l("Enter Full Screen", "进入全屏")
            },
            "window.full",
            "⌃⌘F",
        ),
        Item::line(1),
        Item::new(1, l("Main Window", "主窗口"), "window.main", ""),
        Item::new(
            1,
            if app.terminal_has_focus() {
                l("Close Terminal Pane or Tab", "关闭终端分屏或标签")
            } else {
                l("Close Window", "关闭窗口")
            },
            "window.close",
            "⌘W",
        ),
    ]);
    out
}

impl State {
    pub(crate) fn native(&mut self, ui: &mut Ui<'_>, app: &mut App) -> Option<Event> {
        if let Some(fullscreen) = macos::fullscreen() {
            self.fullscreen = fullscreen;
        }
        let mut edit = None;
        if let Some(id) = macos::next_menu_action() {
            match id.as_str() {
                "menu.git" => app.refresh_flow_menu(),
                "window.minimize" => ui.minimize_window(),
                "window.zoom" => ui.set_window_maximized(!ui.window_maximized()),
                "window.full" => self.toggle_fullscreen(ui),
                "window.main" => main_window(ui, app),
                "window.quit" => ui.request_close(),
                "window.close" if app.popup != Some(Popup::Dialog) => {
                    if app.terminal_has_focus() {
                        app.close_terminal();
                    } else {
                        ui.request_close();
                    }
                }
                "app.about" if app.popup != Some(Popup::Dialog) => about_dialog(app),
                _ if id.starts_with("edit.") => {
                    if let Some(&(_, _, _, key, shift)) = EDIT.iter().find(|item| item.2 == id) {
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
                _ if app.popup != Some(Popup::Dialog)
                    && self.items.iter().any(|i| i.id == id && i.enabled) =>
                {
                    app.dismiss_popup(true);
                    app.run_command(&id);
                }
                _ => {}
            }
            ui.request_repaint();
        }
        edit
    }

    pub(crate) fn sync_native(&mut self, ui: &Ui<'_>, app: &App) {
        if !macos::menu_available() {
            return;
        }
        let entries = items(app, self.fullscreen);
        if entries != self.items {
            macos::install_menu(ui.waker(), &entries);
            self.items = entries;
        }
    }
}
