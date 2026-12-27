//! L'interface : ce qui se voit et ce qui se clique, construits par le même code. Un canevas
//! muet donne les zones cliquables sans rien dessiner.

pub mod chrome;
pub mod context;
pub mod correction;
pub mod dialogs;
pub mod emoji;
pub mod maths;
pub mod menus;
pub mod nouveau;
pub mod ribbon;
pub mod status;

use cahier_layout::FontData;
use serde_json::Value;
use vello_cpu::Pixmap;

use crate::App;
use crate::canvas::{Canvas, Font, R};
use crate::proofing::SpellAction;
use crate::theme;
use dialogs::DialogKind;
use menus::MenuId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    File,
    Home,
    Insert,
    Draw,
    Design,
    Layout,
    References,
    Mailings,
    Review,
    Equation,
    TableDesign,
    TableLayout,
    Picture,
}

impl Tab {
    /// Les onglets toujours présents, dans l'ordre de son Word.
    pub const FIXED: [Tab; 9] = [
        Tab::File,
        Tab::Home,
        Tab::Insert,
        Tab::Draw,
        Tab::Design,
        Tab::Layout,
        Tab::References,
        Tab::Mailings,
        Tab::Review,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tab::File => "Fichier",
            Tab::Home => "Accueil",
            Tab::Insert => "Insertion",
            Tab::Draw => "Dessin",
            Tab::Design => "Conception",
            Tab::Layout => "Mise en page",
            Tab::References => "Références",
            Tab::Mailings => "Publipostage",
            Tab::Review => "Révision",
            Tab::Equation => "Équation",
            Tab::TableDesign => "Création de tableau",
            Tab::TableLayout => "Disposition du tableau",
            Tab::Picture => "Format de l’image",
        }
    }

    pub fn from_name(name: &str) -> Option<Tab> {
        Tab::FIXED
            .into_iter()
            .chain([
                Tab::Equation,
                Tab::TableDesign,
                Tab::TableLayout,
                Tab::Picture,
            ])
            .find(|t| t.name() == name)
    }
}

