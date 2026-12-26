//! Build one display list during App::ui. CPUI can replay it for multiple damage regions
//! without repeating any input or repository actions.
use crate::text::Layout;
use cpui::{FillRule, Frame, LineCap, LineJoin, Path, StrokeStyle};
use difflens_ui::{
    geom::{Color, Point, Rect, Size},
    paint::*,
};
use image::RgbaImage;
use std::{cell::RefCell, io::Cursor, rc::Rc};

pub fn color(c: Color) -> cpui::Color {
    cpui::Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}
pub fn rect(r: Rect) -> cpui::Rect {
    cpui::Rect::new(r.x, r.y, r.w, r.h)
}

pub fn decode(bytes: &[u8]) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(32768);
    limits.max_image_height = Some(32768);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}
pub struct Images {
    pixels: RefCell<RenderCache<Option<Rc<RgbaImage>>>>,
    sizes: RefCell<RenderCache<Option<Size>>>,
}
impl Default for Images {
    fn default() -> Self {
        Self {
            pixels: RefCell::new(RenderCache::new(32 * 1024 * 1024, 256)),
            sizes: RefCell::new(RenderCache::new(16 * 1024, 256)),
        }
    }
}
impl Images {
    pub fn size(&self, source: &ImageSource) -> Option<Size> {
        if let Some(size) = self.sizes.borrow_mut().get(source.id) {
            return *size;
        }
        self.get(source)
            .map(|img| Size::new(img.width() as f32, img.height() as f32))
    }
    fn get(&self, source: &ImageSource) -> Option<Rc<RgbaImage>> {
        let mut cache = self.pixels.borrow_mut();
        if let Some(img) = cache.get(source.id) {
            return img.clone();
        }
        let img = decode(&source.bytes).map(|i| Rc::new(i.into_rgba8()));
        let bytes = img.as_ref().map_or(0, |i| i.as_raw().capacity());
        // Keep metadata independently so even images larger than the cache
        // never need to be decoded again just to measure the page.
        let size = img
            .as_ref()
            .map(|i| Size::new(i.width() as f32, i.height() as f32));
        self.sizes
            .borrow_mut()
            .insert(source.id, size, size_of::<Option<Size>>());
        cache.insert(source.id, img.clone(), bytes);
        img
    }
}

#[derive(PartialEq)]
enum Op {
    Box(Rect, f32, Option<f32>, Color),
    Shape(Path, FillRule, Option<(f32, f32)>, Color),
    Text(Rc<Layout>, Point, Color),
    Image(ImageSource, Rect, f32),
    Shadow(Rect, f32, f32, Color),
}
#[derive(Default)]
pub struct Scene {
    scale: f32,
    clips: Vec<cpui::Rect>,
    ops: Vec<(cpui::Rect, Op)>,
    overlay_start: Option<usize>,
    previous_overlay: Option<usize>,
    recorded: usize,
    changed: bool,
    revision: u64,
    font_revision: u64,
}
impl Scene {
    pub fn begin(&mut self, scale: f32, w: f32, h: f32) {
        self.recorded = 0;
        self.previous_overlay = self.overlay_start.take();
        if self.scale != scale {
            self.changed = true;
        }
        self.clips.clear();
        self.clips.push(cpui::Rect::new(0., 0., w, h));
        self.scale = scale;
    }
    fn push(&mut self, op: Op) {
        let clip = *self.clips.last().unwrap();
        if clip.w <= 0. || clip.h <= 0. {
            return;
        }
        // Compare in place. Keeping one list also keeps the previous frame's
        // layouts alive for comparison without allocating a second display list.
        let next = (clip, op);
        if let Some(old) = self.ops.get_mut(self.recorded) {
            if *old != next {
                *old = next;
                self.changed = true;
            }
        } else {
            self.ops.push(next);
            self.changed = true;
        }
        self.recorded += 1;
    }
    pub fn finish(&mut self, font_revision: u64) -> u64 {
        self.changed |= self.overlay_start != self.previous_overlay;
        if self.changed || self.ops.len() != self.recorded || self.font_revision != font_revision {
            self.ops.truncate(self.recorded);
            self.revision = self.revision.wrapping_add(1);
            self.font_revision = font_revision;
            self.changed = false;
        }
        self.revision
    }
    pub fn has_overlays(&self) -> bool {
        self.overlay_start.is_some_and(|start| start < self.ops.len())
    }

