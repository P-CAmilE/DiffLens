//! Layout choices in Settings and View.

use crate::app::App;
use crate::geom::{Color, Point, Rect, Size};
use crate::layout::{self, Preset, Region};
use crate::ui::{Id, Ui};

/// The orange dot of a terminal that rang while hidden.
pub(super) fn attention_dot(ui: &mut Ui, rect: Rect) {
    let t = ui.theme;
    let d = 6.0;
    let color = Color::hex(if t.dark { 0xFF9F0A } else { 0xFF9500 });
    ui.painter.fill_ellipse(Point::new(rect.right() - 3.0 - d / 2.0, rect.y + 3.0 + d / 2.0), d / 2.0, d / 2.0, color);
}

/// Where the parts of a plan lie when it is drawn in `area`: laid out at a size where everything fits, then scaled down,
/// so the drawing has the plan's proportions rather than the parts' least sizes.
pub fn plan_rects(preset: Preset, drawn: &[Region], area: Rect, gap: f32) -> Vec<(Region, Rect)> {
    let big = Rect::new(0.0, 0.0, 1500.0, 940.0);
    let solution = layout::solve(preset, drawn, big, &layout::Sizes::default(), layout::VIEWER_HEADER);
    let (sx, sy) = (area.w / big.w, area.h / big.h);
    solution
        .rects
        .iter()
        .map(|(region, r)| {
            // Each part keeps clear of the next by `gap`, and the outer ones meet the drawing's edge.
            let (x0, y0, x1, y1) = (area.x + r.x * sx, area.y + r.y * sy, area.x + r.right() * sx, area.y + r.bottom() * sy);
            let left = if r.x > 0.5 { x0 + gap / 2.0 } else { x0 };
            let top = if r.y > 0.5 { y0 + gap / 2.0 } else { y0 };
            let right = if r.right() < big.w - 0.5 { x1 - gap / 2.0 } else { x1 };
            let bottom = if r.bottom() < big.h - 0.5 { y1 - gap / 2.0 } else { y1 };
            (*region, Rect::new(left, top, (right - left).max(0.0), (bottom - top).max(0.0)))
        })
        .collect()
}

/// A floor plan in shades of the text colour, outlined: the viewer faintest, then the sidebar, the list, and the
/// terminals strongest. Shades of the text read on any background; the window's own colours all but vanished on a
/// dark one.
pub fn draw_picture(ui: &mut Ui, preset: Preset, area: Rect) {
    let t = ui.theme;
    if preset == Preset::Standard {
        let label = crate::core::lang::l("Auto", "自动");
        ui.label_with(area, &label, t.font(10.0), t.text, crate::ui::Align::Center, crate::paint::Overflow::Clip);
    } else {
        let regions = if preset == Preset::Combined { &Region::ALL[1..] } else { &Region::ALL[..] };
        for (region, rect) in plan_rects(preset, regions, area, 2.0) {
            let strength = match region {
                Region::Viewer => 0.18,
                Region::Sidebar => 0.32,
                Region::List => 0.48,
                Region::Graph => 0.56,
                Region::Terminal => 0.74,
            };
            ui.round(rect.inset(1.0), t.s(2.0), t.text.alpha(strength));
        }
    }
    ui.painter.stroke_round_rect(area.inset(0.5), t.s(4.0), 1.0, t.text.alpha(0.55));
}

/// The floor plans in a row, small, for Settings: the one in use outlined.
pub fn settings_choices(app: &mut App, ui: &mut Ui, right: f32, cy: f32) {
    let t = ui.theme;
    let size = Size::new(t.s(36.0), t.s(26.0));
    let gap = t.s(4.0);
    let mut x = right - (size.w + gap) * Preset::ALL.len() as f32 + gap;
    for preset in Preset::ALL {
        let rect = Rect::new(x, cy - size.h / 2.0, size.w, size.h);
        let r = ui.interact(Id::new("set-layout").with(preset.key()), rect);
        let selected = app.current_preset() == Some(preset);
        if r.hovered && !selected {
            ui.round(rect, t.s(6.0), t.hover);
        }
        draw_picture(ui, preset, rect.inset(t.s(3.0)));
        if selected {
            ui.painter.stroke_round_rect(rect.inset(0.75), t.s(6.0), 1.5, t.accent);
        }
        ui.tooltip(&r, &preset.title());
        if r.clicked {
            app.set_layout(preset);
        }
        x += size.w + gap;
    }
}
