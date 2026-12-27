//! L'animation d'ouverture : le logo se compose sur le bleu nuit, puis le voile s'efface sur le
//! document, déjà chargé. Moins d'une seconde ; un clic ou une touche la coupe.

use vello_cpu::Pixmap;
use vello_cpu::peniko::color::PremulRgba8;

use crate::App;
use crate::canvas::{Canvas, Font, R};
use crate::theme::{self, Rgba};

/// Durée totale, en millisecondes.
pub const DURATION: f32 = 850.0;
/// Le voile commence à s'effacer : le document apparaît dessous.
pub const FADE: f32 = 600.0;

#[derive(Default)]
pub struct Splash {
    /// Millisecondes écoulées ; `None` : pas d'animation.
    at: Option<f32>,
    /// Le document tel qu'il apparaîtra.
    under: Option<Pixmap>,
}

/// Avancement de 0 à 1 entre `from` et `to`, freiné à l'arrivée.
fn ease(t: f32, from: f32, to: f32) -> f32 {
    let k = ((t - from) / (to - from)).clamp(0.0, 1.0);
    1.0 - (1.0 - k).powi(3)
}

fn faded(c: Rgba, alpha: f32) -> Rgba {
    [c[0], c[1], c[2], (f32::from(c[3]) * alpha).round() as u8]
}

impl Splash {
    pub(crate) fn at(&self) -> Option<f32> {
        self.at
    }
}

impl App {
    /// Place l'animation à `ms` ; au-delà de sa durée, elle est finie.
    pub fn set_splash(&mut self, ms: f32) {
        if ms < DURATION {
            self.splash.at = Some(ms.max(0.0));
        } else {
            self.end_splash();
        }
    }

    pub fn end_splash(&mut self) {
        self.splash = Splash::default();
    }

    pub fn splash_active(&self) -> bool {
        self.splash.at.is_some()
    }

    /// Met en page et trame le document pendant que le logo est seul à l'écran.
    pub fn prepare_under_splash(&mut self) {
        if self.splash.at.is_some() {
            let pix = self.render_window();
            self.splash.under = Some(pix);
        }
    }

    pub(crate) fn render_splash(&mut self, t: f32) -> Pixmap {
        let scale = self.scale;
        let w = (self.width * scale).round().clamp(1.0, 16000.0) as u16;
        let h = (self.height * scale).round().clamp(1.0, 16000.0) as u16;
        let mut kit = self.text.take().unwrap_or_default();
        let mut c = Canvas::new(&mut kit, w, h, scale);
        c.rect(R::new(0.0, 0.0, self.width, self.height), theme::NAVY);
        draw(&mut c, self.width, self.height, t);
        let mut veil = c.finish();
        self.text = Some(kit);
        let opacity = 1.0 - ease(t, FADE, DURATION);
        if opacity >= 1.0 {
            return veil;
        }
        if self
            .splash
            .under
            .as_ref()
            .is_none_or(|u| u.width() != w || u.height() != h)
        {
            self.prepare_under_splash();
        }
        let Some(under) = &self.splash.under else {
            return veil;
        };
        let a = (opacity * 255.0).round() as u32;
        for (top, below) in veil.data_mut().iter_mut().zip(under.data()) {
            let mix =
                |t: u8, b: u8| ((u32::from(t) * a + u32::from(b) * (255 - a) + 127) / 255) as u8;
            *top = PremulRgba8 {
                r: mix(top.r, below.r),
                g: mix(top.g, below.g),
                b: mix(top.b, below.b),
                a: 255,
            };
        }
        veil
    }
}

/// Le logo (`design/logo/cahier-inverse.svg`, dessiné sur 256) et le nom, au centre.
fn draw(c: &mut Canvas, width: f32, height: f32, t: f32) {
    const SIZE: f32 = 128.0;
    let u = SIZE / 256.0;
    // La page monte en apparaissant.
    let page = ease(t, 0.0, 260.0);
    let x = (width - SIZE) / 2.0;
    let y = (height - SIZE) / 2.0 - 30.0 + 12.0 * (1.0 - page);
    let part = |c: &mut Canvas, px: f32, py: f32, w: f32, h: f32, radius: f32, color: Rgba| {
        c.round(
            R::new(x + px * u, y + py * u, w * u, h * u),
            radius * u,
            color,
        );
    };
    part(c, 36.0, 16.0, 184.0, 224.0, 24.0, faded(theme::PAPER, page));
    // Le dos se trace de haut en bas.
    let spine = ease(t, 140.0, 420.0);
    if spine > 0.0 {
        part(c, 68.0, 16.0, 20.0, 224.0 * spine, 0.0, theme::ROSE);
    }
    // L'étiquette glisse à sa place.
    let label = ease(t, 270.0, 470.0);
    if label > 0.0 {
        let slide = 18.0 * (1.0 - label);
        part(
            c,
            108.0 + slide,
            56.0,
            92.0,
            56.0,
            8.0,
            faded(theme::NAVY, label),
        );
    }
    let name = ease(t, 300.0, 540.0);
    if name > 0.0 {
        c.text_center(
            "Cahier",
            width / 2.0,
            (height + SIZE) / 2.0 - 30.0 + 30.0 + 8.0 * (1.0 - name),
            Font::new(theme::HEADING, 30.0).bold(),
            faded(theme::PAPER, name),
        );
    }
}
