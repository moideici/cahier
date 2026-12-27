//! Sélecteur d'emojis (Insertion) : catégories, recherche en français, récents, teinte de peau.
//! Ne montre que ce que la police de Windows sait dessiner d'un seul tenant.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use cahier_layout::FontData;
use serde_json::{Value, json};
use vello_cpu::kurbo::Affine;
use vello_cpu::peniko::Color;
use vello_cpu::{Glyph, Pixmap, RenderContext, Resources};

use super::menus::MenuId;
use super::{Action, Scene, Ui};
use crate::App;
use crate::canvas::{Font, R};
use crate::theme::{self, Rgba};

const DATA: &str = include_str!("../../assets/emoji/fr.tsv");
/// Icônes des catégories, dans l'ordre des données.
const ICONS: [&str; 9] = [
    "smile",
    "user-round",
    "leaf",
    "apple",
    "plane",
    "trophy",
    "lightbulb",
    "shapes",
    "flag",
];
/// Couleurs des pastilles de teinte : sans teinte, puis de la plus claire à la plus foncée.
const SWATCHES: [Rgba; 6] = [
    [0xFF, 0xC8, 0x3D, 255],
    [0xF7, 0xD7, 0xC4, 255],
    [0xD8, 0xB0, 0x94, 255],
    [0xBB, 0x91, 0x67, 255],
    [0x8E, 0x56, 0x2E, 255],
    [0x61, 0x3D, 0x30, 255],
];
const COLS: usize = 9;
const CELL: f32 = 36.0;
const HEAD: f32 = 26.0;
const RECENT_MAX: usize = COLS * 3;

struct Item {
    text: &'static str,
    name: &'static str,
    /// Nom et mots-clés, sans accents, pour chercher.
    search: String,
    tones: Vec<&'static str>,
}

struct Group {
    name: &'static str,
    items: Vec<Item>,
}

fn catalog() -> &'static [Group] {
    static CATALOG: OnceLock<Vec<Group>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut groups: Vec<Group> = Vec::new();
        for line in DATA.lines() {
            if let Some(name) = line.strip_prefix('@') {
                groups.push(Group {
                    name,
                    items: Vec::new(),
                });
                continue;
            }
            let mut fields = line.split('\t');
            let (Some(text), Some(name), Some(group)) =
                (fields.next(), fields.next(), groups.last_mut())
            else {
                continue;
            };
            if !cahier_math::emoji::is_whole(text) {
                continue;
            }
            let keys = fields.next().unwrap_or("");
            group.items.push(Item {
                text,
                name,
                search: fold(&format!("{name}|{keys}")),
                tones: fields.next().map_or_else(Vec::new, |t| {
                    t.split(' ')
                        .filter(|t| cahier_math::emoji::is_whole(t))
                        .collect()
                }),
            });
        }
        groups
    })
}

/// Minuscules sans accents ni ligatures : « étoile » se trouve en tapant « etoile », « cœur »
/// en tapant « coeur ».
fn fold(s: &str) -> String {
    s.to_lowercase()
        .replace('œ', "oe")
        .replace('æ', "ae")
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            '’' => '\'',
            c => c,
        })
        .collect()
}

/// Chaque mot tapé doit commencer un mot du nom ou des mots-clés. Le nom passe devant.
fn search(query: &str) -> Vec<&'static Item> {
    let query = fold(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    let starts = |text: &str, word: &str| {
        text.split([' ', '|', '\'', '-', ':'])
            .any(|w| w.starts_with(word))
    };
    let mut found: Vec<(u8, &Item)> = catalog()
        .iter()
        .flat_map(|g| &g.items)
        .filter(|i| words.iter().all(|w| starts(&i.search, w)))
        .map(|i| {
            let name = i.search.split('|').next().unwrap_or("");
            // « cœur » est le nom du cœur anatomique ; c'est le rouge qu'on veut d'abord.
            let heart = i.text == "❤️" && query.trim() == "coeur";
            let rank = if heart || name == query.trim() {
                0
            } else if words.iter().all(|w| starts(name, w)) {
                1
            } else {
                2
            };
            (rank, i)
        })
        .collect();
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1).collect()
}

/// Ce que le sélecteur retient d'une fois à l'autre (`emojis.json`), et ses dessins.
#[derive(Default)]
pub struct Picker {
    pub query: String,
    pub recent: Vec<String>,
    /// 0 : sans teinte ; 1 à 5.
    pub tone: usize,
    drawn: HashMap<(String, u16), Arc<Pixmap>>,
}

