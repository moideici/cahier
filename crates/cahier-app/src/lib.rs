//! L'application, sans fenêtre : état, événements et rendu. `window.rs` la branche sur `winit`.
//!
//! Tout ce que l'interface fait au document passe par le registre de commandes
//! (`cahier_core::Registry`) : [`App::command`] est le seul chemin.

pub mod canvas;
mod files;
mod gpu;
pub mod host;
pub mod icons;
pub mod input;
pub mod keys;
mod mcp;
pub mod picture;
pub mod proofing;
pub mod scene;
mod splash;
pub mod theme;
pub mod view;
pub mod window;

use std::path::{Path, PathBuf};

use cahier_core::edit::Fragment;
use cahier_core::position::block_len;
use cahier_core::{CommandError, Editor, Effect, Pos, Registry, Selection, format, template};
use cahier_layout::LayoutEngine;
use serde_json::{Value, json};

use canvas::{R, TextKit};
use host::{Headless, Host};
pub use input::{InputEvent, Modifiers};
use keys::Shortcuts;
use scene::dialogs::{Dialog, DialogKind};
use scene::menus::MenuId;
use scene::status::StatusItem;
use scene::{Action, Hit, Tab, Ui};
pub use splash::{DURATION as SPLASH_MS, FADE as SPLASH_FADE_MS};
use view::Cache;

/// Ce que l'application demande à la fenêtre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowRequest {
    Minimize,
    ToggleMaximize,
    Drag,
    Close,
}

/// Ce qui attend la réponse à « Enregistrer les modifications ? ».
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    /// Identifiant d’un modèle de `cahier_core::template`.
    New {
        template: &'static str,
    },
    Open(Option<PathBuf>),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Select,
    Scroll { grab: f32 },
    Zoom,
}

#[derive(Default)]
pub struct Search {
    pub query: String,
    pub results: Vec<Selection>,
    pub index: usize,
    pub match_case: bool,
    pub whole_word: bool,
}

pub struct App {
    pub editor: Editor,
    pub layout: LayoutEngine,
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    pub host: Box<dyn Host>,
    pub requests: Vec<WindowRequest>,
    pub maximized: bool,

    pub(crate) text: Option<TextKit>,
    pub(crate) cache: Cache,
    shortcuts: Shortcuts,

    pub(crate) tab: Tab,
    /// Onglet à retrouver en sortant d'une équation ou d'un tableau.
    previous_tab: Tab,
    pub(crate) ribbon: bool,
    pub(crate) menu: Option<MenuId>,
    pub(crate) menu_anchor: R,
    pub(crate) menu_scroll: f32,
    pub(crate) dialog: Option<Dialog>,
    pub(crate) zoom: f32,
    pub(crate) scroll: (f32, f32),
    pub(crate) show_marks: bool,
    pub(crate) nav: bool,
    pub(crate) nav_results: bool,
    pub(crate) search: Search,
    pub(crate) search_focus: bool,
    pub(crate) pointer: (f32, f32),
    pub tooltip_ready: bool,
    pub(crate) compose: String,
    pub(crate) message: Option<String>,
    drag: Option<Drag>,
    goal_x: Option<f32>,
    /// Mise en forme du pinceau « Reproduire la mise en forme ».
    pub(crate) painter: Option<Value>,
    pub(crate) table_hover: (usize, usize),
    pub(crate) emojis: scene::emoji::Picker,
    /// Vignettes des modèles, par modèle et largeur en pixels.
    pub(crate) thumbnails: scene::nouveau::Thumbnails,

    pub(crate) path: Option<PathBuf>,
    pub(crate) state: files::State,
    saved_revision: u64,
    recovered_revision: u64,
    pub(crate) recovery: Option<PathBuf>,
    /// Dernier fragment copié, son texte et le presse-papiers d’alors : coller garde la mise
    /// en forme.
    fragment: Option<(String, Value, Option<u64>)>,
    /// Geste en cours sur une image, et mode rognage.
    picture: Option<picture::Drag>,
    pub(crate) cropping: bool,
    /// Menu du clic droit ouvert.
    pub(crate) context: Option<scene::context::Context>,
    /// Images remplacées par leur version compressée.
    pub(crate) discarded: Vec<String>,
    /// Image que la dernière commande a insérée.
    pub(crate) inserted: Option<String>,

    pub(crate) proofing: proofing::Proofing,
    pub autocorrect: proofing::table::Table,
    /// Saisie semi-automatique : position, mot commencé, fin proposée.
    pub(crate) completion: Option<(Pos, String, String)>,
    /// Ce qu'affiche la barre d'état.
    pub status: scene::status::Status,
    /// Refrappe : la frappe remplace le texte qui suit.
    pub(crate) overtype: bool,
    /// Concentration : le document seul, sans ruban.
    pub(crate) focus: bool,
    pub(crate) splash: splash::Splash,
}

