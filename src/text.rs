//! Byte-addressed editor layouts. The display list and hit testing share CPUI's shaped clusters.
use cpui::{FontSystem, FontWeight, TextDirection};
use diffcode_ui::{
    geom::{Color, Point, Rect, Size},
    paint::*,
};
use std::{ops::Range, rc::Rc, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

pub struct Typesetter<'a> {
    pub fonts: &'a FontSystem,
    pub images: &'a crate::draw::Images,
    pub terminal: cpui::FontKind,
}

impl Typesetter<'_> {
    fn face(&self, f: Font) -> cpui::Font {
        let kind = match f.kind {
            FontKind::Ui => cpui::FontKind::Ui,
            FontKind::Mono => cpui::FontKind::Mono,
            FontKind::Terminal => self.terminal,
            FontKind::Math => cpui::FontKind::Math,
        };
        let mut font = cpui::Font::new(kind, f.size).weight(FontWeight(f.weight.value()));
        font.italic = f.italic;
        font
    }
}

impl Backend for Typesetter<'_> {
    fn metrics(&self, font: Font) -> FontMetrics {
        let m = self.fonts.metrics(self.face(font));
        FontMetrics {
            ascent: m.ascent,
            descent: m.descent,
            char_width: m.cell,
        }
    }
    fn image_size(&self, source: &ImageSource) -> Option<Size> {
        self.images.size(source)
    }
    fn layout(&self, request: &TextRequest) -> Rc<dyn TextLayout> {
        Rc::new(Shared(Rc::new(Layout::new(
            self.fonts,
            self.face(request.style.font),
            request,
        ))))
    }
}

#[derive(PartialEq)]
struct Run {
    bytes: Range<usize>,
    font: cpui::Font,
    x: f32,
    color: Option<Color>,
}
#[derive(PartialEq)]
struct Line {
    start: usize,
    width: f32,
    stops: Vec<(usize, f32)>,
    runs: Vec<Run>,
}
#[derive(PartialEq)]
pub struct Layout {
    text: Arc<str>,
    lines: Vec<Line>,
    height: f32,
    ascent: f32,
    truncated: bool,
}

fn elide(fonts: &FontSystem, font: cpui::Font, text: &str, max: f32, middle: bool) -> String {
    let cuts: Vec<_> = text
        .grapheme_indices(true)
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let mut lo = 0;
    let mut hi = cuts.len() - 1;
    let candidate = |n: usize| {
        let tail = if middle { n.div_ceil(2) } else { 0 };
        format!(
            "{}…{}",
            &text[..cuts[n - tail]],
            &text[cuts[cuts.len() - 1 - tail]..]
        )
    };
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fonts.measure(font, &candidate(mid)) <= max {
            lo = mid
        } else {
            hi = mid - 1
        }
    }
    candidate(lo)
}

