//! One row for browsing, one for the graph and terminals. Hidden panes yield their space
//! to their siblings. The status bar is reserved by the view before layout.

use crate::geom::Rect;

/// A part of the window, shown or hidden on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Region {
    /// Project selectors and file tree.
    Sidebar,
    /// Changes or Log, with the commit box or the selected commit's details.
    List,
    /// The diff or the file.
    Viewer,
    Graph,
    Terminal,
}

impl Region {
    pub const ALL: [Region; 5] = [Region::Sidebar, Region::List, Region::Viewer, Region::Graph, Region::Terminal];

    pub fn key(self) -> &'static str {
        match self {
            Region::Sidebar => "sidebar",
            Region::List => "list",
            Region::Viewer => "viewer",
            Region::Graph => "graph",
            Region::Terminal => "terminal",
        }
    }

    /// The least it is given across the split it is in: wide in a row, tall in a column. Above or below another part
    /// the viewer may be as short as its `header` (#99): a terminal dragged up over it leaves the file's name and the
    /// buttons.
    fn least(self, axis: Axis, header: f32) -> f32 {
        match (self, axis) {
            (Region::Sidebar, Axis::Row) => 200.0,
            (Region::Sidebar, Axis::Column) => 180.0,
            (Region::List, Axis::Row) => 236.0,
            (Region::List, Axis::Column) => 260.0,
            (Region::Viewer, Axis::Row) => 280.0,
            (Region::Viewer, Axis::Column) => header,
            (Region::Graph, Axis::Row) => 384.0,
            (Region::Graph, Axis::Column) => 120.0,
            (Region::Terminal, Axis::Row) => 260.0,
            (Region::Terminal, Axis::Column) => 120.0,
        }
    }
}

/// How a split lays its children: side by side, left to right, or one above another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Row,
    Column,
}

/// A length the user sets by dragging a line, kept in the settings under `name`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SizeKey {
    SidebarWidth,
    ListWidth,
    GraphHeight,
    TerminalWidth,
}

impl SizeKey {
    pub const ALL: [Self; 4] = [Self::SidebarWidth, Self::ListWidth, Self::GraphHeight, Self::TerminalWidth];