impl App {
    /// `state_dir` : récents et récupération.
    pub fn new(mut editor: Editor, state_dir: PathBuf) -> App {
        editor.set_math_assist(Box::new(cahier_math::Assist));
        let state = files::State::new(state_dir);
        let recovery = state.orphans().into_iter().next();
        let emojis = scene::emoji::Picker::load(state.dir());
        let proofing = proofing::Proofing::load(state.dir());
        let autocorrect = proofing::table::Table::load(state.dir().to_path_buf());
        editor.set_autocorrect(autocorrect.compiled());
        let status = scene::status::Status::load(state.dir());
        App {
            status,
            overtype: false,
            focus: false,
            splash: Default::default(),
            editor,
            layout: LayoutEngine::default(),
            width: 1440.0,
            height: 900.0,
            scale: 1.0,
            host: Box::new(Headless::default()),
            requests: Vec::new(),
            maximized: false,
            text: Some(TextKit::default()),
            cache: Cache::default(),
            shortcuts: Shortcuts::default(),
            tab: Tab::Home,
            previous_tab: Tab::Home,
            ribbon: true,
            menu: None,
            menu_anchor: R::default(),
            menu_scroll: 0.0,
            dialog: None,
            zoom: 100.0,
            scroll: (0.0, 0.0),
            show_marks: false,
            nav: false,
            nav_results: false,
            search: Search::default(),
            search_focus: false,
            pointer: (-1.0, -1.0),
            tooltip_ready: false,
            compose: String::new(),
            message: None,
            drag: None,
            goal_x: None,
            painter: None,
            table_hover: (0, 0),
            thumbnails: Default::default(),
            emojis,
            path: None,
            state,
            saved_revision: 0,
            recovered_revision: 0,
            recovery,
            fragment: None,
            picture: None,
            cropping: false,
            context: None,
            inserted: None,
            discarded: Vec::new(),
            proofing,
            autocorrect,
            completion: None,
        }
    }

    /// Un document vierge au gabarit.
    pub fn blank(state_dir: PathBuf) -> App {
        App::new(Editor::new(template::blank()), state_dir)
    }

