//! `cahier [fichier.dpr]` ouvre la fenêtre.
//! `cahier --rejouer script.json --captures dossier [fichier.dpr]` rejoue des événements et écrit
//! des PNG à 100 % et 150 %, sans fenêtre (`--exemple` : le cours d'exemple).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

use cahier_app::{App, InputEvent};
use cahier_core::{Editor, template};

const USAGE: &str = "usage : cahier [fichier.dpr] | cahier --rejouer script.json --captures dossier [fichier.dpr | --exemple]";

fn write_png(path: &Path, pix: vello_cpu::Pixmap) -> Result<(), Box<dyn std::error::Error>> {
    let (w, h) = (u32::from(pix.width()), u32::from(pix.height()));
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    // Le fond est opaque : alpha prémultiplié et droit coïncident.
    encoder
        .write_header()?
        .write_image_data(pix.data_as_u8_slice())?;
    Ok(())
}

fn replay(
    script: &Path,
    out: &Path,
    open: Option<&Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(out)?;
    // Les scripts nomment les fichiers par rapport à eux-mêmes et au dossier de sortie.
    let here = script.parent().unwrap_or(Path::new("."));
    let text = std::fs::read_to_string(script)?
        .replace("$COURS", &here.display().to_string().replace('\\', "/"))
        .replace("$DOSSIER", &out.display().to_string().replace('\\', "/"));
    let events: Vec<InputEvent> = serde_json::from_str(&text)?;
    // Récents et récupération restent dans le dossier de l'essai.
    let mut app = App::blank(out.join("etat"));
    match open {
        // Le cours d'exemple, au contenu inventé.
        Some(p) if p == Path::new("--exemple") => {
            app = App::new(Editor::new(template::sample()), out.join("etat"));
        }
        Some(path) => app.open(path),
        None => {}
    }
    app.start_system_spelling();
    app.finish_checking();
    for (i, event) in events.iter().enumerate() {
        match event {
            InputEvent::Capture { name } => {
                if !name
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
                {
                    return Err(format!("nom de capture invalide : {name}").into());
                }
                let scale = app.scale;
                app.tooltip_ready = true;
                // Un premier rendu demande la vérification, qu'on attend avant la photo.
                app.finish_checking();
                for (s, suffix) in [(1.0, ""), (1.5, "@150")] {
                    app.scale = s;
                    write_png(&out.join(format!("{name}{suffix}.png")), app.render())?;
                }
                app.scale = scale;
            }
            other => {
                app.handle(other)
                    .map_err(|e| format!("événement {} : {e}", i + 1))?;
                // Les réponses attendues arrivent avant l'événement suivant.
                if !matches!(other, InputEvent::Text { .. }) {
                    app.finish_checking();
                }
            }
        }
    }
    Ok(())
}

/// Récents, récupération et réglages. Sous Linux, le dossier de données du MCP.
#[cfg(not(windows))]
fn state_dir() -> PathBuf {
    cahier_mcp::live::data_dir()
}

#[cfg(windows)]
fn state_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("Cahier")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["--rejouer", script, "--captures", out, rest @ ..] if rest.len() <= 1 => replay(
            Path::new(script),
            Path::new(out),
            rest.first().map(Path::new),
        ),
        [] => cahier_app::window::run(App::blank(state_dir()), None, false),
        ["--essai-fenetre-cachee", dir, rest @ ..] if rest.len() <= 1 => cahier_app::window::run(
            App::blank(PathBuf::from(dir)),
            rest.first().map(PathBuf::from),
            true,
        ),
        [file] if !file.starts_with('-') => {
            cahier_app::window::run(App::blank(state_dir()), Some(file.into()), false)
        }
        _ => Err(USAGE.into()),
    }
}