impl Picker {
    pub fn load(dir: &Path) -> Picker {
        let v: Value = std::fs::read_to_string(dir.join("emojis.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Picker {
            recent: v["recent"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|s| s.chars().count() <= 12)
                .take(RECENT_MAX)
                .map(String::from)
                .collect(),
            tone: v["tone"].as_u64().map_or(0, |t| (t as usize).min(5)),
            ..Picker::default()
        }
    }

    fn save(&self, dir: &Path) {
        let v = json!({"recent": self.recent, "tone": self.tone});
        // Perdre les récents ne gêne personne : un échec ne s'affiche pas.
        let _ = std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(dir.join("emojis.json"), v.to_string()));
    }

    fn used(&mut self, emoji: &str) {
        self.recent.retain(|r| r != emoji);
        self.recent.insert(0, emoji.into());
        self.recent.truncate(RECENT_MAX);
    }

    fn pixmap(&mut self, emoji: &str, side: u16) -> Option<Arc<Pixmap>> {
        if let Some(p) = self.drawn.get(&(emoji.to_string(), side)) {
            return Some(p.clone());
        }
        let shaped = cahier_math::emoji::shape(emoji)?;
        let data = cahier_math::emoji::font()?;
        let font = FontData::new(vello_cpu::peniko::Blob::new(Arc::new(data)), 0);
        let mut ctx = RenderContext::new(side, side);
        let mut resources = Resources::new();
        ctx.set_transform(Affine::IDENTITY);
        ctx.set_paint(Color::from_rgba8(0, 0, 0, 255));
        // Le dessin de Segoe tient dans 1,35 cadratin de large, centré un peu au-dessus de la
        // ligne de base.
        let size = f32::from(side) / shaped.advance.max(1.35);
        let x = (f32::from(side) - shaped.advance * size) / 2.0;
        let base = f32::from(side) / 2.0 + size * 0.36;
        let _ = ctx
            .glyph_run(&mut resources, &font)
            .font_size(size)
            .hint(false)
            .fill_glyphs(shaped.glyphs.iter().map(|&(id, gx, gy)| Glyph {
                id: id.into(),
                x: x + gx * size,
                y: base + gy * size,
            }));
        let mut pix = Pixmap::new(side, side);
        ctx.flush();
        ctx.render(&mut pix, &mut resources);
        let pix = Arc::new(pix);
        self.drawn.insert((emoji.to_string(), side), pix.clone());
        Some(pix)
    }
}

struct Section {
    title: &'static str,
    /// Texte à insérer et nom.
    items: Vec<(&'static str, &'static str)>,
}

impl App {
    /// L'emoji dans la teinte choisie.
    fn tinted(&self, item: &'static Item) -> (&'static str, &'static str) {
        let text = self
            .emojis
            .tone
            .checked_sub(1)
            .and_then(|t| item.tones.get(t).copied())
            .unwrap_or(item.text);
        (text, item.name)
    }

    fn emoji_sections(&self) -> Vec<Section> {
        if !self.emojis.query.trim().is_empty() {
            return vec![Section {
                title: "Résultats",
                items: search(&self.emojis.query)
                    .into_iter()
                    .map(|i| self.tinted(i))
                    .collect(),
            }];
        }
        let mut out = Vec::new();
        let recent: Vec<(&str, &str)> = self
            .emojis
            .recent
            .iter()
            .filter_map(|r| {
                catalog().iter().flat_map(|g| &g.items).find_map(|i| {
                    std::iter::once(i.text)
                        .chain(i.tones.iter().copied())
                        .find(|t| t == r)
                        .map(|t| (t, i.name))
                })
            })
            .collect();
        if !recent.is_empty() {
            out.push(Section {
                title: "Récents",
                items: recent,
            });
        }
        out.extend(catalog().iter().map(|g| Section {
            title: g.name,
            items: g.items.iter().map(|i| self.tinted(i)).collect(),
        }));
        out
    }