    pub fn shortcuts(&self) -> &Shortcuts {
        &self.shortcuts
    }

    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some() || self.picture.is_some()
    }

    /// Ce que dit la barre d’état (refus d’une commande, résultat).
    pub fn status(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn dirty(&self) -> bool {
        self.editor.revision() != self.saved_revision
    }

    pub fn needs_autosave(&self) -> bool {
        self.dirty() && self.editor.revision() != self.recovered_revision
    }

    /// Copie de récupération, si le document a changé depuis la dernière.
    pub fn autosave(&mut self) {
        if !self.needs_autosave() {
            return;
        }
        match self.state.save_recovery(&self.editor.doc) {
            Ok(()) => self.recovered_revision = self.editor.revision(),
            Err(e) => self.message = Some(format!("Récupération impossible : {e}")),
        }
    }

    pub fn document_name(&self) -> String {
        match &self.path {
            Some(p) => p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            None => self.editor.doc.manifest.title.clone(),
        }
    }

    // ----- événements -----

    /// Traite un événement. Seul un appel direct du registre (`Command`) ou un clic nommé peut
    /// échouer : le reste se dit dans la barre d'état.
    pub fn handle(&mut self, event: &InputEvent) -> Result<(), String> {
        // Une touche ou un clic coupe l'animation d'ouverture. Le clic s'arrête là, sur un
        // écran qui ne montrait rien à cliquer ; la frappe, elle, n'est pas perdue.
        if self.splash_active() {
            match event {
                InputEvent::Splash { .. }
                | InputEvent::Resize { .. }
                | InputEvent::MouseMove { .. }
                | InputEvent::MouseUp { .. } => {}
                InputEvent::MouseDown { .. } | InputEvent::ContextMenu { .. } => {
                    self.end_splash();
                    return Ok(());
                }
                _ => self.end_splash(),
            }
        }
        match event {
            InputEvent::Splash { ms } => self.set_splash(*ms),
            InputEvent::Command { id, params } => {
                return self.command(id, params).map_err(|e| e.to_string());
            }
            InputEvent::Click { on } => return self.click_named(on),
            InputEvent::Text { text } => self.on_text(text),
            InputEvent::Type { text } => {
                for c in text.chars() {
                    self.on_text(c.encode_utf8(&mut [0; 4]));
                }
            }
            InputEvent::Compose { text } => self.compose.clone_from(text),
            InputEvent::Key { key, mods, text } => {
                if keys::is_alt_gr(key, *mods, text.as_deref()) {
                    self.on_text(text.as_deref().unwrap_or(""));
                } else {
                    self.on_key(key, *mods);
                }
            }
            InputEvent::MouseDown { x, y, mods, clicks } => {
                self.pointer = (*x, *y);
                self.on_mouse_down(*x, *y, *mods, (*clicks).max(1));
            }
            InputEvent::MouseMove { x, y, mods } => self.on_mouse_move(*x, *y, *mods),
            InputEvent::Drop { path, x, y } => self.drop_file(path, *x, *y),
            InputEvent::Clipboard { path } => {
                let data = std::fs::read(path).map_err(|e| e.to_string())?;
                self.host.set_clipboard_image(&data);
            }
            InputEvent::ContextMenu { x, y } => return self.context_menu(*x, *y),
            InputEvent::MouseUp { .. } => self.on_mouse_up(),
            InputEvent::Wheel { dy, mods } => self.on_wheel(*dy, *mods),
            InputEvent::Resize {
                width,
                height,
                scale,
            } => {
                (self.width, self.height, self.scale) = (*width, *height, *scale);
                self.clamp_scroll();
            }
            InputEvent::Capture { .. } => {}
        }
        Ok(())
    }

    /// Exécute une commande du registre, et ce qu'elle demande à l'application.
    pub fn command(&mut self, id: &str, params: &Value) -> Result<(), CommandError> {
        let empty = params.as_object().is_none_or(|o| o.is_empty());
        if empty && self.open_for(id) {
            return Ok(());
        }
        // Une insertion ne prend pas la place de l'image sélectionnée.
        let inserting = id.starts_with("refs.")
            || id.starts_with("insert.") && !matches!(id, "insert.comment" | "insert.link");
        if inserting {
            self.past_picture();
        }
        let in_math = self.editor.in_equation();
        let revision = self.editor.revision();
        let selection = self.editor.selection().clone();
        self.message = None;
        match Registry.run(&mut self.editor, id, params)? {
            Effect::Done(value) => self.after(id, value),
            Effect::App => self.app_command(id, params)?,
        }
        if !matches!(
            id,
            "cursor.up" | "cursor.down" | "cursor.page_up" | "cursor.page_down"
        ) {
            self.goal_x = None;
        }
        self.follow_context(in_math);
        if revision != self.editor.revision() || &selection != self.editor.selection() {
            self.reveal_caret();
        }
        Ok(())
    }

    /// Depuis l'interface : un refus s'affiche, il n'arrête rien.
    pub(crate) fn act(&mut self, id: &str, params: &Value) {
        if let Err(e) = self.command(id, params) {
            self.message = Some(match e {
                CommandError::Failed(s) => capitalize(&s),
                other => other.to_string(),
            });
        }
    }

    /// Commandes à paramètres appelées sans rien (clavier) : ouvrir ce qui les demande.
    fn open_for(&mut self, id: &str) -> bool {
        match id {
            "edit.paste" => self.paste(),
            "edit.paste_text" => self.paste_plain(),
            "edit.replace_all" => self.open_dialog(DialogKind::Replace),
            "format.set" => self.open_dialog(DialogKind::Font),
            "para.set" => self.open_dialog(DialogKind::Paragraph),
            "insert.link" => self.open_dialog(DialogKind::Link),
            "view.go_to" => self.open_dialog(DialogKind::GoTo),
            "format.size" => self.open_menu_under_tab(MenuId::Size),
            "style.apply" => self.open_menu_under_tab(MenuId::Styles),
            "format.case" => {
                let text = self.editor.copy().plain();
                let mode = if text.chars().all(|c| !c.is_lowercase()) {
                    "lower"
                } else if text.chars().all(|c| !c.is_uppercase()) {
                    "title"
                } else {
                    "upper"
                };
                self.act("format.case", &json!({"mode": mode}));
            }
            _ => return false,
        }
        true
    }

    fn open_menu_under_tab(&mut self, menu: MenuId) {
        self.tab = Tab::Home;
        self.ribbon = true;
        self.focus = false;
        let name = menu.name();
        let anchor = self.targets().into_iter().find(|h| h.name == name);
        if let Some(h) = anchor {
            self.open_menu(menu, h.r);
        }
    }

    fn after(&mut self, id: &str, value: Value) {
        match id {
            "edit.copy" | "edit.cut" => {
                if let Ok(f) = serde_json::from_value::<Fragment>(value.clone()) {
                    let plain = f.plain();
                    if !plain.is_empty() || !f.media.is_empty() {
                        match picture_alone(&f) {
                            // Une image seule se colle aussi dans les autres logiciels.
                            Some(png) => self.host.set_clipboard_image(&png),
                            None => self.host.set_clipboard(&plain),
                        }
                        let stamp = self.host.clipboard_stamp();
                        self.fragment = Some((plain, value, stamp));
                    }
                }
            }
            "insert.image" => self.inserted = value["block"].as_str().map(String::from),
            "format.copy" => self.painter = Some(value),
            "edit.replace_all" => {
                let n = value.as_u64().unwrap_or(0);
                self.message = Some(format!("{n} remplacement(s)"));
            }
            _ => {}
        }
    }

    fn paste(&mut self) {
        let text = self.host.clipboard_text().filter(|t| !t.is_empty());
        let stamp = self.host.clipboard_stamp();
        let own = self.fragment.as_ref().filter(|(plain, _, at)| {
            // Rien n’a été copié depuis : par le compteur du système, sinon par le texte.
            match (at, stamp) {
                (Some(a), Some(b)) => *a == b,
                _ => text.as_deref() == Some(plain.as_str()),
            }
        });
        if let Some((_, fragment, _)) = own
            && !self.editor.in_equation()
        {
            let params = json!({"fragment": fragment});
            // Recoller une image copiée l'ajoute à côté de celle qui est choisie.
            if text.is_none() {
                self.past_picture();
            }
            self.act("edit.paste", &params);
        } else if text.is_some() {
            self.paste_plain();
        } else {
            self.paste_picture();
        }
    }

    fn paste_plain(&mut self) {
        if let Some(text) = self.host.clipboard_text().filter(|t| !t.is_empty()) {
            self.act("edit.paste_text", &json!({"text": text.replace('\r', "")}));
        }
    }

    fn app_command(&mut self, id: &str, params: &Value) -> Result<(), CommandError> {
        let path = params["path"].as_str().map(PathBuf::from);
        let extend = params["extend"].as_bool().unwrap_or(false);
        match id {
            "view.zoom_in" => self.set_zoom(((self.zoom / 10.0).floor() + 1.0) * 10.0),
            "view.zoom_out" => self.set_zoom(((self.zoom / 10.0).ceil() - 1.0) * 10.0),
            "view.zoom" => match params["fit"].as_str() {
                Some(fit) => self.zoom_to_fit(fit == "page"),
                None => self.set_zoom(params["percent"].as_f64().unwrap_or(100.0) as f32),
            },
            "view.go_to" => self.go_to_page(params["page"].as_u64().unwrap_or(1) as usize),
            "view.statistics" => self.open_dialog(DialogKind::Statistics),
            "view.overtype" => {
                self.overtype = params["on"].as_bool().unwrap_or(!self.overtype);
            }
            "view.focus" => {
                self.focus = params["on"].as_bool().unwrap_or(!self.focus);
                self.clamp_scroll();
            }
            "view.status_bar" => {
                let name = params["item"].as_str().unwrap_or("");
                let item = StatusItem::from_id(name)
                    .ok_or_else(|| CommandError::Failed(format!("élément inconnu : {name}")))?;
                let show = params["show"].as_bool().unwrap_or(!self.status.shows(item));
                self.set_status_item(item, show);
            }
            "view.zoom_100" => self.set_zoom(100.0),
            "view.ribbon" => self.ribbon = !self.ribbon,
            "view.marks" => self.show_marks = !self.show_marks,
            "view.outline" => {
                self.nav = !self.nav || self.nav_results;
                self.nav_results = false;
                self.search_focus = false;
            }
            "view.find" => {
                if params["replace"].as_bool() == Some(true) {
                    self.open_dialog(DialogKind::Replace);
                } else {
                    self.nav = true;
                    self.nav_results = true;
                    self.search_focus = true;
                    let selected = self.editor.copy().plain();
                    if !selected.is_empty() && !selected.contains('\n') {
                        self.search.query = selected;
                        self.run_search();
                    }
                }
            }
            "view.tab" => {
                let name = params["tab"].as_str().unwrap_or("");
                self.tab = Tab::from_name(name)
                    .ok_or_else(|| CommandError::Failed(format!("onglet inconnu : {name}")))?;
                self.ribbon = true;
                self.focus = false;
            }
            "view.palette" => {}
            "review.spelling" => self.review(true),
            "review.next_error" => self.review(false),
            "review.autocorrect" => self.open_dialog(DialogKind::AutoCorrect),
            "cursor.up" => self.vertical(false, extend),
            "cursor.down" => self.vertical(true, extend),
            "cursor.line_start" => self.line_edge(false, extend),
            "cursor.line_end" => self.line_edge(true, extend),
            "cursor.page_up" => self.page_move(false, extend),
            "cursor.page_down" => self.page_move(true, extend),
            "file.new" => {
                let wanted = params["template"].as_str().unwrap_or("blank");
                let found = template::TEMPLATES
                    .iter()
                    .find(|t| t.id == wanted)
                    .ok_or_else(|| CommandError::Failed(format!("modèle inconnu : {wanted}")))?;
                self.guard(Pending::New { template: found.id });
            }
            "file.open" => self.guard(Pending::Open(path)),
            "file.close" => self.guard(Pending::Close),
            "file.save" => {
                self.save();
            }
            "file.save_as" => {
                self.save_as(path);
            }
            "file.export_pdf" => self.export_pdf(path),
            _ => return Err(CommandError::Failed("pas encore disponible".into())),
        }
        Ok(())
    }

    // ----- fichiers -----

    fn save(&mut self) -> bool {
        match self.path.clone() {
            Some(p) => self.write(&p),
            None => self.save_as(None),
        }
    }

    fn save_as(&mut self, path: Option<PathBuf>) -> bool {
        let name = safe_file_name(&self.document_name());
        let Some(mut path) = path.or_else(|| self.host.pick_save(&format!("{name}.dpr"))) else {
            return false;
        };
        if path.extension().is_none() {
            path.set_extension("dpr");
        }
        self.write(&path)
    }

    fn write(&mut self, path: &Path) -> bool {
        let saved = match self.pruned() {
            Some(doc) => format::save(&doc, path),
            None => format::save(&self.editor.doc, path),
        };
        match saved {
            Ok(()) => {
                self.path = Some(path.to_path_buf());
                self.saved_revision = self.editor.revision();
                self.state.add_recent(path);
                self.state.clear_recovery();
                true
            }
            Err(e) => {
                self.message = Some(format!("Enregistrement impossible : {e}"));
                false
            }
        }
    }

    /// Le document sans les originaux compressés que plus rien ne montre.
    fn pruned(&self) -> Option<cahier_core::Document> {
        if self.discarded.is_empty() {
            return None;
        }
        let doc = &self.editor.doc;
        let used = serde_json::to_string(&(&doc.sections, &doc.notes, &doc.annotations)).ok()?;
        let mut out = doc.clone();
        for name in &self.discarded {
            if !used.contains(name.as_str()) {
                out.media.remove(name);
            }
        }
        Some(out)
    }

    /// PDF des pages telles qu'elles s'impriment : ni marques, ni curseur, ni commentaires.
    fn export_pdf(&mut self, path: Option<PathBuf>) {
        let name = safe_file_name(&self.document_name());
        let Some(mut path) = path.or_else(|| self.host.pick_save(&format!("{name}.pdf"))) else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("pdf");
        }
        // Une erreur d'aiguillage ne doit pas écraser un document.
        if !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("pdf"))
        {
            self.message = Some("Le nom doit finir par .pdf".into());
            return;
        }
        let pages = self
            .layout
            .layout(&self.editor.doc, &Default::default())
            .pages;
        let written = cahier_layout::pdf::export(&pages)
            .and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string()));
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.message = Some(match written {
            Ok(()) => format!("PDF écrit : {file}"),
            Err(e) => format!("Export impossible : {e}"),
        });
    }

    /// Avant de quitter le document en cours : demander s'il faut l'enregistrer.
    pub(crate) fn guard(&mut self, pending: Pending) {
        if self.dirty() {
            self.open_dialog(DialogKind::Unsaved(pending));
        } else {
            self.proceed(pending);
        }
    }

    pub(crate) fn proceed(&mut self, pending: Pending) {
        match pending {
            Pending::New { template: id } => {
                let doc = template::create(id).unwrap_or_else(template::blank);
                self.load(Editor::new(doc), None);
            }
            Pending::Open(path) => {
                if let Some(p) = path.or_else(|| self.host.pick_open(false)) {
                    self.open(&p);
                }
            }
            Pending::Close => {
                self.state.clear_recovery();
                self.saved_revision = self.editor.revision();
                self.requests.push(WindowRequest::Close);
            }
        }
    }

    pub fn open(&mut self, path: &Path) {
        if path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("docx"))
        {
            return self.import_docx(path);
        }
        match format::open(path) {
            Ok(doc) => {
                self.load(Editor::new(doc), Some(path.to_path_buf()));
                self.state.add_recent(path);
            }
            Err(e) => self.message = Some(format!("Ouverture impossible : {e}")),
        }
    }

    /// Un `.docx` s'ouvre comme un document neuf : « Enregistrer » crée le `.dpr`, le fichier
    /// Word n'est jamais réécrit.
    fn import_docx(&mut self, path: &Path) {
        match cahier_docx::open(path) {
            Ok((doc, report)) => {
                self.load(Editor::new(doc), None);
                self.state.add_recent(path);
                if !report.is_empty() {
                    self.message =
                        Some(format!("Importé, {} élément(s) adapté(s)", report.count()));
                }
            }
            Err(e) => self.message = Some(format!("Ouverture impossible : {e}")),
        }
    }

    pub(crate) fn load(&mut self, mut editor: Editor, path: Option<PathBuf>) {
        self.state.clear_recovery();
        editor.set_math_assist(Box::new(cahier_math::Assist));
        editor.set_autocorrect(self.autocorrect.compiled());
        self.proofing.typing_at = None;
        self.proofing.target = None;
        self.completion = None;
        self.editor = editor;
        self.path = path;
        self.saved_revision = 0;
        self.recovered_revision = 0;
        self.cache = Cache::default();
        self.scroll = (0.0, 0.0);
        self.search = Search::default();
        self.painter = None;
        self.picture = None;
        self.cropping = false;
        self.context = None;
        self.menu = None;
        self.discarded.clear();
        self.message = None;
        if matches!(
            self.tab,
            Tab::File | Tab::Equation | Tab::TableDesign | Tab::TableLayout | Tab::Picture
        ) {
            self.tab = Tab::Home;
        }
    }

    pub(crate) fn recover(&mut self, accept: bool) {
        let Some(path) = self.recovery.take() else {
            return;
        };
        if accept {
            match format::open(&path) {
                Ok(doc) => {
                    self.load(Editor::new(doc), None);
                    // Récupéré mais pas enregistré : le titre le dit et la fermeture le demande.
                    self.saved_revision = u64::MAX;
                }
                Err(e) => {
                    self.message = Some(format!("Récupération impossible : {e}"));
                    return;
                }
            }
            self.autosave();
        }
        self.state.discard(&path);
    }

    // ----- contexte -----

    fn follow_context(&mut self, was_math: bool) {
        let math = self.editor.in_equation();
        let table = self.editor.is_in_table();
        if math && !was_math && self.tab != Tab::Equation {
            self.previous_tab = self.tab;
            self.tab = Tab::Equation;
        } else if (!math && self.tab == Tab::Equation)
            || (!table && matches!(self.tab, Tab::TableDesign | Tab::TableLayout))
            || (self.tab == Tab::Picture && self.editor.selected_image().is_none())
        {
            self.cropping = false;
            self.tab = match self.previous_tab {
                Tab::Equation | Tab::TableDesign | Tab::TableLayout | Tab::Picture | Tab::File => {
                    Tab::Home
                }
                t => t,
            };
        }
    }

    // ----- géométrie -----

    fn move_focus(&mut self, to: Option<Pos>, extend: bool) {
        if let Some(to) = to {
            self.editor.move_to(to, extend);
        }
    }

    fn vertical(&mut self, down: bool, extend: bool) {
        let focus = self.editor.selection().focus.clone();
        let layout = self.layout_now();
        let goal = self
            .goal_x
            .or_else(|| layout.caret(&focus).map(|c| c.x))
            .unwrap_or(0.0);
        self.goal_x = Some(goal);
        self.move_focus(layout.vertical(&focus, down, goal), extend);
    }

    fn line_edge(&mut self, end: bool, extend: bool) {
        use cahier_core::MathKey;
        // Dans une équation : début et fin de la case.
        if !extend {
            let before = self.editor.selection().clone();
            let key = if end { MathKey::End } else { MathKey::Home };
            if self.editor.math_key(key) && *self.editor.selection() != before {
                return;
            }
        }
        let focus = self.editor.selection().focus.clone();
        let to = self.layout_now().line_edge(&focus, end);
        self.move_focus(to, extend);
    }

    fn page_move(&mut self, down: bool, extend: bool) {
        let step = self.doc_area().h - 40.0;
        let at = self.caret_screen();
        self.scroll.1 += if down { step } else { -step };
        self.clamp_scroll();
        if let Some(c) = at
            && let Some(to) = self.pos_at(c.x, c.y + c.h / 2.0)
        {
            self.move_focus(Some(to), extend);
        }
    }

    // ----- saisie -----

    fn on_text(&mut self, text: &str) {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if text.is_empty() {
            return;
        }
        self.compose.clear();
        if self.dialog.is_none()
            && !self.search_focus
            && self.menu.is_none()
            && self.tab != Tab::File
        {
            self.leave_picture();
        }
        if self.emoji_text(&text) {
        } else if self.dialog.is_some() {
            self.dialog_text(&text);
        } else if self.search_focus {
            self.search.query.push_str(&text);
            self.run_search();
        } else if self.menu.is_none() && self.tab != Tab::File {
            if self.overtype {
                self.select_overtyped(text.chars().count());
            }
            self.act("text.insert", &json!({"text": text}));
            self.proofing.typing_at = Some(self.editor.selection().focus.clone());
            self.update_completion();
        }
    }

    /// Refrappe : sélectionne ce que la frappe va remplacer, sans passer la fin du paragraphe
    /// ni un objet (image, équation, champ).
    fn select_overtyped(&mut self, count: usize) {
        let selection = self.editor.selection().clone();
        if !selection.is_caret() || selection.focus.math.is_some() {
            return;
        }
        let start = selection.focus;
        let Some(content) = self
            .editor
            .doc
            .block(&start.block)
            .and_then(|b| b.content())
        else {
            return;
        };
        let plain: Vec<char> = cahier_core::inline::plain(content).chars().collect();
        let mut end = start.clone();
        for _ in 0..count {
            let Some(next) = self.editor.doc.next_pos(&end) else {
                break;
            };
            let passed = plain.get(end.offset..next.offset);
            if next.block != start.block
                || next.math.is_some()
                || passed.is_none_or(|p| {
                    p.iter()
                        .any(|c| *c == '\n' || *c == cahier_core::inline::OBJECT)
                })
            {
                break;
            }
            end = next;
        }
        if end != start {
            self.editor.set_selection(Selection {
                anchor: start,
                focus: end,
            });
        }
    }

    fn on_key(&mut self, key: &str, mods: Modifiers) {
        if self.menu == Some(MenuId::Context) && self.context_key(key, mods) {
            return;
        }
        if key == "Échap" {
            self.escape();
            return;
        }
        if self.dialog.is_some() {
            self.dialog_key(key, mods);
            return;
        }
        if self.search_focus && self.search_key(key, mods) {
            return;
        }
        if self.menu.is_some() {
            if self.menu == Some(MenuId::Emoji) {
                self.emoji_key(key);
            }
            return;
        }
        if (key == "Menu" || key == "F10" && mods.shift) && self.tab != Tab::File {
            self.context_at_caret();
            return;
        }
        if self.picture_key(key, mods) {
            return;
        }
        if key == "Entrée" {
            self.leave_picture();
        }
        // La touche Inser ne change de mode que si la barre le montre : un mode invisible
        // effacerait du texte sans prévenir.
        if key == "Insert"
            && !mods.ctrl
            && !mods.shift
            && !mods.alt
            && self.status.shows(StatusItem::Overtype)
        {
            self.act("view.overtype", &Value::Null);
            return;
        }
        // Titres 1 à 3, comme Word. (AltGr, qui écrit un caractère, est déjà passé par `on_text`.)
        if mods.ctrl && mods.alt && !mods.shift && matches!(key, "1" | "2" | "3") {
            self.act("style.apply", &json!({"style": format!("heading{key}")}));
            return;
        }
        if let Some(id) = self.shortcuts.command(key, mods) {
            // Ctrl+= : professionnel dans une équation, zoom ailleurs (comme Word).
            let id = if id == "view.zoom_in" && self.editor.in_equation() {
                "equation.professional"
            } else {
                id
            };
            self.act(id, &Value::Null);
            return;
        }
        if key == "Entrée" && !mods.ctrl && !mods.shift && self.accept_completion() {
            return;
        }
        // Entrée et Tab terminent aussi une abréviation.
        if matches!(key, "Entrée" | "Tab") && !mods.ctrl && !mods.alt {
            self.editor.correct_word(false);
        }
        let extend = json!({"extend": mods.shift});
        match key {
            "Entrée" if !mods.ctrl && !mods.alt => {
                if mods.shift {
                    self.act("text.line_break", &Value::Null);
                } else {
                    self.act("text.split_paragraph", &Value::Null);
                }
            }
            "Retour arrière" => self.act("text.delete_backward", &json!({"word": mods.ctrl})),
            "Suppr" => self.act("text.delete_forward", &json!({"word": mods.ctrl})),
            "Tab" => self.act("text.tab", &json!({"back": mods.shift})),
            "Gauche" if mods.ctrl => self.act("cursor.word_left", &extend),
            "Droite" if mods.ctrl => self.act("cursor.word_right", &extend),
            "Haut" if mods.ctrl => self.act("cursor.paragraph_up", &extend),
            "Bas" if mods.ctrl => self.act("cursor.paragraph_down", &extend),
            "Origine" if mods.ctrl => self.act("cursor.document_start", &extend),
            "Fin" if mods.ctrl => self.act("cursor.document_end", &extend),
            "Gauche" => self.act("cursor.left", &extend),
            "Droite" => self.act("cursor.right", &extend),
            "Haut" => self.act("cursor.up", &extend),
            "Bas" => self.act("cursor.down", &extend),
            "Origine" => self.act("cursor.line_start", &extend),
            "Fin" => self.act("cursor.line_end", &extend),
            "PgPréc" => self.act("cursor.page_up", &extend),
            "PgSuiv" => self.act("cursor.page_down", &extend),
            _ => {}
        }
    }

    fn escape(&mut self) {
        // Une chose à la fois : menu, dialogue, pinceau, « Fichier », recherche, équation.
        if self.menu.take().is_some()
            || self.completion.take().is_some()
            || self.dialog.take().is_some()
            || self.painter.take().is_some()
        {
            return;
        }
        if self.cropping {
            self.cropping = false;
        } else if let Some(r) = self.editor.selected_image() {
            let end = r.selection().focus;
            self.editor.set_selection(Selection::caret(end));
            self.follow_context(false);
        } else if self.tab == Tab::File {
            self.tab = Tab::Home;
        } else if self.focus {
            self.focus = false;
            self.clamp_scroll();
        } else if self.search_focus {
            self.search_focus = false;
            self.nav = false;
            self.search.results.clear();
        } else if self.editor.in_equation() {
            // Sortir de l'équation, comme Alt+=.
            self.act("equation.toggle", &Value::Null);
        } else if self.editor.in_margin() {
            self.act("margin.close", &Value::Null);
        }
    }

    // ----- recherche -----

    pub(crate) fn run_search(&mut self) {
        self.search.results = if self.search.query.is_empty() {
            Vec::new()
        } else {
            self.editor.find(
                &self.search.query,
                self.search.match_case,
                self.search.whole_word,
            )
        };
        self.search.index = 0;
    }

    pub(crate) fn go_to_result(&mut self, index: usize) {
        let Some(s) = self.search.results.get(index).cloned() else {
            return;
        };
        self.search.index = index;
        self.act("cursor.set", &json!({"focus": s.focus, "anchor": s.anchor}));
    }

    pub(crate) fn next_result(&mut self, back: bool) {
        let n = self.search.results.len();
        if n == 0 {
            return;
        }
        let selected = self.search.results.get(self.search.index) == Some(self.editor.selection());
        let i = match (selected, back) {
            (false, _) => self.search.index.min(n - 1),
            (true, false) => (self.search.index + 1) % n,
            (true, true) => (self.search.index + n - 1) % n,
        };
        self.go_to_result(i);
    }

    fn search_key(&mut self, key: &str, mods: Modifiers) -> bool {
        match key {
            "Entrée" => self.next_result(mods.shift),
            "Retour arrière" => {
                self.search.query.pop();
                self.run_search();
            }
            "Bas" => self.next_result(false),
            "Haut" => self.next_result(true),
            _ => return false,
        }
        true
    }

    // ----- souris -----

    /// Tout ce qui est cliquable à l'écran, du fond vers le dessus.
    pub fn targets(&mut self) -> Vec<Hit> {
        self.scene_hits()
    }

    fn hit_at(&mut self, x: f32, y: f32) -> Option<Hit> {
        self.targets()
            .into_iter()
            .rev()
            .find(|h| h.r.contains(x, y))
    }

    fn click_named(&mut self, on: &str) -> Result<(), String> {
        let hit = self
            .targets()
            .into_iter()
            .rev()
            .find(|h| h.name == on)
            .ok_or_else(|| format!("rien à l’écran ne s’appelle « {on} »"))?;
        if !hit.enabled {
            return Err(format!("« {on} » est grisé"));
        }
        let (x, y) = (hit.r.x + hit.r.w / 2.0, hit.r.y + hit.r.h / 2.0);
        self.pointer = (x, y);
        self.press(hit, x, y);
        self.drag = None;
        Ok(())
    }

    fn on_mouse_down(&mut self, x: f32, y: f32, mods: Modifiers, clicks: u8) {
        self.tooltip_ready = false;
        if let Some(hit) = self.hit_at(x, y) {
            if hit.enabled {
                self.press(hit, x, y);
            }
            return;
        }
        if self.doc_area().contains(x, y) && !self.picture_down(x, y, mods, clicks) {
            self.click_document(x, y, mods, clicks);
        }
    }

    fn click_document(&mut self, x: f32, y: f32, mods: Modifiers, clicks: u8) {
        self.search_focus = false;
        let was_math = self.editor.in_equation();
        if clicks == 2 && self.margin_double_click(x, y) {
            return;
        }
        // Un clic dans le texte referme l'en-tête ou le pied.
        if self.editor.in_margin() && self.margin_at(x, y).is_none() {
            self.act("margin.close", &Value::Null);
        }
        let Some(pos) = self.pos_at(x, y) else {
            return;
        };
        match clicks {
            2 => self.editor.select_word(&pos),
            n if n >= 3 => {
                let len = self.editor.doc.block(&pos.block).map_or(0, block_len);
                self.editor.set_selection(Selection {
                    anchor: Pos::new(&pos.block, 0),
                    focus: Pos::new(&pos.block, len),
                });
            }
            _ => {
                self.editor.move_to(pos, mods.shift);
                self.drag = Some(Drag::Select);
            }
        }
        self.goal_x = None;
        self.follow_context(was_math);
    }

    fn on_mouse_move(&mut self, x: f32, y: f32, mods: Modifiers) {
        if self.pointer != (x, y) {
            self.tooltip_ready = false;
        }
        self.pointer = (x, y);
        if self.picture.is_some() {
            self.picture_drag(x, y, mods);
            return;
        }
        match self.drag {
            Some(Drag::Select) => {
                if let Some(pos) = self.pos_at(x, y) {
                    self.editor.move_to(pos, true);
                }
            }
            Some(Drag::Scroll { grab }) => self.drag_scrollbar(y - grab),
            Some(Drag::Zoom) => self.drag_zoom(x),
            None => self.hover_menu(x, y),
        }
    }

    fn on_mouse_up(&mut self) {
        self.picture_up();
        if self.drag == Some(Drag::Select)
            && !self.editor.selection().is_caret()
            && let Some(marks) = self.painter.take()
        {
            self.act("format.paste", &json!({"marks": marks}));
        }
        self.drag = None;
    }

    fn on_wheel(&mut self, dy: f32, mods: Modifiers) {
        if mods.ctrl {
            let id = if dy > 0.0 {
                "view.zoom_in"
            } else {
                "view.zoom_out"
            };
            self.act(id, &Value::Null);
        } else if self.menu.is_some()
            || self
                .dialog
                .as_ref()
                .is_some_and(|d| d.kind == DialogKind::AutoCorrect)
        {
            self.menu_scroll = (self.menu_scroll - dy).max(0.0);
        } else if self.dialog.is_none() {
            if mods.shift {
                self.scroll.0 -= dy;
            } else {
                self.scroll.1 -= dy;
            }
            self.clamp_scroll();
        }
    }

    pub(crate) fn open_menu(&mut self, menu: MenuId, anchor: R) {
        self.menu = Some(menu);
        self.menu_anchor = anchor;
        self.menu_scroll = 0.0;
        self.table_hover = (0, 0);
        self.emojis.query.clear();
    }

    fn press(&mut self, hit: Hit, x: f32, y: f32) {
        self.press_at(hit.action, hit.r, x, y);
    }

    /// Une entrée choisie au clavier.
    pub(crate) fn press_action(&mut self, action: Action, r: R) {
        self.press_at(action, r, r.x, r.y);
    }

    fn press_at(&mut self, action: Action, r: R, x: f32, y: f32) {
        match action {
            Action::None => {}
            Action::Cmd(id, params) => {
                self.menu = None;
                self.search_focus = false;
                if self.tab == Tab::File {
                    self.tab = Tab::Home;
                }
                self.act(id, &params);
            }
            Action::Menu(menu) => {
                if self.menu == Some(menu) {
                    self.menu = None;
                } else {
                    self.open_menu(menu, r);
                }
            }
            Action::Ui(ui) => self.ui(ui, r, x, y),
        }
    }

    fn ui(&mut self, ui: Ui, r: R, x: f32, y: f32) {
        match ui {
            Ui::Nothing => {}
            Ui::Picture(action) => self.picture_action(action),
            Ui::Link(action) => self.link_action(action),
            Ui::Submenu(i) => self.open_sub(i),
            Ui::CloseMenu => self.menu = None,
            Ui::Tab(t) => {
                self.menu = None;
                if t != Tab::File {
                    self.previous_tab = t;
                    self.ribbon = true;
                }
                self.tab = t;
            }
            Ui::Dialog(kind) => {
                self.menu = None;
                self.open_dialog(kind);
            }
            Ui::Field(i) => self.focus_field(i),
            Ui::Choice(i, j) => self.choose(i, j),
            Ui::Button(b) => self.dialog_button(b),
            Ui::NavTab(results) => {
                self.nav_results = results;
                self.search_focus = results;
            }
            Ui::NavClose => {
                self.nav = false;
                self.search_focus = false;
                self.search.results.clear();
            }
            Ui::SearchField => self.search_focus = true,
            Ui::Result(i) => {
                self.search_focus = false;
                self.go_to_result(i);
            }
            Ui::Heading(block) => {
                let pos = Pos::new(&block, 0);
                self.act("cursor.set", &json!({"focus": pos}));
                self.reveal_at_top();
            }
            Ui::Status(item) => {
                let show = !self.status.shows(item);
                self.act("view.status_bar", &json!({"item": item.id(), "show": show}));
            }
            Ui::ScrollThumb => self.drag = Some(Drag::Scroll { grab: y - r.y }),
            Ui::ZoomSlider => {
                self.drag = Some(Drag::Zoom);
                self.drag_zoom(x);
            }
            Ui::Minimize => self.requests.push(WindowRequest::Minimize),
            Ui::Maximize => self.requests.push(WindowRequest::ToggleMaximize),
            Ui::CloseWindow => self.guard(Pending::Close),
            Ui::TitleBar => self.requests.push(WindowRequest::Drag),
            Ui::Back => self.tab = Tab::Home,
            Ui::New(id) => {
                self.tab = Tab::Home;
                self.act("file.new", &json!({"template": id}));
            }
            Ui::Recover(accept) => self.recover(accept),
            Ui::Matrix(rows, cols, brackets) => {
                self.menu = None;
                if let Some((open, close)) = brackets {
                    self.act(
                        "equation.structure",
                        &json!({"kind": "d", "begChr": open, "endChr": close}),
                    );
                }
                self.act(
                    "equation.structure",
                    &json!({"kind": "m", "rows": rows, "cols": cols}),
                );
            }
            Ui::Emoji(e) => self.pick_emoji(&e),
            Ui::Spell(action) => self.spell_action(action),
            Ui::Language(tag) => self.set_language(tag),
            Ui::Auto(action) => self.auto_action(action),
            Ui::EmojiTone(t) => self.emoji_tone(t),
            Ui::EmojiScroll(y) => self.menu_scroll = y,
            Ui::Cases(rows) => {
                self.menu = None;
                self.act(
                    "equation.structure",
                    &json!({"kind": "d", "begChr": "{", "endChr": ""}),
                );
                self.act(
                    "equation.structure",
                    &json!({"kind": "eqArr", "rows": rows}),
                );
            }
        }
    }
}

/// Le PNG d’une image copiée seule.
fn picture_alone(f: &Fragment) -> Option<Vec<u8>> {
    let [block] = f.blocks.as_slice() else {
        return None;
    };
    let src = match &block.kind {
        cahier_core::BlockKind::Image(img) => &img.src,
        cahier_core::BlockKind::Paragraph { content } => match content.as_slice() {
            [cahier_core::Inline::Image(img)] => &img.src,
            _ => return None,
        },
        _ => return None,
    };
    let data = cahier_core::base64::decode(f.media.get(src)?)?;
    if src.ends_with(".png") {
        return Some(data);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::load_from_memory(&data)
        .ok()?
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    Some(out.into_inner())
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn safe_file_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if r#"<>:"/\|?*"#.contains(c) { '-' } else { c })
        .collect();
    if s.trim().is_empty() {
        "Sans titre".into()
    } else {
        s.trim().into()
    }
}