/// Ce que l'interface fait sans toucher au document.
#[derive(Clone, Debug, PartialEq)]
pub enum Ui {
    Nothing,
    CloseMenu,
    Tab(Tab),
    Dialog(DialogKind),
    Field(usize),
    Choice(usize, usize),
    Button(dialogs::Button),
    NavTab(bool),
    NavClose,
    SearchField,
    Result(usize),
    Heading(String),
    ScrollThumb,
    /// Cocher ou décocher un élément de la barre d’état.
    Status(status::StatusItem),
    ZoomSlider,
    Minimize,
    Maximize,
    CloseWindow,
    TitleBar,
    Back,
    /// Nouveau document d’après ce modèle.
    New(&'static str),
    Recover(bool),
    /// Matrice, avec ses crochets éventuels.
    Matrix(usize, usize, Option<(&'static str, &'static str)>),
    /// Système à accolade.
    Cases(usize),
    Emoji(String),
    EmojiTone(usize),
    /// Catégorie d'emojis : décalage de la liste.
    EmojiScroll(f32),
    Spell(SpellAction),
    /// Langue de vérification du passage.
    Language(&'static str),
    Auto(correction::AutoAction),
    Picture(crate::picture::PictureAction),
    Link(context::LinkAction),
    /// Ouvre le sous-menu de cette entrée du clic droit.
    Submenu(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Pas fait : grisé.
    None,
    /// Une commande du registre.
    Cmd(&'static str, Value),
    Menu(MenuId),
    Ui(Ui),
}

pub fn cmd(id: &'static str) -> Action {
    Action::Cmd(id, Value::Null)
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub r: R,
    pub action: Action,
    pub name: String,
    pub tip: String,
    pub enabled: bool,
}

pub struct Scene<'c, 'a> {
    pub c: &'c mut Canvas<'a>,
    pub hits: Vec<Hit>,
    pub pointer: (f32, f32),
    /// Police des aperçus d'équations.
    pub math: Option<(cahier_math::MathFont, FontData)>,
}

impl Scene<'_, '_> {
    pub fn hit(&mut self, r: R, action: Action, name: impl Into<String>, tip: impl Into<String>) {
        let enabled = action != Action::None;
        self.hits.push(Hit {
            r,
            action,
            name: name.into(),
            tip: tip.into(),
            enabled,
        });
    }

    pub fn hovered(&self, r: R) -> bool {
        r.contains(self.pointer.0, self.pointer.1)
    }

    /// Fond d'un élément cliquable : survol et état enfoncé.
    pub fn backdrop(&mut self, r: R, enabled: bool, on: bool) {
        if on {
            self.c.round(r, 4.0, theme::PRESSED);
        } else if enabled && self.hovered(r) {
            self.c.round(r, 4.0, theme::HOVER);
        }
    }

    pub fn chevron(&mut self, x: f32, cy: f32, color: theme::Rgba) {
        self.c.icon("chevron-down", x, cy - 5.0, 10.0, color);
    }

    /// Bouton plein (dialogues).
    pub fn push_button(&mut self, r: R, label: &str, primary: bool, action: Action, name: &str) {
        let hover = self.hovered(r);
        if primary {
            self.c
                .round(r, 4.0, if hover { theme::INK } else { theme::NAVY });
        } else {
            self.c
                .round(r, 4.0, if hover { theme::HOVER } else { theme::PAPER });
            self.c.frame(r, 4.0, theme::RULE);
        }
        let color = if primary { theme::PAPER } else { theme::INK };
        self.c.text_center(
            label,
            r.x + r.w / 2.0,
            r.y + r.h / 2.0,
            Font::new(theme::UI, 12.5),
            color,
        );
        self.hit(r, action, name, "");
    }
}

impl App {
    fn build(&mut self, c: &mut Canvas) -> Vec<Hit> {
        if self.tab != Tab::File {
            self.paint_document(c);
        }
        let mut s = Scene {
            c,
            hits: Vec::new(),
            pointer: self.pointer,
            math: Some((self.layout.math.clone(), self.layout.math_font_data())),
        };
        if self.tab == Tab::File {
            self.backstage(&mut s);
        } else {
            self.nav_pane(&mut s);
            self.scrollbar(&mut s);
            if !self.focus {
                self.ribbon_area(&mut s);
            }
            self.status_bar(&mut s);
            self.recovery_bar(&mut s);
        }
        self.title_bar(&mut s);
        self.popup(&mut s);
        self.dialog_box(&mut s);
        self.tooltip(&mut s);
        s.hits
    }

    pub(crate) fn paint_chrome(&mut self, w: u16, h: u16) -> Pixmap {
        let mut kit = self.text.take().unwrap_or_default();
        let mut canvas = Canvas::new(&mut kit, w, h, self.scale);
        self.build(&mut canvas);
        let pix = canvas.finish();
        self.text = Some(kit);
        pix
    }

    pub(crate) fn scene_hits(&mut self) -> Vec<Hit> {
        let mut kit = self.text.take().unwrap_or_default();
        let mut canvas = Canvas::measure(&mut kit, self.scale);
        let hits = self.build(&mut canvas);
        self.text = Some(kit);
        hits
    }

    fn tooltip(&mut self, s: &mut Scene) {
        if !self.tooltip_ready || self.menu.is_some() || self.dialog.is_some() {
            return;
        }
        let Some(hit) = s
            .hits
            .iter()
            .rev()
            .find(|h| h.r.contains(self.pointer.0, self.pointer.1))
        else {
            return;
        };
        if hit.tip.is_empty() {
            return;
        }
        let (tip, r, enabled) = (hit.tip.clone(), hit.r, hit.enabled);
        let tip = if enabled {
            tip
        } else {
            format!("{tip} — pas encore disponible")
        };
        let font = Font::new(theme::UI, 12.0);
        let w = s.c.text.width(&tip, font) + 20.0;
        let x = (r.x + r.w / 2.0 - w / 2.0).clamp(6.0, (self.width - w - 6.0).max(6.0));
        let mut y = r.bottom() + 6.0;
        if y + 26.0 > self.height {
            y = r.y - 32.0;
        }
        let b = R::new(x, y, w, 26.0);
        s.c.round(b, 4.0, theme::INK);
        s.c.text(&tip, x + 10.0, y + 13.0, font, theme::PAPER);
    }
}