    pub fn name(self) -> &'static str {
        match self {
            Self::SidebarWidth => "sidebarWidth",
            Self::ListWidth => "listWidth",
            Self::GraphHeight => "graphHeight",
            Self::TerminalWidth => "terminalWidth",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    pub fn range(self) -> (f32, f32) {
        match self {
            Self::SidebarWidth => (200.0, 480.0),
            Self::ListWidth => (236.0, 620.0),
            Self::GraphHeight | Self::TerminalWidth => (0.0, f32::INFINITY),
        }
    }

    pub fn default_value(self) -> f32 {
        match self {
            Self::SidebarWidth => 288.0,
            Self::ListWidth => 300.0,
            // Zero indicates an automatic split until the user drags.
            Self::GraphHeight | Self::TerminalWidth => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    pub sidebar_width: f32,
    pub list_width: f32,
    pub graph_height: f32,
    pub terminal_width: f32,
}

impl Default for Sizes {
    fn default() -> Self {
        Self {
            sidebar_width: SizeKey::SidebarWidth.default_value(),
            list_width: SizeKey::ListWidth.default_value(),
            graph_height: SizeKey::GraphHeight.default_value(),
            terminal_width: SizeKey::TerminalWidth.default_value(),
        }
    }
}

impl Sizes {
    pub fn get(&self, key: SizeKey) -> f32 {
        match key {
            SizeKey::SidebarWidth => self.sidebar_width,
            SizeKey::ListWidth => self.list_width,
            SizeKey::GraphHeight => self.graph_height,
            SizeKey::TerminalWidth => self.terminal_width,
        }
    }

    pub fn get_mut(&mut self, key: SizeKey) -> &mut f32 {
        match key {
            SizeKey::SidebarWidth => &mut self.sidebar_width,
            SizeKey::ListWidth => &mut self.list_width,
            SizeKey::GraphHeight => &mut self.graph_height,
            SizeKey::TerminalWidth => &mut self.terminal_width,
        }
    }
}

/// Upper row presets. The two lower tools have their own independent switches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Preset {
    #[default]
    Standard,
    Combined,
    Columns,
    WithoutChanges,
    PreviewOnly,
}

impl Preset {
    pub const ALL: [Self; 5] = [Self::Standard, Self::Combined, Self::Columns, Self::WithoutChanges, Self::PreviewOnly];

    pub fn key(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Combined => "combined",
            Self::Columns => "columns",
            Self::WithoutChanges => "withoutChanges",
            Self::PreviewOnly => "previewOnly",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }

    pub fn title(self) -> String {
        use crate::core::lang::l;
        match self {
            Self::Standard => l("Adaptive", "自适应"),
            Self::Combined => l("Files and Changes Tabs", "文件与变更合并"),
            Self::Columns => l("Three Columns", "独立三栏"),
            Self::WithoutChanges => l("Hide Changes", "关闭变更块"),
            Self::PreviewOnly => l("Hide Projects and Changes", "关闭项目块和变更块"),
        }
    }

    pub fn from_panels(sidebar: bool, list: bool) -> Self {
        if !sidebar { Self::PreviewOnly } else if !list { Self::WithoutChanges } else { Self::Standard }
    }

    pub fn shows(self, region: Region) -> bool {
        match region {
            Region::Sidebar => self != Self::PreviewOnly,
            Region::List => matches!(self, Self::Standard | Self::Combined | Self::Columns),
            _ => true,
        }
    }
}

fn plan() -> Node {
    use Node::{Leaf, Split};
    use Size::{Flex, Length};
    let upper = Split(Axis::Row, vec![
        (Leaf(Region::Sidebar), Length(SizeKey::SidebarWidth)),
        (Leaf(Region::List), Length(SizeKey::ListWidth)),
        (Leaf(Region::Viewer), Flex),
    ]);
    let lower = Split(Axis::Row, vec![
        (Leaf(Region::Graph), Flex),
        (Leaf(Region::Terminal), Length(SizeKey::TerminalWidth)),
    ]);
    Split(Axis::Column, vec![(upper, Flex), (lower, Length(SizeKey::GraphHeight))])
}

enum Node {
    Leaf(Region),
    Split(Axis, Vec<(Node, Size)>),
}

/// How much of a split a child takes: a length the user sets, or what the others leave. Each split has one child
/// that takes what is left; when it is hidden, the last child that shows takes it instead.
#[derive(Clone, Copy)]
enum Size {
    Length(SizeKey),
    Flex,
}

/// A line between two parts of the window, which resizes the one it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Divider {
    /// The length it sets.
    pub key: SizeKey,
    /// The line itself, a pixel wide.
    pub line: Rect,
    /// The split it divides: in a row the line stands upright and moves sideways, in a column it lies flat.
    pub axis: Axis,
    /// +1 when the part it sizes lies before the line (dragging right or down makes it bigger), -1 after.
    pub sign: f32,
    /// The length as laid out, and the least and the most it may be in this window.
    pub length: f32,
    pub least: f32,
    pub most: f32,
}

impl Divider {
    /// The length after dragging the line `moved` (rightwards or downwards) from where it was when it was `start`.
    pub fn dragged(&self, start: f32, moved: f32) -> f32 {
        (start + self.sign * moved).clamp(self.least, self.most)
    }
}

/// Where everything that shows goes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solution {
    pub bounds: Rect,
    pub rects: Vec<(Region, Rect)>,
    pub dividers: Vec<Divider>,
}

impl Solution {
    pub fn rect(&self, region: Region) -> Option<Rect> {
        self.rects.iter().find(|(r, _)| *r == region).map(|(_, rect)| *rect)
    }

    /// Its top edge is the window's: its header is in the title bar's row.
    pub fn at_top(&self, region: Region) -> bool {
        self.rect(region).is_some_and(|r| (r.y - self.bounds.y).abs() < 0.5)
    }

    /// The part in the window's top left corner, under the Mac's traffic lights.
    pub fn top_left(&self) -> Option<Region> {
        let b = self.bounds;
        self.rects.iter().find(|(_, r)| (r.x - b.x).abs() < 0.5 && (r.y - b.y).abs() < 0.5).map(|(region, _)| *region)
    }

    /// The part in the window's top right corner, under the window buttons of Windows and Linux.
    pub fn top_right(&self) -> Option<Region> {
        let b = self.bounds;
        self.rects.iter().find(|(_, r)| (r.right() - b.right()).abs() < 0.5 && (r.y - b.y).abs() < 0.5).map(|(region, _)| *region)
    }

