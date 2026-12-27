//! `cargo run -p cahier-docx --example pages -- fichier.dpr dossier [échelle]` : chaque page en
//! PNG et le tout en PDF, sans fenêtre, pour comparer avec Word.

use std::path::Path;

use cahier_layout::{LayoutEngine, Options, pdf, render};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, out, rest @ ..] = args.as_slice() else {
        return Err("usage : pages fichier.dpr dossier [échelle]".into());
    };
    let scale: f32 = rest.first().map_or(Ok(1.0), |s| s.parse())?;
    let doc = cahier_core::format::open(Path::new(file))?;
    let layout = LayoutEngine::default().layout(&doc, &Options::default());
    std::fs::create_dir_all(out)?;
    println!("{} pages", layout.pages.len());
    std::fs::write(
        Path::new(out).join("cahier.pdf"),
        pdf::export(&layout.pages)?,
    )?;
    for (i, page) in layout.pages.iter().enumerate() {
        let pix = render::page(page, scale);
        let path = Path::new(out).join(format!("p{:03}.png", i + 1));
        let file = std::io::BufWriter::new(std::fs::File::create(path)?);
        let mut enc = png::Encoder::new(file, pix.width().into(), pix.height().into());
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()?
            .write_image_data(pix.data_as_u8_slice())?;
    }
    Ok(())
}
