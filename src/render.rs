//! Draws the scene on the CPU into plain pixels. No graphics card is involved.
use resvg::{tiny_skia, usvg};
use std::sync::Arc;

pub struct Renderer {
    options: usvg::Options<'static>,
}

impl Renderer {
    /// `extra_fonts`: files for letters the bundled font doesn't have (Sinhala, symbols). Missing ones are skipped.
    pub fn new(extra_fonts: &[std::path::PathBuf]) -> Self {
        let mut options = usvg::Options::default();
        {
            let fonts = options.fontdb_mut();
            for font in [
                include_bytes!("../assets/Figtree-Regular.ttf").as_slice(),
                include_bytes!("../assets/Figtree-SemiBold.ttf"),
                include_bytes!("../assets/Figtree-Bold.ttf"),
            ] {
                fonts.load_font_source(usvg::fontdb::Source::Binary(Arc::new(font)));
            }
            for path in extra_fonts {
                let _ = fonts.load_font_file(path);
            }
            fonts.set_sans_serif_family("Figtree");
        }
        options.font_family = "Figtree".into();
        // The scene has no pictures, so nothing in it may ever open a file.
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        Self { options }
    }

    /// Pixels as blue, green, red, unused: the order Windows bitmaps use. None if the picture can't be made.
    pub fn bgrx(&self, svg: &str, width: u32, height: u32) -> Option<Vec<u8>> {
        self.rows(svg, width, 0, height)
    }

    /// Only the rows from `top` up to `bottom`, in the same order.
    pub fn rows(&self, svg: &str, width: u32, top: u32, bottom: u32) -> Option<Vec<u8>> {
        let mut pixels = self.part(svg, width, top, bottom)?.take();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Some(pixels)
    }

    pub fn pixmap(&self, svg: &str, width: u32, height: u32) -> Option<tiny_skia::Pixmap> {
        self.part(svg, width, 0, height)
    }

    fn part(&self, svg: &str, width: u32, top: u32, bottom: u32) -> Option<tiny_skia::Pixmap> {
        let tree = usvg::Tree::from_str(svg, &self.options).ok()?;
        let mut pixmap = tiny_skia::Pixmap::new(width, bottom.checked_sub(top)?)?;
        resvg::render(&tree, tiny_skia::Transform::from_translate(0.0, -(top as f32)), &mut pixmap.as_mut());
        Some(pixmap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_to_windows_order() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><rect width="1" height="1" fill="#112233"/></svg>"##;
        assert_eq!(Renderer::new(&[]).bgrx(svg, 1, 1).unwrap(), [0x33, 0x22, 0x11, 0xff]);
    }
}
