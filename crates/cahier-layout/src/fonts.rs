//! Polices de la charte, embarquées (OFL 1.1, licences dans `assets/fonts`). Aucune n'est
//! installée sur le PC de la personne.

pub const FILES: [&[u8]; 11] = [
    include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-Italic.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-Bold.ttf"),
    include_bytes!("../assets/fonts/IBMPlexSans-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-Italic.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-Bold.ttf"),
    include_bytes!("../assets/fonts/IBMPlexMono-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/SpaceGrotesk-Regular.ttf"),
    include_bytes!("../assets/fonts/SpaceGrotesk-Medium.ttf"),
    include_bytes!("../assets/fonts/SpaceGrotesk-Bold.ttf"),
];

/// Aux mêmes dimensions que Cambria (OFL 1.1) : les titres gardent leur mise en page là où
/// Cambria manque.
const CALADEA: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/Caladea-Regular.ttf"),
    include_bytes!("../assets/fonts/Caladea-Italic.ttf"),
    include_bytes!("../assets/fonts/Caladea-Bold.ttf"),
    include_bytes!("../assets/fonts/Caladea-BoldItalic.ttf"),
];

/// Contexte Parley : polices du système (lues sur place) et polices embarquées.
pub fn context() -> parley::FontContext {
    let mut cx = parley::FontContext::new();
    for data in FILES {
        cx.collection.register_fonts(
            vello_cpu::peniko::Blob::new(std::sync::Arc::new(data)),
            None,
        );
    }
    office_fonts(&mut cx);
    replace_cambria(&mut cx);
    cx
}

fn replace_cambria(cx: &mut parley::FontContext) {
    use cahier_core::charter::HEADING;
    if cx.collection.family_id(HEADING).is_some() {
        return;
    }
    let as_heading = parley::fontique::FontInfoOverride {
        family_name: Some(HEADING),
        ..Default::default()
    };
    for data in CALADEA {
        cx.collection.register_fonts(
            vello_cpu::peniko::Blob::new(std::sync::Arc::new(data)),
            Some(as_heading.clone()),
        );
    }
}

/// Polices qu'Office télécharge à la demande (Aptos…) : Windows ne les déclare pas. Lues sur
/// place, quand elles existent.
fn office_fonts(cx: &mut parley::FontContext) {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let root = std::path::Path::new(&local).join("Microsoft/FontCache/4/CloudFonts");
    let folders = std::fs::read_dir(root).into_iter().flatten().flatten();
    for folder in folders {
        // Les polices de la charte sont déjà embarquées.
        if folder.file_name().to_string_lossy().starts_with("IBM Plex") {
            continue;
        }
        let files = std::fs::read_dir(folder.path()).into_iter().flatten();
        for file in files.flatten().map(|f| f.path()) {
            if file
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ttf"))
                && let Ok(data) = std::fs::read(&file)
            {
                cx.collection.register_fonts(
                    vello_cpu::peniko::Blob::new(std::sync::Arc::new(data)),
                    None,
                );
            }
        }
    }
}
