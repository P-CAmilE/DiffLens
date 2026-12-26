//! Which parts of the window show, and the floor plan that places them (#43).

use super::commands::Shortcut;
use super::{ids, App};
use crate::geom::Rect;
use crate::input::{Event, MouseButton};
use crate::layout::{self, Preset, Region, Solution};
use crate::ui::{Id, Response, Ui};
use std::time::{Duration, Instant};

const DOCK_DELAY: Duration = Duration::from_millis(100);
const PANEL_REPEAT: Duration = Duration::from_millis(400);

/// Zoom is a temporary view of one region. The layout, panel switches and sizes
/// stay in place. Starting a shell also changes the dock, so keep its prior state.
#[derive(Clone, Copy)]
pub(super) struct PanelZoom {
    region: Region,
    focus: Option<Id>,
    terminal_visible: bool,
    history_tab: bool,
}

pub(super) enum PanelTrigger {
    Key(Shortcut),
    Button(Id),
    Single,
}

/// Dock toggles wait briefly for a second press. Keep the original layout
/// for double-clicks that arrive after the single action has already run.
pub(super) struct PanelPress {
    region: Region,
    trigger: PanelTrigger,
    started: Instant,
    deferred: Option<fn(&mut App)>,
    focus: Option<Id>,
    zoom: Option<PanelZoom>,
    layout: Preset,
    preview_restore: Option<Preset>,
    sidebar: bool,
    list: bool,
    viewer: bool,
    graph: bool,
    terminal: bool,
    terminal_maximized: bool,
    files_tab: bool,
    history_tab: bool,
    collapsed: bool,
}

impl App {
    /// The parts this window can show now: the list and the terminals need a project to show.
    pub fn available_regions(&self) -> Vec<Region> {
        let project = self.current_project().is_some() && !self.needs_missing_git();
        Region::ALL
            .into_iter()
            .filter(|r| match r {
                Region::Sidebar | Region::Viewer => true,
                Region::List | Region::Graph => project,
                Region::Terminal => project && self.has_terminal(),
            })
            .collect()
    }

    /// The part's own switch.
    pub fn is_on(&self, region: Region) -> bool {
        match region {
            Region::Sidebar => self.sidebar_visible,
            Region::List => self.list_visible,
            Region::Viewer => self.viewer_visible,
            Region::Terminal => self.terminals.visible,
            Region::Graph => self.settings.graph_visible,
        }
    }

    /// Only the foreground tab is checked in the menu and shown as active in the status bar.
    pub fn panel_active(&self, region: Region) -> bool {
        use Region::*;
        if let Some(only) = self.maximized_panel() { return only == region; }
        if !self.is_on(region) { return false; }
        match region {
            Sidebar if self.combined_sidebar => !self.navigation_collapsed && (self.files_tab || !self.list_visible),
            List if self.combined_sidebar => !self.navigation_collapsed && !self.files_tab,
            Graph if self.tabbed_dock => !self.terminals.visible || self.history_tab,
            Terminal if self.tabbed_dock => !self.settings.graph_visible || !self.history_tab,
            _ => true,
        }
    }

    /// What shows: the parts switched on that can show. Without a project (or git) the viewer's place holds the
    /// welcome or the notice, whatever its switch says; and a window never shows nothing.
    pub fn shown_regions(&self) -> Vec<Region> {
        if let Some(only) = self.maximized_panel() { return vec![only]; }
        let mut shown: Vec<Region> = self.available_regions().into_iter().filter(|r| self.is_on(*r)).collect();
        if !shown.contains(&Region::Viewer) && (shown.is_empty() || self.current_project().is_none() || self.needs_missing_git()) {
            shown.push(Region::Viewer);
        }
        shown
    }

    /// The plan with what shows, at a size where everything fits: what lies in which corner does not depend on how big
    /// the window is.
    pub fn layout_shape(&self) -> Solution {
        layout::solve(Preset::Standard, &self.shown_regions(), Rect::new(0.0, 0.0, 4000.0, 3000.0), &self.settings.sizes, layout::VIEWER_HEADER)
    }

    /// The part's header carries the switches: the viewer's, or with the viewer hidden, the top right one.
    pub fn hosts_switches(&self, region: Region) -> bool {
        self.layout_shape().switches_host() == Some(region)
    }

    /// The part's top edge is the window's, so its header lies in the top bar's row.
    pub fn is_at_top(&self, region: Region) -> bool {
        self.layout_shape().at_top(region)
    }

    /// The part's header reaches the window's top right corner, where the caption buttons are.
    pub fn is_top_right(&self, region: Region) -> bool {
        self.layout_shape().top_right() == Some(region)
    }

    // MARK: Switching

    pub fn maximized_panel(&self) -> Option<Region> {
        self.panel_zoom.as_ref().map(|z| z.region)
    }