    /// Whose header carries the switches that show and hide the parts: the viewer's, or with the viewer hidden, the
    /// header in the window's top right corner.
    pub fn switches_host(&self) -> Option<Region> {
        if self.rect(Region::Viewer).is_some() { Some(Region::Viewer) } else { self.top_right() }
    }
}

/// The viewer's header and the line under it, at the interface's usual size.
pub const VIEWER_HEADER: f32 = 39.0;

/// Lays out `preset` in `bounds` with the parts in `shown`, at the lengths in `sizes` as far as there is room.
/// `header` is how tall the viewer's header is, with the line under it: the least the viewer is given.
pub fn solve(preset: Preset, shown: &[Region], bounds: Rect, sizes: &Sizes, header: f32) -> Solution {
    let mut solution = Solution { bounds, ..Solution::default() };
    let shown: Vec<_> = shown.iter().copied().filter(|r| preset.shows(*r)).collect();
    let mut sizes = *sizes;
    if sizes.graph_height <= 0.0 {
        sizes.graph_height = bounds.h * 0.40;
    }
    if sizes.terminal_width <= 0.0 {
        sizes.terminal_width = bounds.w * 0.40;
    }
    place(&plan(), bounds, &shown, &sizes, header, &mut solution);
    solution
}

fn visible(node: &Node, shown: &[Region]) -> bool {
    match node {
        Node::Leaf(region) => shown.contains(region),
        Node::Split(_, children) => children.iter().any(|(child, _)| visible(child, shown)),
    }
}

/// The least a node takes along `axis`.
fn least(node: &Node, axis: Axis, shown: &[Region], header: f32) -> f32 {
    match node {
        Node::Leaf(region) => {
            if shown.contains(region) { region.least(axis, header) } else { 0.0 }
        }
        Node::Split(along, children) => {
            let kids: Vec<f32> =
                children.iter().filter(|(c, _)| visible(c, shown)).map(|(c, _)| least(c, axis, shown, header)).collect();
            if kids.is_empty() {
                0.0
            } else if *along == axis {
                kids.iter().sum::<f32>() + (kids.len() - 1) as f32
            } else {
                kids.iter().cloned().fold(0.0, f32::max)
            }
        }
    }
}