    pub(super) fn popup_emoji(&mut self, s: &mut Scene, anchor: R) {
        let w = COLS as f32 * CELL + 16.0;
        let r = self.panel(s, anchor, w, 470.0);

        // Recherche.
        let field = R::new(r.x + 8.0, r.y + 8.0, r.w - 16.0, 30.0);
        s.c.round(field, 6.0, theme::PAPER);
        s.c.frame(field, 6.0, theme::NAVY);
        s.c.icon("search", field.x + 8.0, field.y + 8.0, 14.0, theme::SLATE);
        let font = Font::new(theme::UI, 13.0);
        let (x, cy) = (field.x + 30.0, field.y + field.h / 2.0);
        let typed = if self.emojis.query.is_empty() {
            s.c.text("Rechercher", x + 3.0, cy, font, theme::DISABLED);
            0.0
        } else {
            s.c.text(&self.emojis.query, x, cy, font, theme::INK)
        };
        s.c.rect(R::new(x + typed + 1.0, cy - 8.0, 1.0, 16.0), theme::INK);
        s.hit(field, Action::Ui(Ui::Nothing), "emoji:recherche", "");

        // Catégories.
        let sections = self.emoji_sections();
        let searching = !self.emojis.query.trim().is_empty();
        let heights: Vec<f32> = sections
            .iter()
            .map(|g| HEAD + g.items.len().div_ceil(COLS) as f32 * CELL)
            .collect();
        let content: f32 = heights.iter().sum::<f32>() + 4.0;
        // Pendant une recherche, les catégories laissent la place aux résultats.
        let top = field.bottom() + if searching { 8.0 } else { 40.0 };
        let body = R::new(
            r.x + 1.0,
            top,
            r.w - 2.0,
            (r.bottom() - 36.0 - top).max(0.0),
        );
        let scroll = self.menu_scroll.min((content - body.h).max(0.0));
        self.menu_scroll = scroll;

        let offsets: Vec<f32> = heights
            .iter()
            .scan(0.0, |y, h| {
                let at = *y;
                *y += h;
                Some(at)
            })
            .collect();
        // La dernière section commencée au-dessus du haut visible ; au bout, la dernière.
        let current = if scroll + body.h >= content - 1.0 && scroll > 0.0 {
            sections.len().saturating_sub(1)
        } else {
            offsets
                .iter()
                .rposition(|&o| o <= scroll + 1.0)
                .unwrap_or(0)
        };
        let step = (r.w - 16.0) / 10.0;
        let mut tab = r.x + 8.0;
        if !searching {
            for (i, section) in sections.iter().enumerate() {
                let icon = catalog()
                    .iter()
                    .position(|g| g.name == section.title)
                    .map_or("history", |g| ICONS[g.min(ICONS.len() - 1)]);
                let q = R::new(tab, field.bottom() + 6.0, step, 30.0);
                s.backdrop(q, true, false);
                let on = i == current;
                let color = if on { theme::NAVY } else { theme::SLATE };
                s.c.icon(icon, q.x + q.w / 2.0 - 8.0, q.y + 6.0, 16.0, color);
                if on {
                    s.c.round(
                        R::new(q.x + 6.0, q.bottom(), q.w - 12.0, 2.0),
                        1.0,
                        theme::NAVY,
                    );
                }
                s.hit(
                    q,
                    Action::Ui(Ui::EmojiScroll(offsets[i])),
                    format!("emoji:catégorie:{}", section.title),
                    section.title,
                );
                tab += step;
            }
        }
        s.c.rect(
            R::new(r.x + 1.0, body.y - 1.0, r.w - 2.0, s.c.hairline()),
            theme::LINE,
        );

        // La grille : seul ce qui se voit est dessiné.
        s.c.push_clip(body);
        let side = (28.0 * s.c.scale).round() as u16;
        let mut y = body.y - scroll;
        for (section, height) in sections.iter().zip(&heights) {
            if y + height >= body.y && y <= body.bottom() {
                s.c.text(
                    &section.title.to_uppercase(),
                    r.x + 12.0,
                    y + HEAD / 2.0 + 2.0,
                    Font::new(theme::MONO, 8.5),
                    theme::SLATE,
                );
                for (i, &(text, name)) in section.items.iter().enumerate() {
                    let q = R::new(
                        r.x + 8.0 + (i % COLS) as f32 * CELL,
                        y + HEAD + (i / COLS) as f32 * CELL,
                        CELL,
                        CELL,
                    );
                    let top = q.y.max(body.y);
                    let visible = R::new(q.x, top, q.w, q.bottom().min(body.bottom()) - top);
                    if visible.h <= 0.0 {
                        continue;
                    }
                    s.backdrop(visible, true, false);
                    if s.c.drawing()
                        && let Some(pix) = self.emojis.pixmap(text, side)
                    {
                        let half = f32::from(side) / s.c.scale / 2.0;
                        let at = R::new(
                            q.x + CELL / 2.0 - half,
                            q.y + CELL / 2.0 - half,
                            2.0 * half,
                            2.0 * half,
                        );
                        s.c.image(&pix, at);
                    }
                    s.hit(
                        visible,
                        Action::Ui(Ui::Emoji(text.into())),
                        format!("emoji:{text}"),
                        name,
                    );
                }
            }
            y += height;
        }
        if searching && sections[0].items.is_empty() {
            s.c.text_center(
                "Aucun résultat",
                body.x + body.w / 2.0,
                body.y + 60.0,
                Font::new(theme::UI, 12.5),
                theme::SLATE,
            );
        }
        s.c.pop_clip();
        if content > body.h {
            let k = body.h / content;
            let thumb = R::new(
                r.right() - 6.0,
                body.y + scroll * k + 2.0,
                3.0,
                body.h * k - 4.0,
            );
            s.c.round(thumb, 1.5, theme::DISABLED);
        }

        // Teinte de peau.
        let foot = R::new(r.x + 1.0, r.bottom() - 36.0, r.w - 2.0, 35.0);
        s.c.rect(R::new(foot.x, foot.y, foot.w, s.c.hairline()), theme::LINE);
        for (i, color) in SWATCHES.into_iter().enumerate() {
            let q = R::new(
                foot.right() - 6.0 - (6 - i) as f32 * 28.0,
                foot.y + 4.0,
                28.0,
                28.0,
            );
            let on = i == self.emojis.tone;
            s.backdrop(q, true, false);
            s.c.round(q.inset(7.0), 7.0, color);
            if on {
                s.c.frame(q.inset(3.0), 11.0, theme::NAVY);
            }
            let tips = [
                "Sans teinte",
                "Peau claire",
                "Peau moyennement claire",
                "Peau légèrement mate",
                "Peau mate",
                "Peau foncée",
            ];
            let action = if on { Ui::Nothing } else { Ui::EmojiTone(i) };
            s.hit(q, Action::Ui(action), format!("emoji:teinte:{i}"), tips[i]);
        }
    }

