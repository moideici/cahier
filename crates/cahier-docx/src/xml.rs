//! Petites aides de lecture XML. On compare l'espace de noms : `w:r` et `m:r` diffèrent.

pub use roxmltree::Node;

pub const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
pub const M: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
pub const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

pub trait NodeExt<'a, 'i>: Sized {
    fn is(&self, ns: &str, name: &str) -> bool;
    fn name(&self) -> &'a str;
    fn ns(&self) -> &'a str;
    fn elements(&self) -> Vec<Self>;
    /// Premier enfant de ce nom local, quel que soit l'espace de noms.
    fn child(&self, name: &str) -> Option<Self>;
    /// Premier descendant de ce nom local.
    fn find(&self, name: &str) -> Option<Self>;
    /// Attribut par son nom local.
    fn at(&self, name: &str) -> Option<&'a str>;
    /// `val` de l'enfant de ce nom.
    fn val(&self, name: &str) -> Option<&'a str>;
    /// Bascule de Word : présente et non `0`/`false`/`off`.
    fn toggle(&self, name: &str) -> Option<bool>;
    fn num(&self, name: &str) -> Option<f64>;
}

impl<'a, 'i: 'a> NodeExt<'a, 'i> for Node<'a, 'i> {
    fn is(&self, ns: &str, name: &str) -> bool {
        self.is_element()
            && self.tag_name().name() == name
            && self.tag_name().namespace() == Some(ns)
    }
    fn name(&self) -> &'a str {
        self.tag_name().name()
    }
    fn ns(&self) -> &'a str {
        self.tag_name().namespace().unwrap_or("")
    }
    fn elements(&self) -> Vec<Self> {
        self.children().filter(Node::is_element).collect()
    }
    fn child(&self, name: &str) -> Option<Self> {
        self.children()
            .find(|c| c.is_element() && c.tag_name().name() == name)
    }
    fn find(&self, name: &str) -> Option<Self> {
        self.descendants()
            .find(|c| c.is_element() && c.tag_name().name() == name)
    }
    fn at(&self, name: &str) -> Option<&'a str> {
        self.attributes()
            .find(|a| a.name() == name)
            .map(|a| a.value())
    }
    fn val(&self, name: &str) -> Option<&'a str> {
        self.child(name).and_then(|c| c.at("val"))
    }
    fn toggle(&self, name: &str) -> Option<bool> {
        self.child(name)
            .map(|c| !matches!(c.at("val"), Some("0" | "false" | "off" | "none")))
    }
    fn num(&self, name: &str) -> Option<f64> {
        number(self.at(name)?)
    }
}

/// Nombre fini et borné, pour tout ce qui vient du document.
pub fn number(s: &str) -> Option<f64> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| v.clamp(-1e8, 1e8))
}
