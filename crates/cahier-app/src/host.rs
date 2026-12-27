//! Ce que l'application demande au système : presse-papiers et choix de fichiers. Les essais
//! utilisent `Headless`, qui n'ouvre rien et ne touche pas au presse-papiers de la personne.

use std::path::PathBuf;

pub trait Host {
    fn clipboard_text(&mut self) -> Option<String>;
    fn set_clipboard(&mut self, text: &str);
    fn pick_open(&mut self, images: bool) -> Option<PathBuf>;
    fn pick_save(&mut self, name: &str) -> Option<PathBuf>;
    /// Image du presse-papiers (capture d’écran, image copiée), en PNG.
    fn clipboard_image(&mut self) -> Option<Vec<u8>> {
        None
    }
    fn set_clipboard_image(&mut self, _png: &[u8]) {}
    /// Change à chaque nouveau contenu du presse-papiers ; `None` si le système ne le dit pas.
    fn clipboard_stamp(&mut self) -> Option<u64> {
        None
    }
    /// Le verrouillage des majuscules est actif.
    fn caps_lock(&mut self) -> bool {
        false
    }
    /// Ouvre une adresse `https`, `http` ou `mailto` hors de Cahier.
    fn open_url(&mut self, _url: &str) {}
}

#[derive(Default)]
pub struct Headless {
    pub clipboard: String,
    pub image: Option<Vec<u8>>,
    pub opened: Vec<String>,
    pub caps: bool,
    stamp: u64,
}

impl Host for Headless {
    fn clipboard_text(&mut self) -> Option<String> {
        (!self.clipboard.is_empty()).then(|| self.clipboard.clone())
    }
    fn set_clipboard(&mut self, text: &str) {
        self.clipboard = text.to_string();
        self.image = None;
        self.stamp += 1;
    }
    fn clipboard_image(&mut self) -> Option<Vec<u8>> {
        self.image.clone()
    }
    fn set_clipboard_image(&mut self, png: &[u8]) {
        self.image = Some(png.to_vec());
        self.clipboard.clear();
        self.stamp += 1;
    }
    fn clipboard_stamp(&mut self) -> Option<u64> {
        Some(self.stamp)
    }
    fn caps_lock(&mut self) -> bool {
        self.caps
    }
    fn open_url(&mut self, url: &str) {
        self.opened.push(url.into());
    }
    fn pick_open(&mut self, _images: bool) -> Option<PathBuf> {
        None
    }
    fn pick_save(&mut self, _name: &str) -> Option<PathBuf> {
        None
    }
}
