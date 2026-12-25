//! Which parts of the window show, and the floor plan that places them (#43).

use super::{ids, App};
use crate::geom::Rect;
use crate::layout::{self, Preset, Region, Solution};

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
        let mut shown: Vec<Region> = self.available_regions().into_iter().filter(|r| self.is_on(*r)).collect();
        if self.tools_maximized && shown.iter().any(|r| matches!(r, Region::Graph | Region::Terminal)) {
            shown.retain(|r| matches!(r, Region::Graph | Region::Terminal));
        }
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

    /// Switch ownership of the dock without touching a running shell or its scrollback.
    pub(super) fn switch_project(&mut self, next: Option<super::project::ProjectId>) {
        if self.selected == next { return; }
        let visible = self.terminals.visible;
        let focused = self.terminal_has_focus() || self.terminals.focused(self.focus_request).is_some();
        if let Some(p) = self.current_project_mut() {
            p.terminal_was_visible = visible;
        }
        self.selected = next;
        self.terminals.visible = self.current_project().is_some_and(|p| p.terminal_was_visible && self.terminals.has_sessions(p.id));
        self.terminals.pane_rects.clear();
        self.restore_upper_panels();
        self.changes_present = None;
        self.files_tab = false;
        self.sync_changes_visibility();
        if focused {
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
        if !present && self.keyboard_region() == Some(Region::List) {
            self.focus_after_hiding();
        }
    }

    pub(super) fn restore_upper_panels(&mut self) {
        self.tools_maximized = false;
        self.terminals.maximized = false;
        self.terminals.motion = None;
    }

    pub fn toggle_viewer(&mut self) {
        let covered = self.tools_maximized || self.terminals.maximized;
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
        if !self.viewer_visible && self.shown_regions().contains(&Region::Viewer) {
            self.viewer_visible = true;
        }
        if self.current_project().is_none() || self.needs_missing_git() || !(self.settings.graph_visible || self.terminals.visible) {
            self.tools_maximized = false;
        }
    }

    pub fn hide_terminals(&mut self) {
        self.hide_terminal();
        self.ensure_something_shows();
        if self.tools_maximized {
            self.focus_request = Some(ids::graph());
        }
    }

    pub fn reveal_viewer(&mut self) {
        self.restore_upper_panels();
        self.viewer_visible = true;
    }

    pub fn toggle_graph_panel(&mut self) {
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

    pub fn toggle_tools_maximized(&mut self) {
        if self.terminals.maximized {
            self.toggle_maximized_terminal();
            self.tools_maximized = false;
            return;
        }
        if !self.settings.graph_visible && !self.terminals.visible {
            return;
        }
        self.tools_maximized = !self.tools_maximized;
        if self.tools_maximized && !matches!(self.keyboard_region(), Some(Region::Graph | Region::Terminal)) {
            if self.settings.graph_visible && !(self.tabbed_dock && self.terminals.visible && !self.history_tab) {
                self.focus_request = Some(ids::graph());
            } else {
                self.focus_after_hiding();
            }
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