fn place(node: &Node, rect: Rect, shown: &[Region], sizes: &Sizes, header: f32, out: &mut Solution) {
    let (axis, children) = match node {
        Node::Leaf(region) => {
            if shown.contains(region) {
                out.rects.push((*region, rect));
            }
            return;
        }
        Node::Split(axis, children) => (*axis, children),
    };
    let kids: Vec<&(Node, Size)> = children.iter().filter(|(c, _)| visible(c, shown)).collect();
    match kids.len() {
        0 => return,
        1 => return place(&kids[0].0, rect, shown, sizes, header, out),
        _ => {}
    }
    let flex = kids.iter().position(|(_, s)| matches!(s, Size::Flex)).unwrap_or(kids.len() - 1);
    let total = if axis == Axis::Row { rect.w } else { rect.h };
    let mins: Vec<f32> = kids.iter().map(|(c, _)| least(c, axis, shown, header)).collect();
    let space = total - (kids.len() - 1) as f32;
    // Each length as set, within its range and no less than what it holds needs. When they leave the flexible part
    // less than it needs, each gives up the same share of what it has over its least, so a window made narrower
    // takes from them all alike rather than from whichever comes last.
    let budget = space - mins[flex];
    let mut lower = vec![0.0; kids.len()];
    let mut higher = vec![0.0; kids.len()];
    let mut wanted = vec![0.0; kids.len()];
    for (i, (_, size)) in kids.iter().enumerate() {
        let Size::Length(key) = size else { continue };
        if i == flex {
            continue;
        }
        let (lo, hi) = key.range();
        lower[i] = lo.max(mins[i]);
        higher[i] = hi.max(lower[i]);
        wanted[i] = sizes.get(*key).round().clamp(lower[i], higher[i]);
    }
    let floor: f32 = lower.iter().sum();
    let over: f32 = wanted.iter().zip(&lower).map(|(w, l)| w - l).sum();
    let room = (budget - floor).max(0.0);
    let mut lengths: Vec<f32> = (0..kids.len())
        .map(|i| if i == flex || over <= room { wanted[i] } else { (lower[i] + (wanted[i] - lower[i]) * room / over).floor() })
        .collect();
    let used: f32 = lengths.iter().enumerate().filter(|&(i, _)| i != flex).map(|(_, l)| l).sum();
    lengths[flex] = (space - used).max(0.0);
    // Dragged, a length may grow until the flexible part is down to its least.
    let ranges: Vec<(f32, f32)> =
        (0..kids.len()).map(|i| (lower[i], (budget - (used - lengths[i])).min(higher[i]).max(lower[i]))).collect();
    let mut at = if axis == Axis::Row { rect.x } else { rect.y };
    for (i, (child, _)) in kids.iter().enumerate() {
        let length = lengths[i];
        let part = match axis {
            Axis::Row => Rect::new(at, rect.y, length, rect.h),
            Axis::Column => Rect::new(rect.x, at, rect.w, length),
        };
        place(child, part, shown, sizes, header, out);
        at += length;
        if i + 1 < kids.len() {
            // The line belongs to the length on the far side of it from the flexible part.
            let owner = if i < flex { i } else { i + 1 };
            let Size::Length(key) = kids[owner].1 else { unreachable!("only the flexible part has no length") };
            let line = match axis {
                Axis::Row => Rect::new(at, rect.y, 1.0, rect.h),
                Axis::Column => Rect::new(rect.x, at, rect.w, 1.0),
            };
            let (least, most) = ranges[owner];
            out.dividers.push(Divider { key, line, axis, sign: if i < flex { 1.0 } else { -1.0 }, length: lengths[owner], least, most });
            at += 1.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lower_tools_share_the_whole_width_in_every_layout() {
        let bounds = Rect::new(0.0, 38.0, 1300.0, 860.0);
        let sizes = Sizes { graph_height: 350.0, terminal_width: 475.0, ..Sizes::default() };
        for preset in Preset::ALL {
            let s = solve(preset, &Region::ALL, bounds, &sizes, VIEWER_HEADER);
            let graph = s.rect(Region::Graph).unwrap();
            let terminal = s.rect(Region::Terminal).unwrap();
            let viewer = s.rect(Region::Viewer).unwrap();
            assert_eq!(graph, Rect::new(0.0, 548.0, 824.0, 350.0));
            assert_eq!(terminal, Rect::new(825.0, 548.0, 475.0, 350.0));
            assert_eq!(viewer.bottom() + 1.0, graph.y);
            assert_eq!(viewer.right(), bounds.right());
        }
    }

    #[test]
    fn either_tool_can_fill_the_lower_row_or_the_whole_window() {
        let bounds = Rect::new(0.0, 0.0, 1280.0, 810.0);
        for tool in [Region::Graph, Region::Terminal] {
            let s = solve(Preset::Standard, &[Region::Viewer, tool], bounds, &Sizes::default(), VIEWER_HEADER);
            assert_eq!(s.rect(tool).unwrap().w, bounds.w);
            let full = solve(Preset::Standard, &[tool], bounds, &Sizes::default(), VIEWER_HEADER);
            assert_eq!(full.rect(tool), Some(bounds));
        }
    }

    fn number(v: f32) -> String {
        if v == v.round() { format!("{}", v as i64) } else { format!("{:.2}", v) }
    }

    fn rect(r: Rect) -> String {
        format!("{},{} {}x{}", number(r.x), number(r.y), number(r.w), number(r.h))
    }

    /// A solution in the words of `Tests/Layout/cases.txt`.
    fn describe(s: &Solution) -> String {
        let mut out = String::new();
        for (region, r) in &s.rects {
            out += &format!("{} {}\n", region.key(), rect(*r));
        }
        for d in &s.dividers {
            let sign = if d.sign > 0.0 { "+" } else { "-" };
            out += &format!("| {} {} {} {} {}...{}\n", d.key.name(), rect(d.line), sign, number(d.length), number(d.least), number(d.most));
        }
        out += &format!("host {}\n", s.switches_host().map_or("none", |r| r.key()));
        out
    }

    /// `standard 1300x860 sidebar list viewer terminal`, then sizes that differ from the defaults (`terminalHeight=500`).
    fn run(input: &str) -> String {
        let mut words = input.split_whitespace();
        let preset = Preset::from_key(words.next().expect("a plan")).expect("a known plan");
        let (w, h) = words.next().expect("a window size").split_once('x').expect("WxH");
        let bounds = Rect::new(0.0, 0.0, w.parse().unwrap(), h.parse().unwrap());
        let mut shown = Vec::new();
        let mut sizes = Sizes::default();
        for word in words {
            if let Some((key, value)) = word.split_once('=') {
                *sizes.get_mut(SizeKey::from_name(key).expect("a known size")) = value.parse().unwrap();
            } else {
                shown.push(*Region::ALL.iter().find(|r| r.key() == word).expect("a known part"));
            }
        }
        describe(&solve(preset, &shown, bounds, &sizes, VIEWER_HEADER))
    }

    const CASES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Tests/Layout/cases.txt");

    /// Each case: `=== name`, the input line, `--->`, then what `describe` says. With DIF_LAYOUT_BLESS set, the file is
    /// written back with what this port says instead, to be read over before it is kept.
    #[test]
    fn cases() {
        let whole = std::fs::read_to_string(CASES).expect("Tests/Layout/cases.txt is read");
        let mut blessed = String::new();
        let mut failures = Vec::new();
        for case in whole.split("=== ").skip(1) {
            let (name, rest) = case.split_once('\n').unwrap();
            let (input, expected) = rest.split_once("--->\n").unwrap_or((rest, ""));
            let actual = run(input.trim());
            if actual.trim() != expected.trim() {
                failures.push(format!("=== {name}\nexpected:\n{expected}\nactual:\n{actual}"));
            }
            blessed += &format!("=== {name}\n{}\n--->\n{actual}\n", input.trim());
        }
        if std::env::var_os("DIF_LAYOUT_BLESS").is_some() {
            std::fs::write(CASES, blessed.trim_end().to_string() + "\n").unwrap();
            return;
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn presets_show_exactly_their_own_panels() {
        let bounds = Rect::new(0.0, 0.0, 1600.0, 1000.0);
        for preset in Preset::ALL {
            let s = solve(preset, &Region::ALL, bounds, &Sizes::default(), VIEWER_HEADER);
            for region in Region::ALL {
                assert_eq!(s.rects.iter().filter(|(r, _)| *r == region).count(), usize::from(preset.shows(region)), "{preset:?} {region:?}");
            }
            // The parts and the lines between them cover the window, with nothing over anything else.
            let area: f32 = s.rects.iter().map(|(_, r)| r.w * r.h).sum::<f32>() + s.dividers.iter().map(|d| d.line.w * d.line.h).sum::<f32>();
            assert!((area - bounds.w * bounds.h).abs() < 0.5, "{preset:?}");
        }
    }

    #[test]
    fn a_hidden_part_gives_its_room_to_the_others() {
        let bounds = Rect::new(0.0, 0.0, 1300.0, 860.0);
        for preset in Preset::ALL {
            for hidden in Region::ALL {
                let shown: Vec<Region> = Region::ALL.into_iter().filter(|r| *r != hidden).collect();
                let s = solve(preset, &shown, bounds, &Sizes::default(), VIEWER_HEADER);
                assert!(s.rect(hidden).is_none());
                let area: f32 = s.rects.iter().map(|(_, r)| r.w * r.h).sum::<f32>() + s.dividers.iter().map(|d| d.line.w * d.line.h).sum::<f32>();
                assert!((area - bounds.w * bounds.h).abs() < 0.5, "{preset:?} without {hidden:?}");
            }
        }
    }

    #[test]
    fn dragging_keeps_to_the_room_there_is() {
        let s = solve(Preset::Standard, &Region::ALL, Rect::new(0.0, 0.0, 1300.0, 860.0), &Sizes::default(), VIEWER_HEADER);
        let terminal = s.dividers.iter().find(|d| d.key == SizeKey::GraphHeight).unwrap();
        // Up makes the terminals taller, as far as the viewer's least.
        assert_eq!(terminal.dragged(280.0, -100.0), 380.0);
        assert_eq!(terminal.dragged(280.0, -10_000.0), terminal.most);
        assert_eq!(terminal.dragged(280.0, 10_000.0), 120.0);
    }

    #[test]
    fn dragging_the_lower_row_leaves_room_for_the_commit_editor() {
        let bounds = Rect::new(0.0, 0.0, 1300.0, 860.0);
        let sizes = Sizes { graph_height: 2000.0, ..Sizes::default() };
        let covered = solve(Preset::Standard, &Region::ALL, bounds, &sizes, 53.0);
        for r in [Region::Viewer, Region::Sidebar, Region::List] {
            assert_eq!(covered.rect(r).unwrap().h, 260.0);
        }
    }
}