    pub fn render(&self, frame: &mut Frame<'_>, images: &Images, overlay: bool) {
        let (base, popups) = self.ops.split_at(self.overlay_start.unwrap_or(self.ops.len()));
        for (clip, op) in if overlay { popups } else { base } {
            let clip = *clip;
            match op {
                Op::Box(r, radius, None, c) => {
                    frame.rect_clipped(rect(*r), *radius, color(*c), clip)
                }
                Op::Box(r, radius, Some(width), c) => frame.stroke_rounded(
                    rect(*r),
                    *radius,
                    StrokeStyle::new(*width),
                    color(*c),
                    clip,
                ),
                Op::Shape(path, rule, None, c) => frame.fill_path(path, *rule, color(*c), clip),
                Op::Shape(path, _, Some((width, dash)), c) => {
                    let style = StrokeStyle::new(*width)
                        .cap(LineCap::Round)
                        .join(LineJoin::Round);
                    let dashes = [*dash, *dash];
                    frame.stroke_path(
                        path,
                        if *dash > 0. {
                            style.dash(&dashes, 0.)
                        } else {
                            style
                        },
                        color(*c),
                        clip,
                    )
                }
                Op::Text(layout, at, c) => layout.paint(frame, *at, *c, clip),
                Op::Image(src, r, radius) => {
                    if let Some(img) = images.get(src) {
                        let draw = |f: &mut Frame<'_>| {
                            f.pixels_scaled(rect(*r), img.width(), img.height(), img.as_raw(), clip)
                        };
                        if *radius > 0. {
                            let px = (0, 0, i32::MAX, i32::MAX);
                            frame.within_rounded(rect(*r), *radius, (0, 0), px, draw)
                        } else {
                            draw(frame)
                        }
                    }
                }
                Op::Shadow(r, radius, blur, c) => frame.within(clip, |f| {
                    f.shadow(rect(*r), *radius, *blur, 0., color(*c), None)
                }),
            }
        }
    }
}

