//! Décodage des images du document : PNG, JPEG, GIF, BMP, WebP. Un SVG ou une image abîmée
//! est montré comme un cadre barré.

use std::io::Cursor;
use std::sync::Arc;

use vello_cpu::Pixmap;
use vello_cpu::color::PremulRgba8;

/// `None` : format non lu, image abîmée ou trop grande.
pub fn decode(data: &[u8]) -> Option<Arc<Pixmap>> {
    let mut reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(8192), Some(8192));
    reader.limits(limits);
    let rgba = reader.decode().ok()?.into_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let mut pix = Pixmap::new(w as u16, h as u16);
    for (out, p) in pix.data_mut().iter_mut().zip(rgba.pixels()) {
        let [r, g, b, a] = p.0;
        let mul = |c: u8| (u16::from(c) * u16::from(a) / 255) as u8;
        *out = PremulRgba8 {
            r: mul(r),
            g: mul(g),
            b: mul(b),
            a,
        };
    }
    pix.set_may_have_transparency(true);
    Some(Arc::new(pix))
}