    /// Zooming a hidden terminal should not make it open at the next startup.
    pub(super) fn saved_terminal_visibility(&self) -> bool {
        match self.panel_zoom {
            Some(PanelZoom { region: Region::Terminal, terminal_visible, .. }) => terminal_visible,
            _ => self.terminals.visible,
        }
    }

    pub(super) fn restore_panel_zoom(&mut self) -> bool {
        let Some(zoom) = self.panel_zoom.take() else { return false };
        if zoom.region == Region::Terminal {
            self.terminals.visible = zoom.terminal_visible && self.shown_terminal().is_some();
            self.history_tab = zoom.history_tab;
        }
        self.focus_request = zoom.focus;
        if self.focus_request.is_none() { self.focus_after_hiding(); }
        true
    }

    /// Toggle relative to what the user sees. Restoring alone can already
    /// hide the zoomed panel or uncover the requested one.
    pub(super) fn toggle_resolved_by_restore(&mut self, region: Region) -> bool {
        let Some(only) = self.maximized_panel() else { return false };
        self.restore_panel_zoom();
        let visible = self.panel_active(region);
        if only == region { return !visible; }
        if visible { self.request_panel_focus(region); }
        visible
    }

    fn toggle_panel_zoom(&mut self, region: Region, focus: Option<Id>) {
        let previous = self.maximized_panel();
        let focus = self.panel_zoom.as_ref().map_or(focus, |zoom| zoom.focus);
        self.restore_panel_zoom();
        if previous == Some(region) || self.current_project().is_none() || self.needs_missing_git() {
            return;
        }
        self.panel_zoom = Some(PanelZoom {
            region,
            focus,
            terminal_visible: self.terminals.visible,
            history_tab: self.history_tab,
        });
        self.request_panel_focus(region);
    }

    pub(super) fn request_panel_focus(&mut self, region: Region) {
        use Region::*;
        match region {
            Sidebar => {
                if let Some(p) = self.current_project_mut() {
                    p.load_tree();
                    p.tree_reveal = true;
                }
                self.focus_request = Some(ids::tree());
            }
            List => self.focus_request = Some(ids::list()),
            Viewer => self.focus_request = Some(self.viewer_focus_id()),
            Graph => self.focus_request = Some(ids::graph()),
            Terminal => self.focus_terminal(),
        }
    }

    pub(crate) fn panel_button(&mut self, ui: &mut Ui, hit: &Response, region: Region, single: fn(&mut App)) {
        if !hit.clicked { return; }
        let selected = matches!(region, Region::Sidebar | Region::List) && self.maximized_panel() == Some(region);
        self.press_panel(ui, region, PanelTrigger::Button(hit.id), if selected { |_| {} } else { single });
    }

    pub(super) fn press_panel(&mut self, ui: &mut Ui, region: Region, trigger: PanelTrigger, single: fn(&mut App)) {
        let delayed = matches!(region, Region::Graph | Region::Terminal);
        self.pending_panel = Some(PanelPress {
            region, trigger, started: ui.now, deferred: delayed.then_some(single),
            focus: self.focus, zoom: self.panel_zoom,
            layout: self.settings.layout, preview_restore: self.preview_restore,
            sidebar: self.sidebar_visible, list: self.list_visible, viewer: self.viewer_visible,
            graph: self.settings.graph_visible, terminal: self.terminals.visible,
            terminal_maximized: self.terminals.maximized, files_tab: self.files_tab,
            history_tab: self.history_tab, collapsed: self.navigation_collapsed,
        });
        if delayed {
            ui.repaint_after(DOCK_DELAY);
        } else {
            single(self);
            ui.request_repaint();
        }
    }