impl Layout {
    fn new(fonts: &FontSystem, font: cpui::Font, request: &TextRequest) -> Self {
        let style = &request.style;
        let metrics = fonts.metrics(font);
        let max = style.max_width.unwrap_or(f32::INFINITY).max(1.0);
        let truncated = matches!(
            style.overflow,
            Overflow::Ellipsis | Overflow::EllipsisMiddle
        ) && max.is_finite()
            && fonts.measure(font, &request.text) > max;
        let text: Arc<str> = if truncated {
            elide(
                fonts,
                font,
                &request.text,
                max,
                style.overflow == Overflow::EllipsisMiddle,
            )
            .into()
        } else {
            request.text.clone()
        };
        let mut lines = vec![];
        let mut start = 0;
        let tab = (metrics.cell * style.tab_width.max(1) as f32).max(1.);
        for paragraph in text.split('\n') {
            let end = start + paragraph.len();
            loop {
                let mut stop = end;
                if style.overflow == Overflow::Wrap && max.is_finite() {
                    let mut x = 0.;
                    let mut last_break = None;
                    for (i, g) in text[start..end].grapheme_indices(true) {
                        x = if g == "\t" {
                            ((x / tab).floor() + 1.) * tab
                        } else {
                            x + fonts.measure(font, g)
                        };
                        if x > max && i > 0 {
                            stop = last_break.unwrap_or(start + i);
                            break;
                        }
                        if g.trim().is_empty() {
                            last_break = Some(start + i + g.len())
                        }
                    }
                }
                let mut line = Line {
                    start,
                    width: 0.,
                    stops: vec![],
                    runs: vec![],
                };
                // Split only at style and tab boundaries, keeping shaping within each span.
                let mut cuts = vec![start, stop];
                for range in request
                    .runs
                    .iter()
                    .map(|r| &r.range)
                    .chain(&request.bold_ranges)
                {
                    for i in [range.start as usize, range.end as usize] {
                        if i > start && i < stop && text.is_char_boundary(i) {
                            cuts.push(i)
                        }
                    }
                }
                for (i, _) in text[start..stop].match_indices('\t') {
                    cuts.extend([start + i, start + i + 1])
                }
                cuts.sort_unstable();
                cuts.dedup();
                for pair in cuts.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    let span = &text[a..b];
                    let x = line.width;
                    if span == "\t" {
                        line.stops.push((a, x));
                        line.width = ((x / tab).floor() + 1.) * tab;
                        continue;
                    }
                    let at = a as u32;
                    let face = if request.bold_ranges.iter().any(|r| r.contains(&at)) {
                        font.bold()
                    } else {
                        font
                    };
                    let color = request
                        .runs
                        .iter()
                        .rev()
                        .find(|r| r.range.contains(&at))
                        .map(|r| r.color);
                    fonts.clusters(face, span, TextDirection::of(span), |c| {
                        line.stops.push((
                            a + c.range.start,
                            x + c.x + if c.rtl { c.width } else { 0. },
                        ));
                    });
                    line.runs.push(Run {
                        bytes: a..b,
                        font: face,
                        x,
                        color,
                    });
                    line.width += fonts.measure(face, span);
                }
                line.stops.push((stop, line.width));
                line.stops.sort_unstable_by_key(|p| p.0);
                lines.push(line);
                if stop == end {
                    break;
                }
                start = stop;
            }
            start = end + 1;
        }
        Self {
            text,
            lines,
            height: (metrics.ascent + metrics.descent).ceil().max(1.),
            ascent: metrics.ascent,
            truncated,
        }
    }

    pub fn paint(&self, frame: &mut cpui::Frame<'_>, at: Point, color: Color, clip: cpui::Rect) {
        for (i, line) in self.lines.iter().enumerate() {
            let top = at.y + i as f32 * self.height;
            if top + self.height < clip.y || top > clip.y + clip.h {
                continue;
            }
            for r in &line.runs {
                frame.text(
                    r.font,
                    (at.x + r.x, top + self.ascent),
                    &self.text[r.bytes.clone()],
                    crate::draw::color(r.color.unwrap_or(color)),
                    clip,
                );
            }
        }
    }
}
impl Line {
    fn x(&self, byte: usize) -> f32 {
        self.stops[self
            .stops
            .partition_point(|p| p.0 <= byte)
            .saturating_sub(1)]
        .1
    }
}
#[derive(Clone)]
pub struct Shared(pub Rc<Layout>);
impl std::ops::Deref for Shared {
    type Target = Layout;
    fn deref(&self) -> &Layout {
        &self.0
    }
}
impl TextLayout for Shared {
    fn buffer_bytes(&self) -> usize {
        size_of::<Layout>()
            + self.lines.capacity() * size_of::<Line>()
            + self
                .lines
                .iter()
                .map(|line| {
                    line.stops.capacity() * size_of::<(usize, f32)>()
                        + line.runs.capacity() * size_of::<Run>()
                })
                .sum::<usize>()
            + if self.truncated { self.text.len() } else { 0 }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn size(&self) -> Size {
        Size::new(
            self.lines.iter().map(|l| l.width).fold(0., f32::max),
            self.height * self.lines.len() as f32,
        )
    }
    fn line_count(&self) -> usize {
        self.lines.len()
    }
    fn baseline(&self) -> f32 {
        self.ascent
    }
    fn is_truncated(&self) -> bool {
        self.truncated
    }
    fn hit_test(&self, p: Point) -> usize {
        let line = &self.lines[((p.y / self.height) as usize).min(self.lines.len() - 1)];
        line.stops
            .iter()
            .min_by(|a, b| (p.x - a.1).abs().total_cmp(&(p.x - b.1).abs()))
            .unwrap()
            .0
    }
    fn caret(&self, byte: usize) -> Caret {
        let i = self
            .lines
            .partition_point(|l| l.start <= byte)
            .saturating_sub(1);
        Caret {
            x: self.lines[i].x(byte),
            top: i as f32 * self.height,
            height: self.height,
        }
    }
    fn range_rects(&self, range: Range<usize>) -> Vec<Rect> {
        self.lines
            .iter()
            .enumerate()
            .filter_map(|(i, l)| {
                let a = range.start.max(l.start);
                let b = range.end.min(l.stops.last()?.0);
                let (x, y) = (l.x(a), l.x(b));
                (a < b).then(|| {
                    Rect::new(x.min(y), i as f32 * self.height, (y - x).abs(), self.height)
                })
            })
            .collect()
    }
    fn clusters(&self, _: &str) -> Vec<(usize, f32)> {
        self.lines[0].stops.clone()
    }
}

/// Whether a family is a Nerd Font (`MesloLGM Nerd Font`, `… Nerd Font Mono`, the older `Hack NF`, `… NFM`) or one of
/// Cascadia's Powerline cuts: the faces with the icons shell prompts such as oh-my-posh and Starship draw from the
/// Private Use Area (#117), and the place in which to try them, if one. Mono cuts come first, as they keep an icon to
/// the one cell the terminal gives it.
fn icon_family_rank(lower: &str) -> Option<u8> {
    let last = lower.rsplit(' ').next().unwrap_or("");
    if lower.contains("nerd font mono") || last == "nfm" {
        Some(0)
    } else if lower.contains("nerd font propo") || last == "nfp" {
        Some(2)
    } else if lower.contains("nerd font") || last == "nf" {
        Some(1)
    } else if lower == "cascadia mono pl" || lower == "cascadia code pl" {
        Some(3)
    } else {
        None
    }
}

pub fn ordered_icon_families<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    // Only the ASCII markers above are case-insensitive. Reuse the same
    // scratch space for every family and own just the matching names.
    let mut lower = String::new();
    let mut found: Vec<_> = names
        .into_iter()
        .filter_map(|name| {
            lower.clear();
            lower.push_str(name);
            lower.make_ascii_lowercase();
            icon_family_rank(&lower).map(|rank| (rank, name))
        })
        .collect();
    found.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    found.dedup_by(|a, b| a.1 == b.1);
    found.into_iter().map(|(_, n)| n.to_owned()).collect()
}
