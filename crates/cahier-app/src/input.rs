//! Événements d'entrée, indépendants de la fenêtre : `winit` les produit à l'écran, un fichier
//! JSON les produit en essai. Tout le comportement s'essaie ainsi sans ouvrir de fenêtre.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// Coordonnées en pixels logiques de la fenêtre.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputEvent {
    /// Touche : nom Word (`G`, `Entrée`, `Gauche`, `F2`). `text` : le caractère que la
    /// disposition du clavier produit, s'il y en a un (AltGr).
    Key {
        key: String,
        #[serde(default)]
        mods: Modifiers,
        #[serde(default)]
        text: Option<String>,
    },
    /// Texte saisi (clavier, touche morte, IME).
    Text {
        text: String,
    },
    /// En essai : un événement `Text` par caractère, comme une frappe au clavier.
    Type {
        text: String,
    },
    /// Composition IME en cours ; vide quand elle se termine.
    Compose {
        text: String,
    },
    MouseDown {
        x: f32,
        y: f32,
        #[serde(default)]
        mods: Modifiers,
        #[serde(default)]
        clicks: u8,
    },
    /// Clic droit.
    ContextMenu {
        x: f32,
        y: f32,
    },
    MouseMove {
        x: f32,
        y: f32,
        #[serde(default)]
        mods: Modifiers,
    },
    /// Fichier déposé depuis l’Explorateur.
    Drop {
        path: std::path::PathBuf,
        x: f32,
        y: f32,
    },
    /// Image posée dans le presse-papiers d’essai (`path` : un fichier image).
    Clipboard {
        path: std::path::PathBuf,
    },
    MouseUp {
        x: f32,
        y: f32,
    },
    /// `dy` en pixels logiques, positif vers le haut (comme `winit`).
    Wheel {
        dy: f32,
        #[serde(default)]
        mods: Modifiers,
    },
    Resize {
        width: f32,
        height: f32,
        scale: f32,
    },
    /// Appel direct du registre.
    Command {
        id: String,
        #[serde(default)]
        params: serde_json::Value,
    },
    /// Clic sur l'élément d'interface qui porte ce nom (voir `App::targets`) : les scripts
    /// d'essai ne dépendent pas des coordonnées.
    Click {
        on: String,
    },
    /// En essai : placer l'animation d'ouverture à cet instant (millisecondes).
    Splash {
        ms: f32,
    },
    /// En essai : écrire l'écran dans `<nom>.png` (et `<nom>@150.png`).
    Capture {
        name: String,
    },
}