    pub(super) fn panel_repeat(&mut self, ui: &mut Ui) -> bool {
        let Some(mut press) = self.pending_panel.take() else { return false };
        if self.popup.is_some() || self.menu.is_some() || matches!(ui.event, Some(Event::FocusChanged(false))) {
            return false;
        }
        let elapsed = ui.now.duration_since(press.started);
        let double = elapsed < PANEL_REPEAT && match (&press.trigger, &ui.event) {
            (PanelTrigger::Key(first), Some(Event::Key { key, mods, repeat: false })) =>
                first.key == *key && first.mods == *mods,
            (PanelTrigger::Button(id), Some(Event::MouseDown { button: MouseButton::Left, pos, .. })) =>
                ui.is_hovered(*id) && (pos.x - ui.press_pos().x).abs() < 5.0 && (pos.y - ui.press_pos().y).abs() < 5.0,
            _ => false,
        };
        if !double {
            // Releasing Command ends the repeat gesture, not the 100 ms wait.
            if matches!(press.trigger, PanelTrigger::Key(_)) && !ui.st.held.ctrl {
                press.trigger = PanelTrigger::Single;
            }
            let idle = matches!(ui.event, None | Some(Event::MouseMove(_) | Event::MouseLeave));
            if let Some(single) = press.deferred.take() {
                if idle && elapsed < DOCK_DELAY {
                    ui.repaint_after(DOCK_DELAY - elapsed);
                    press.deferred = Some(single);
                } else {
                    single(self);
                    ui.request_repaint();
                }
            }
            if idle && elapsed < PANEL_REPEAT && (press.deferred.is_some() || !matches!(press.trigger, PanelTrigger::Single)) {
                self.pending_panel = Some(press);
            }
            return false;
        }
        self.panel_zoom = press.zoom;
        self.preview_restore = press.preview_restore;
        self.sidebar_visible = press.sidebar;
        self.list_visible = press.list;
        self.viewer_visible = press.viewer;
        self.terminals.visible = press.terminal;
        self.terminals.maximized = press.terminal_maximized;
        self.terminals.motion = None;
        self.files_tab = press.files_tab;
        self.history_tab = press.history_tab;
        self.navigation_collapsed = press.collapsed;
        if self.settings.graph_visible != press.graph || self.settings.layout != press.layout {
            self.settings.graph_visible = press.graph;
            self.settings.layout = press.layout;
            self.settings.save();
        }
        self.toggle_panel_zoom(press.region, press.focus);
        ui.consume();
        ui.request_repaint();
        true
    }

    /// Switch ownership of the dock without touching a running shell or its scrollback.
    pub(super) fn switch_project(&mut self, next: Option<super::project::ProjectId>) {
        if self.selected == next { return; }
        self.pending_panel = None;
        // Zoom belongs to the window. Each project remembers its own dock underneath it.
        let visible = self.saved_terminal_visibility();
        let focused = self.terminal_has_focus() || self.terminals.focused(self.focus_request).is_some();
        if let Some(p) = self.current_project_mut() {
            p.terminal_was_visible = visible;
        }
        self.selected = next;
        self.terminals.visible = self.current_project().is_some_and(|p| p.terminal_was_visible && self.terminals.has_sessions(p.id));
        self.terminals.pane_rects.clear();
        self.terminals.maximized = false;
        self.terminals.motion = None;
        self.changes_present = None;
        if self.current_project().is_none() || self.needs_missing_git() {
            self.panel_zoom = None;
        }
        if self.panel_zoom.is_none() { self.files_tab = false; }
        self.sync_changes_visibility();
        if let Some(mut zoom) = self.panel_zoom {
            zoom.terminal_visible = self.terminals.visible;
            if self.terminals.focused(zoom.focus).is_some() {
                zoom.focus = self.shown_terminal().filter(|_| self.terminals.visible).map(ids::terminal);
            }
            self.panel_zoom = Some(zoom);
            self.request_panel_focus(zoom.region);
        } else if focused {
            if let Some(id) = self.shown_terminal().filter(|_| self.terminals.visible) {
                self.focus_terminal_session(id);
            } else {
                self.focus_after_hiding();
            }
        }
    }

    /// Only react to transitions, so polling Git never undoes an explicit panel toggle.
    pub(super) fn sync_changes_visibility(&mut self) {
        let present = if let Some(folder) = self.group_in_view() {
            self.group_projects(&folder).into_iter().any(|id| self.project(id).is_some_and(|p| !p.changed_files().is_empty()))
        } else {
            self.current_project().is_some_and(|p| {
                !p.changed_files().is_empty() || p.comparison.is_some() || p.amend || p.status.operation.is_some()
            })
        };
        if self.changes_present.replace(present) == Some(present) { return; }
        self.list_visible = present && self.settings.layout.shows(Region::List);
        if !present && self.panel_zoom.is_none() && self.keyboard_region() == Some(Region::List) {
            self.focus_after_hiding();
        }
    }

    pub(super) fn restore_upper_panels(&mut self) {
        self.restore_panel_zoom();
        self.terminals.maximized = false;
        self.terminals.motion = None;
    }

    pub fn toggle_viewer(&mut self) {
        if self.toggle_resolved_by_restore(Region::Viewer) { return; }
        let covered = self.terminals.maximized;
        self.restore_upper_panels();
        if self.viewer_visible && !covered {
            if self.shown_regions().len() == 1 { self.focus_tree(); }
            self.viewer_visible = false;
            if self.viewer_has_focus() { self.focus_after_hiding(); }
        } else {
            self.focus_viewer();
        }
    }

    pub fn ensure_something_shows(&mut self) {
        if let Some(region) = self.maximized_panel() {
            if self.current_project().is_none() || self.needs_missing_git() || (region == Region::Terminal && !self.terminals.visible) {
                self.restore_panel_zoom();
            } else {
                return;
            }
        }
        if !self.viewer_visible && self.shown_regions().contains(&Region::Viewer) {
            self.viewer_visible = true;
        }
    }