    /// Insère, retient, referme.
    pub(crate) fn pick_emoji(&mut self, emoji: &str) {
        self.menu = None;
        self.emojis.used(emoji);
        self.emojis.save(self.state.dir());
        self.act("insert.symbol", &json!({"char": emoji}));
    }

    pub(crate) fn emoji_tone(&mut self, tone: usize) {
        self.emojis.tone = tone.min(5);
        self.emojis.save(self.state.dir());
    }

    /// Frappe pendant que le sélecteur est ouvert : la recherche. Rend vrai s'il l'est.
    pub(crate) fn emoji_text(&mut self, text: &str) -> bool {
        if self.menu != Some(MenuId::Emoji) {
            return false;
        }
        if self.emojis.query.chars().count() < 40 {
            self.emojis.query.push_str(text);
            self.menu_scroll = 0.0;
        }
        true
    }

    /// Retour arrière efface la recherche, Entrée insère le premier résultat.
    pub(crate) fn emoji_key(&mut self, key: &str) {
        match key {
            "Retour arrière" => {
                self.emojis.query.pop();
                self.menu_scroll = 0.0;
            }
            "Entrée" => {
                if let Some(&(text, _)) =
                    self.emoji_sections().first().and_then(|s| s.items.first())
                {
                    self.pick_emoji(text);
                }
            }
            _ => {}
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn french_search_ignores_accents_and_font_gaps_are_hidden() {
        let all: usize = catalog().iter().map(|g| g.items.len()).sum();
        assert!(all > 1500, "{all} emojis seulement");
        let first = |q: &str| search(q).first().map(|i| i.text);
        assert_eq!(first("fusee"), Some("🚀"));
        assert_eq!(first("Étoile"), Some("⭐"));
        assert!(search("zzzz").is_empty());
        // Segoe n'a pas les drapeaux de pays : aucun n'est proposé.
        assert!(catalog().iter().flat_map(|g| &g.items).all(|i| {
            !i.text
                .starts_with(|c| ('\u{1F1E6}'..='\u{1F1FF}').contains(&c))
        }));
    }

    #[test]
    fn a_ligature_is_found_with_two_letters() {
        for query in ["coeur", "cœur", "Coeur rouge"] {
            assert!(search(query).iter().any(|i| i.text == "❤️"), "{query}");
        }
        assert_eq!(search("cœur")[0].text, "❤️");
        assert!(!search("oeil").is_empty());
    }
}
