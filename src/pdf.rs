//! Print the same scenes as the Markdown viewer, at 192 dpi. Stream one page at a time.
use crate::{
    draw::{Images, Scene},
    text::Typesetter,
};
use cpui_render::Renderer;
use diffcode_ui::platform::{A4, PdfDocument};
use std::{
    io::{self, Seek, Write},
    path::Path,
};

pub fn write(path: &Path, doc: &mut dyn PdfDocument) -> io::Result<()> {
    let mut renderer = Renderer::offscreen(A4.w, A4.h, 2., cpui::Color::hex(0xffffff))
        .map_err(|e| io::Error::other(e.to_string()))?;
    let images = Images::default();
    let fonts = renderer.font_system().clone();
    let backend = Typesetter {
        fonts: &fonts,
        images: &images,
        terminal: cpui::FontKind::Mono,
    };
    let pages = doc.paginate(A4, &backend);
    let (w, h) = (A4.w * 0.75, A4.h * 0.75);
    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    let mut offsets = Vec::new();
    writeln!(file, "%PDF-1.4")?;
    macro_rules! object {
        () => {
            offsets.push(file.stream_position()?);
            writeln!(file, "{} 0 obj", offsets.len())?;
        };
    }
    object!();
    writeln!(file, "<< /Type /Catalog /Pages 2 0 R >>\nendobj")?;
    object!();
    write!(file, "<< /Type /Pages /Count {pages} /Kids [")?;
    for i in 0..pages {
        write!(file, " {} 0 R", 3 + 3 * i)?
    }
    writeln!(file, " ] >>\nendobj")?;
    let mut scene = Scene::default();
    for i in 0..pages {
        scene.begin(2., A4.w, A4.h);
        doc.paint(i, &mut scene, &backend);
        scene.finish(fonts.revision());
        renderer.draw(|f| scene.render(f, &images, false));
        let snapshot = renderer.snapshot().unwrap();
        let rgb: Vec<_> = snapshot
            .pixels
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
            .collect();
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&rgb, 4);
        object!();
        writeln!(
            file,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {} 0 R /Resources << /XObject << /PageImage {} 0 R >> >> >>\nendobj",
            4 + 3 * i,
            5 + 3 * i
        )?;
        let commands = format!("q {w} 0 0 {h} 0 0 cm /PageImage Do Q\n");
        object!();
        writeln!(
            file,
            "<< /Length {} >>\nstream\n{commands}endstream\nendobj",
            commands.len()
        )?;
        object!();
        writeln!(
            file,
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream",
            snapshot.width,
            snapshot.height,
            compressed.len()
        )?;
        file.write_all(&compressed)?;
        writeln!(file, "\nendstream\nendobj")?;
    }
    let xref = file.stream_position()?;
    let size = offsets.len() + 1;
    writeln!(file, "xref\n0 {size}\n0000000000 65535 f ")?;
    for pos in offsets {
        writeln!(file, "{pos:010} 00000 n ")?
    }
    writeln!(
        file,
        "trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
    )?;
    file.persist(path)?;
    Ok(())
}