fn shape(path: &VectorPath, at: Placement) -> Path {
    let x = |p: Point| p.x * at.scale + at.offset.x;
    let y = |p: Point| p.y * at.scale + at.offset.y;
    let mut out = Path::new();
    for cmd in &path.cmds {
        match *cmd {
            PathCmd::MoveTo(a) => out.move_to(x(a), y(a)),
            PathCmd::LineTo(a) => out.line_to(x(a), y(a)),
            PathCmd::QuadTo(a, b) => out.quad_to(x(a), y(a), x(b), y(b)),
            PathCmd::CubicTo(a, b, c) => out.cubic_to(x(a), y(a), x(b), y(b), x(c), y(c)),
            PathCmd::Close => out.close(),
        };
    }
    out
}
fn ellipse(p: Point, rx: f32, ry: f32) -> Path {
    let (x, y) = (p.x, p.y);
    let (a, b) = (rx * 0.5522848, ry * 0.5522848);
    let mut path = Path::new();
    path.move_to(x + rx, y)
        .cubic_to(x + rx, y + b, x + a, y + ry, x, y + ry)
        .cubic_to(x - a, y + ry, x - rx, y + b, x - rx, y)
        .cubic_to(x - rx, y - b, x - a, y - ry, x, y - ry)
        .cubic_to(x + a, y - ry, x + rx, y - b, x + rx, y)
        .close();
    path
}
impl Painter for Scene {
    fn begin_overlays(&mut self) {
        self.overlay_start = Some(self.recorded);
    }
    fn scale(&self) -> f32 {
        self.scale
    }
    fn fill_rect(&mut self, r: Rect, c: Color) {
        self.fill_round_rect(r, 0., c)
    }
    fn fill_round_rect(&mut self, r: Rect, radius: f32, c: Color) {
        self.push(Op::Box(r, radius, None, c))
    }
    fn stroke_rect(&mut self, r: Rect, w: f32, c: Color) {
        self.stroke_round_rect(r, 0., w, c)
    }
    fn stroke_round_rect(&mut self, r: Rect, radius: f32, w: f32, c: Color) {
        self.push(Op::Box(r, radius, Some(w), c))
    }
    fn line(&mut self, a: Point, b: Point, w: f32, c: Color) {
        self.dashed_line(a, b, w, 0., c)
    }
    fn dashed_line(&mut self, a: Point, b: Point, w: f32, dash: f32, c: Color) {
        let mut path = Path::new();
        path.move_to(a.x, a.y).line_to(b.x, b.y);
        self.push(Op::Shape(path, FillRule::NonZero, Some((w, dash)), c))
    }
    fn fill_path(&mut self, p: &VectorPath, at: Placement, c: Color) {
        self.push(Op::Shape(
            shape(p, at),
            if p.even_odd {
                FillRule::EvenOdd
            } else {
                FillRule::NonZero
            },
            None,
            c,
        ))
    }
    fn stroke_path(&mut self, p: &VectorPath, at: Placement, w: f32, c: Color) {
        self.push(Op::Shape(shape(p, at), FillRule::NonZero, Some((w, 0.)), c))
    }
    fn fill_ellipse(&mut self, p: Point, rx: f32, ry: f32, c: Color) {
        self.push(Op::Shape(ellipse(p, rx, ry), FillRule::NonZero, None, c))
    }
    fn stroke_ellipse(&mut self, p: Point, rx: f32, ry: f32, w: f32, c: Color) {
        self.push(Op::Shape(
            ellipse(p, rx, ry),
            FillRule::NonZero,
            Some((w, 0.)),
            c,
        ))
    }
    fn text(&mut self, layout: &dyn TextLayout, at: Point, c: Color) {
        let shaped = layout
            .as_any()
            .downcast_ref::<crate::text::Shared>()
            .expect("CPUI text layout");
        self.push(Op::Text(shaped.0.clone(), at, c));
    }
    fn image(&mut self, i: &ImageSource, r: Rect) {
        self.image_round(i, r, 0.)
    }
    fn image_round(&mut self, i: &ImageSource, r: Rect, radius: f32) {
        self.push(Op::Image(i.clone(), r, radius))
    }
    fn shadow(&mut self, r: Rect, radius: f32, blur: f32, c: Color) {
        self.push(Op::Shadow(r, radius, blur, c))
    }
    fn push_clip(&mut self, r: Rect) {
        self.clips
            .push(self.clips.last().unwrap().intersect(rect(r)))
    }
    fn pop_clip(&mut self) {
        if self.clips.len() > 1 {
            self.clips.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncached_large_images_still_measure_and_draw() {
        let images = Images {
            pixels: RefCell::new(RenderCache::new(64, 2)),
            ..Default::default()
        };
        let source = ImageSource::new(crate::platform::icon());
        let original = images.get(&source).unwrap();
        assert!(images.pixels.borrow_mut().get(source.id).is_none());
        assert_eq!(
            images.size(&source),
            Some(Size::new(original.width() as f32, original.height() as f32))
        );
        assert_eq!(images.get(&source).unwrap().as_raw(), original.as_raw());
    }

    #[test]
    fn deleted_ops_clips_and_font_changes_invalidate_the_canvas() {
        let mut scene = Scene::default();
        let mut record = |clip, show, fonts| {
            scene.begin(1., 100., 100.);
            scene.push_clip(Rect::new(0., 0., clip, 100.));
            scene.fill_rect(Rect::new(0., 0., 100., 100.), Color::BLACK);
            if show {
                scene.fill_rect(Rect::new(2., 2., 1., 12.), Color::WHITE);
            }
            scene.pop_clip();
            scene.finish(fonts)
        };
        let start = record(100., true, 0);
        assert_eq!(record(100., true, 0), start);
        let hidden = record(100., false, 0);
        assert_ne!(hidden, start);
        let clipped = record(50., false, 0);
        assert_ne!(clipped, hidden);
        assert_ne!(record(50., false, 1), clipped);
    }
}
