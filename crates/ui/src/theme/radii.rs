//! Corner radii in logical pixels. The OS owns the outer window shape.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radii {
    pub detail: f32,
    pub checkbox: f32,
    pub scrollbar: f32,
    pub tag: f32,
    pub control: f32,
    pub row: f32,
    pub tab: f32,
    pub card: f32,
    pub list: f32,
    pub preview: f32,
    pub outline: f32,
    pub swatch: f32,
    pub panel: f32,
    pub terminal_shadow: f32,
    pub menu: f32,
    pub popup: f32,
    // Document geometry follows the canvas, independently of the UI font.
    pub highlight: f32,
    pub inline: f32,
    pub gutter: f32,
    pub code_chip: f32,
    pub image: f32,
    pub table: f32,
    pub code_block: f32,
}

impl Radii {
    pub fn new(scale: f32, macos: bool) -> Self {
        let choose = |standard: f32, mac: f32| if macos { mac } else { standard };
        let scaled = |standard, mac| (choose(standard, mac) * scale).round();
        Self {
            detail: scaled(2.0, 2.0),
            checkbox: scaled(3.0, 4.0),
            scrollbar: scaled(3.5, 3.5),
            tag: scaled(4.0, 5.0),
            control: scaled(5.0, 7.0),
            row: scaled(6.0, 8.0),
            tab: scaled(7.0, 9.0),
            card: scaled(8.0, 10.0),
            list: scaled(9.0, 11.0),
            preview: scaled(10.0, 12.0),
            outline: scaled(12.0, 14.0),
            swatch: scaled(6.0, 6.0),
            panel: scaled(5.0, 12.0),
            terminal_shadow: scaled(0.0, 12.0),
            menu: scaled(5.0, 10.0),
            popup: scaled(5.0, 14.0),
            highlight: choose(2.5, 3.0),
            inline: choose(3.0, 4.0),
            gutter: choose(3.5, 4.0),
            code_chip: choose(4.0, 5.0),
            image: choose(5.0, 7.0),
            table: choose(6.0, 8.0),
            code_block: choose(7.0, 10.0),
        }
    }
}

// These follow the geometry of the graphic, independent of the host platform.
pub const HAIRLINE: f32 = 1.0;
pub const GRIP: f32 = 1.5;
pub const CANVAS_SCROLLBAR: f32 = 3.0;
pub const MONOGRAM_RATIO: f32 = 0.28;
pub const ICON_RATIO: f32 = 0.22;

pub fn pill(diameter: f32) -> f32 {
    diameter * 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_keeps_the_original_radii_at_each_ui_scale() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let r = Radii::new(scale, false);
            let s = |v: f32| (v * scale).round();
            assert_eq!([r.control, r.panel, r.menu, r.popup], [s(5.0); 4]);
            assert_eq!(
                [r.detail, r.checkbox, r.scrollbar, r.tag],
                [s(2.0), s(3.0), s(3.5), s(4.0)]
            );
            assert_eq!(
                [r.row, r.tab, r.card, r.list, r.preview, r.outline],
                [s(6.0), s(7.0), s(8.0), s(9.0), s(10.0), s(12.0)]
            );
            assert_eq!(
                [
                    r.highlight,
                    r.inline,
                    r.gutter,
                    r.code_chip,
                    r.image,
                    r.table,
                    r.code_block
                ],
                [2.5, 3.0, 3.5, 4.0, 5.0, 6.0, 7.0]
            );
        }
    }

    #[test]
    fn mac_controls_fit_inside_the_larger_surfaces() {
        let r = Radii::new(1.0, true);
        assert!(r.control < r.menu && r.menu < r.panel && r.panel < r.popup);
        let large = Radii::new(1.5, true);
        assert_eq!(large.panel, r.panel * 1.5);
        assert_eq!(large.code_block, r.code_block);
    }
}