    pub fn hide_terminals(&mut self) {
        self.hide_terminal();
        self.ensure_something_shows();
    }

    pub fn reveal_viewer(&mut self) {
        self.restore_upper_panels();
        self.viewer_visible = true;
    }

    pub fn toggle_graph_panel(&mut self) {
        if self.toggle_resolved_by_restore(Region::Graph) { return; }
        if self.terminals.maximized {
            self.toggle_maximized_terminal();
        }
        if self.tabbed_dock && self.terminals.visible && self.settings.graph_visible && !self.history_tab {
            self.history_tab = true;
            self.focus_request = Some(ids::graph());
            return;
        }
        self.settings.graph_visible = !self.settings.graph_visible;
        self.history_tab = self.settings.graph_visible;
        self.settings.save();
        self.ensure_something_shows();
        if self.tabbed_dock && self.terminals.visible {
            if self.history_tab { self.focus_request = Some(ids::graph()); }
            else { self.focus_terminal(); }
        } else if !self.settings.graph_visible && self.keyboard_region() == Some(Region::Graph) {
            self.focus_after_hiding();
        }
    }

    pub fn toggle_maximize_viewer(&mut self) {
        let preset = if self.sidebar_visible || self.list_visible {
            Preset::PreviewOnly
        } else {
            self.preview_restore.take().unwrap_or_default()
        };
        self.set_layout(preset);
    }

    pub fn set_layout(&mut self, preset: Preset) {
        self.reveal_viewer();
        self.navigation_collapsed = false;
        self.sidebar_visible = preset.shows(Region::Sidebar);
        self.list_visible = preset.shows(Region::List) && self.changes_present != Some(false);
        if self.keyboard_region().is_some_and(|r| !preset.shows(r)) || (!self.list_visible && self.focus.is_some() && self.keyboard_region().is_none() && self.popup.is_none()) {
            self.focus_after_hiding();
        }
        self.save_preset(preset);
    }

    /// A combination made with individual switches need not match any preset.
    pub fn current_preset(&self) -> Option<Preset> {
        if !self.viewer_visible || (!self.sidebar_visible && self.list_visible) { return None; }
        if self.sidebar_visible && self.settings.layout.shows(Region::List) && (self.list_visible || self.changes_present == Some(false)) {
            return Some(self.settings.layout);
        }
        Some(Preset::from_panels(self.sidebar_visible, self.list_visible))
    }

    /// Automatic clean/dirty transitions must not overwrite the saved layout.
    pub(super) fn remember_parts(&mut self) {
        // Hiding a column is temporary. Only an explicit layout change should
        // replace the user's choice of separate columns with adaptive tabs.
        if self.settings.layout == Preset::Columns { return; }
        if self.settings.layout.shows(Region::List) && (self.list_visible || self.sidebar_visible && self.changes_present == Some(false)) { return; }
        self.save_preset(Preset::from_panels(self.sidebar_visible, self.list_visible || self.changes_present == Some(false)));
    }

    fn save_preset(&mut self, layout: Preset) {
        if self.settings.layout != layout {
            self.preview_restore = (layout == Preset::PreviewOnly).then_some(self.settings.layout);
            self.settings.layout = layout;
            self.settings.save();
        }
    }

    // MARK: Focus

    /// The part the keyboard is in, as far as it can tell.
    pub fn keyboard_region(&self) -> Option<Region> {
        if self.viewer_has_focus() {
            return Some(Region::Viewer);
        }
        if self.terminal_has_focus() {
            return Some(Region::Terminal);
        }
        match self.focus {
            Some(f) if ids::in_graph(f) => Some(Region::Graph),
            Some(f) if f == ids::tree() => Some(Region::Sidebar),
            Some(f) if f == ids::list() || f == ids::commit_message() || f == ids::project_search() => Some(Region::List),
            _ => None,
        }
    }

    /// A part with the keyboard was hidden: the keyboard goes to what shows, the viewer first.
    pub fn focus_after_hiding(&mut self) {
        let shown = self.shown_regions();
        if shown.contains(&Region::Viewer) && self.viewer_visible {
            self.focus_viewer();
        } else if shown.contains(&Region::List) {
            self.focus_list();
        } else if shown.contains(&Region::Sidebar) && self.current_project().is_some() {
            self.focus_tree();
        } else if shown.contains(&Region::Graph) && !(self.tabbed_dock && shown.contains(&Region::Terminal) && !self.history_tab) {
            self.focus_request = Some(ids::graph());
        } else if let Some(id) = shown.contains(&Region::Terminal).then(|| self.selected.and_then(|p| self.active_terminal(p))).flatten() {
            self.focus_terminal_session(id);
        } else {
            self.focus_request = None;
        }
    }
}
