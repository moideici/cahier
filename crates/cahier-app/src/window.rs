//! La fenêtre : `winit` traduit en [`InputEvent`], `wgpu` pose l'image composée par le CPU.
//! Au repos rien n'est redessiné.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cahier_mcp::live;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{CursorIcon, ResizeDirection, Window, WindowId};

use crate::gpu::Surface;
use crate::host::Host;
use crate::keys::is_alt_gr;
use crate::picture::Pointer;
use crate::scene::{Action, Ui};
use crate::{App, InputEvent, Modifiers, Pending, WindowRequest};

const TOOLTIP: Duration = Duration::from_millis(600);
const AUTOSAVE: Duration = Duration::from_secs(20);
const EDGE: f32 = 5.0;
const TYPING: Duration = Duration::from_secs(3);

struct System {
    clipboard: Option<arboard::Clipboard>,
}

/// Position de la souris à l’écran : un dépôt de fichier ne la donne pas.
#[cfg(windows)]
fn cursor_on_screen() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT::default();
    // SAFETY : écrit seulement dans `p`.
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

impl Host for System {
    fn clipboard_text(&mut self) -> Option<String> {
        self.clipboard.as_mut()?.get_text().ok()
    }
    fn set_clipboard(&mut self, text: &str) {
        if let Some(c) = &mut self.clipboard {
            // Un presse-papiers occupé par un autre programme : la copie interne reste.
            let _ = c.set_text(text);
        }
    }
    fn clipboard_image(&mut self) -> Option<Vec<u8>> {
        let img = self.clipboard.as_mut()?.get_image().ok()?;
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(
            &mut out,
            img.width.try_into().ok()?,
            img.height.try_into().ok()?,
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .ok()?
            .write_image_data(&img.bytes)
            .ok()?;
        Some(out)
    }
    fn set_clipboard_image(&mut self, data: &[u8]) {
        let Some(c) = &mut self.clipboard else { return };
        if let Ok(img) = image::load_from_memory(data) {
            let rgba = img.into_rgba8();
            let _ = c.set_image(arboard::ImageData {
                width: rgba.width() as usize,
                height: rgba.height() as usize,
                bytes: rgba.into_raw().into(),
            });
        }
    }
    #[cfg(windows)]
    fn clipboard_stamp(&mut self) -> Option<u64> {
        use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
        // SAFETY : sans argument ni effet.
        Some(u64::from(unsafe { GetClipboardSequenceNumber() }))
    }
    #[cfg(windows)]
    fn caps_lock(&mut self) -> bool {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL};
        // SAFETY : lit l'état d'une touche, sans effet.
        unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) & 1 != 0 }
    }
    fn open_url(&mut self, url: &str) {
        // L’adresse a été filtrée (`https`, `http`, `mailto`) ; aucun interpréteur entre deux.
        #[cfg(windows)]
        let _ = std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn();
        #[cfg(not(windows))]
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
    fn pick_open(&mut self, images: bool) -> Option<PathBuf> {
        let dialog = rfd::FileDialog::new();
        if images {
            dialog.add_filter(
                "Images",
                &["png", "jpg", "jpeg", "gif", "bmp", "webp", "svg"],
            )
        } else {
            dialog.add_filter("Documents", &["dpr", "docx"])
        }
        .pick_file()
    }
    fn pick_save(&mut self, name: &str) -> Option<PathBuf> {
        let dialog = rfd::FileDialog::new();
        if name.ends_with(".pdf") {
            dialog.add_filter("PDF", &["pdf"])
        } else {
            dialog.add_filter("Documents Cahier", &["dpr"])
        }
        .set_file_name(name)
        .save_file()
    }
}

/// Paramètres > Accessibilité > Effets visuels > Effets d'animation.
#[cfg(windows)]
fn animations_enabled() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut on = windows::core::BOOL(1);
    // SAFETY : écrit un BOOL dans `on`, sans rien modifier.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_err() || on.as_bool()
}

#[cfg(not(windows))]
fn animations_enabled() -> bool {
    true
}

/// Entre deux images de l'animation d'ouverture.
const FRAME: Duration = Duration::from_millis(8);

/// Nom Word d'une touche, ou `None` pour une touche sans nom (morte, multimédia).
pub(crate) fn key_name(physical: PhysicalKey, unmodified: &Key) -> Option<String> {
    use KeyCode::*;
    if let PhysicalKey::Code(code) = physical {
        // La rangée du haut se désigne par ses chiffres, même en AZERTY.
        let name = match code {
            Digit0 => "0",
            Digit1 => "1",
            Digit2 => "2",
            Digit3 => "3",
            Digit4 => "4",
            Digit5 => "5",
            Digit6 => "6",
            Digit7 => "7",
            Digit8 => "8",
            Digit9 => "9",
            NumpadAdd => "Pavé+",
            NumpadSubtract => "Pavé-",
            Numpad5 => "Pavé5",
            _ => "",
        };
        if !name.is_empty() {
            return Some(name.into());
        }
    }
    let named = |n: &NamedKey| {
        Some(match n {
            NamedKey::Enter => "Entrée",
            NamedKey::Backspace => "Retour arrière",
            NamedKey::Delete => "Suppr",
            NamedKey::Tab => "Tab",
            NamedKey::Escape => "Échap",
            NamedKey::ArrowLeft => "Gauche",
            NamedKey::ArrowRight => "Droite",
            NamedKey::ArrowUp => "Haut",
            NamedKey::ArrowDown => "Bas",
            NamedKey::Home => "Origine",
            NamedKey::End => "Fin",
            NamedKey::PageUp => "PgPréc",
            NamedKey::PageDown => "PgSuiv",
            NamedKey::Insert => "Insert",
            NamedKey::Space => "Espace",
            NamedKey::F1 => "F1",
            NamedKey::F2 => "F2",
            NamedKey::F3 => "F3",
            NamedKey::F4 => "F4",
            NamedKey::F5 => "F5",
            NamedKey::F6 => "F6",
            NamedKey::F7 => "F7",
            NamedKey::F8 => "F8",
            NamedKey::F9 => "F9",
            NamedKey::F10 => "F10",
            NamedKey::F11 => "F11",
            NamedKey::F12 => "F12",
            NamedKey::ContextMenu => "Menu",
            _ => return None,
        })
    };
    match unmodified {
        Key::Named(n) => named(n).map(String::from),
        Key::Character(c) => Some(c.to_uppercase()),
        _ => None,
    }
}

/// Touche ou saisie ? AltGr et les touches mortes sont de la saisie.
pub(crate) fn route(
    name: Option<String>,
    mods: Modifiers,
    text: Option<&str>,
) -> Option<InputEvent> {
    let printable = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control));
    let typed = |t: &str| InputEvent::Text { text: t.into() };
    let Some(key) = name else {
        return printable.map(typed);
    };
    if mods.ctrl || mods.alt {
        if is_alt_gr(&key, mods, printable) {
            return printable.map(typed);
        }
    } else if (key.chars().count() == 1 || key == "Espace" || key.starts_with("Pavé"))
        && let Some(t) = printable
    {
        return Some(typed(t));
    } else if key.chars().count() == 1 {
        return None;
    }
    Some(InputEvent::Key {
        key,
        mods,
        text: None,
    })
}

struct View {
    window: Arc<Window>,
    surface: Surface,
}

/// Retour aux fils de fond pendant qu’ils travaillent.
const POLL: Duration = Duration::from_millis(40);

struct Shell {
    app: App,
    view: Option<View>,
    mods: ModifiersState,
    pointer: (f32, f32),
    last_click: Option<(Instant, f32, f32, u8)>,
    hover: String,
    tooltip_at: Option<Instant>,
    autosave_at: Option<Instant>,
    title: String,
    /// Essai : fenêtre jamais montrée, une image, puis sortie.
    probe: bool,
    failed: bool,
    /// Lots du MCP reçus, et dernière frappe (son bloc est alors protégé).
    mcp: live::Session,
    typed_at: Option<Instant>,
    /// L'animation d'ouverture : voulue, puis l'instant de sa première image.
    animate: bool,
    splash_from: Option<Instant>,
    /// Le bouton enfoncé pendant l'animation : son relâchement ne fait rien.
    swallow_release: bool,
}

impl Shell {
    fn modifiers(&self) -> Modifiers {
        Modifiers {
            ctrl: self.mods.control_key(),
            shift: self.mods.shift_key(),
            alt: self.mods.alt_key(),
        }
    }

    fn redraw(&self) {
        if let Some(v) = &self.view {
            v.window.request_redraw();
        }
    }

    fn send(&mut self, el: &ActiveEventLoop, event: &InputEvent) {
        if let Err(e) = self.app.handle(event) {
            self.app.message = Some(e);
        }
        self.after(el);
    }

    fn after(&mut self, el: &ActiveEventLoop) {
        let requests = std::mem::take(&mut self.app.requests);
        if let Some(v) = &self.view {
            for request in requests {
                match request {
                    WindowRequest::Minimize => v.window.set_minimized(true),
                    WindowRequest::ToggleMaximize => {
                        v.window.set_maximized(!v.window.is_maximized());
                    }
                    WindowRequest::Drag => {
                        // Refusé si le bouton est déjà relâché : sans conséquence.
                        let _ = v.window.drag_window();
                    }
                    WindowRequest::Close => el.exit(),
                }
            }
            let title = format!("{} — Cahier", self.app.document_name());
            if title != self.title {
                v.window.set_title(&title);
                self.title = title;
            }
            // La fenêtre de composition suit le curseur.
            if let Some(c) = self.app.caret_screen() {
                v.window.set_ime_cursor_area(
                    LogicalPosition::new(c.x, c.y),
                    LogicalSize::new(2.0, c.h),
                );
            }
        }
        if self.app.needs_autosave() && self.autosave_at.is_none() {
            self.autosave_at = Some(Instant::now() + AUTOSAVE);
        }
        self.redraw();
    }

    fn resize_edge(&self) -> Option<ResizeDirection> {
        let (x, y) = self.pointer;
        if self.app.maximized {
            return None;
        }
        let (left, right) = (x < EDGE, x > self.app.width - EDGE);
        let (top, bottom) = (y < EDGE, y > self.app.height - EDGE);
        Some(match (left, right, top, bottom) {
            (true, _, true, _) => ResizeDirection::NorthWest,
            (_, true, true, _) => ResizeDirection::NorthEast,
            (true, _, _, true) => ResizeDirection::SouthWest,
            (_, true, _, true) => ResizeDirection::SouthEast,
            (true, ..) => ResizeDirection::West,
            (_, true, ..) => ResizeDirection::East,
            (_, _, true, _) => ResizeDirection::North,
            (_, _, _, true) => ResizeDirection::South,
            _ => return None,
        })
    }

    fn key(&mut self, el: &ActiveEventLoop, event: &KeyEvent) {
        self.typed_at = Some(Instant::now());
        let name = key_name(event.physical_key, &event.key_without_modifiers());
        if let Some(e) = route(name, self.modifiers(), event.text.as_deref()) {
            self.send(el, &e);
        }
    }

    fn mouse_moved(&mut self, el: &ActiveEventLoop, x: f32, y: f32) {
        self.pointer = (x, y);
        let target = self
            .app
            .targets()
            .into_iter()
            .rev()
            .find(|h| h.r.contains(x, y));
        let cursor = match (self.resize_edge(), &target) {
            (Some(d), _) => CursorIcon::from(d),
            (None, Some(h)) if matches!(h.action, Action::Ui(Ui::Field(_) | Ui::SearchField)) => {
                CursorIcon::Text
            }
            (None, Some(_)) => CursorIcon::Default,
            (None, None) => CursorIcon::Text,
        };
        let dragging = self.last_click.is_some() && self.app.dragging();
        let name = target.as_ref().map(|h| h.name.clone()).unwrap_or_default();
        let mods = self.modifiers();
        let picture = self.app.picture_pointer(x, y);
        let cursor = match picture {
            Some(p) if self.resize_edge().is_none() && target.is_none() => match p {
                Pointer::Move => CursorIcon::Move,
                Pointer::Horizontal => CursorIcon::EwResize,
                Pointer::Vertical => CursorIcon::NsResize,
                Pointer::Falling => CursorIcon::NwseResize,
                Pointer::Rising => CursorIcon::NeswResize,
                Pointer::Rotate => CursorIcon::Grab,
            },
            _ => cursor,
        };
        let changed = name != self.hover || dragging || self.app.tooltip_ready;
        if let Some(v) = &self.view {
            v.window.set_cursor(cursor);
        }
        if let Err(e) = self.app.handle(&InputEvent::MouseMove { x, y, mods }) {
            self.app.message = Some(e);
        }
        if changed {
            self.hover = name;
            self.tooltip_at = Some(Instant::now() + TOOLTIP);
            self.after(el);
        }
    }

    fn resized(&mut self) {
        let Some(v) = &mut self.view else { return };
        let size = v.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        v.surface.resize(size.width, size.height);
        let s = v.window.scale_factor() as f32;
        self.app.maximized = v.window.is_maximized();
        let event = InputEvent::Resize {
            width: size.width as f32 / s,
            height: size.height as f32 / s,
            scale: s,
        };
        let _ = self.app.handle(&event);
        v.window.request_redraw();
    }
}

/// Icônes de la fenêtre et de la barre des tâches : la ressource de l'exe, à la taille juste.
#[cfg(windows)]
fn set_icons(window: &Window) {
    use winit::dpi::PhysicalSize;
    use winit::platform::windows::{IconExtWindows, WindowExtWindows};
    use winit::window::Icon;

    let load = |side: f64| {
        let side = (side * window.scale_factor()).round() as u32;
        // Sans ressource (binaire d'essai), la fenêtre garde l'icône par défaut.
        Icon::from_resource(1, Some(PhysicalSize::new(side, side))).ok()
    };
    window.set_window_icon(load(16.0));
    window.set_taskbar_icon(load(32.0));
}

impl ApplicationHandler<live::Job> for Shell {
    fn user_event(&mut self, el: &ActiveEventLoop, job: live::Job) {
        let typing = self.typed_at.is_some_and(|t| t.elapsed() < TYPING);
        job.run(|request| self.app.mcp(&mut self.mcp, request, typing));
        self.after(el);
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Cahier")
            .with_decorations(false)
            // Montrée une fois sa première image posée : jamais de fenêtre blanche.
            .with_visible(false)
            .with_active(!self.probe)
            .with_inner_size(LogicalSize::new(1360.0, 860.0))
            .with_min_inner_size(LogicalSize::new(760.0, 520.0));
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes.with_undecorated_shadow(true)
        };
        let window = match el.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("fenêtre impossible : {e}");
                self.failed = true;
                el.exit();
                return;
            }
        };
        window.set_ime_allowed(true);
        #[cfg(windows)]
        set_icons(&window);
        let surface = match Surface::new(window.clone()) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("affichage impossible : {e}");
                self.failed = true;
                el.exit();
                return;
            }
        };
        self.view = Some(View { window, surface });
        self.resized();
        if self.probe {
            let pix = self.app.render();
            if let Some(v) = &mut self.view {
                v.surface.present(&pix);
                println!(
                    "fenêtre cachée : image de {} × {} posée, document « {} »",
                    pix.width(),
                    pix.height(),
                    self.app.document_name()
                );
                if let Some(m) = &self.app.message {
                    println!("{m}");
                }
            }
            el.exit();
            return;
        }
        if self.animate {
            self.app.set_splash(0.0);
        }
        let pix = self.app.render();
        if let Some(v) = &mut self.view {
            v.surface.present(&pix);
            v.window.set_visible(true);
        }
        if self.animate {
            self.splash_from = Some(Instant::now());
            // Le document se met en page pendant que le logo se compose.
            self.app.prepare_under_splash();
        }
        self.after(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.app.guard(Pending::Close);
                self.after(el);
            }
            WindowEvent::RedrawRequested => {
                if self.view.is_some() {
                    if let Some(from) = self.splash_from
                        && self.app.splash_active()
                    {
                        self.app.set_splash(from.elapsed().as_secs_f32() * 1000.0);
                    }
                    let pix = self.app.render();
                    if let Some(v) = &mut self.view {
                        v.surface.present(&pix);
                    }
                    // Le rendu vient peut-être de demander une vérification.
                    if self.app.background_pending() {
                        el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + POLL));
                    }
                }
            }
            WindowEvent::Resized(_) => self.resized(),
            WindowEvent::ScaleFactorChanged { .. } => {
                #[cfg(windows)]
                if let Some(v) = &self.view {
                    set_icons(&v.window);
                }
                self.resized();
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => {
                // Toute touche coupe l'animation, même une touche morte ou Maj.
                self.app.end_splash();
                if event.physical_key == PhysicalKey::Code(KeyCode::CapsLock) {
                    self.redraw();
                }
                self.key(el, &event);
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                self.send(el, &InputEvent::Compose { text });
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.typed_at = Some(Instant::now());
                self.send(el, &InputEvent::Text { text });
            }
            WindowEvent::CursorMoved { position, .. } => {
                let s = f64::from(self.app.scale);
                self.mouse_moved(el, (position.x / s) as f32, (position.y / s) as f32);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } if self.app.splash_active() => {
                self.app.end_splash();
                self.swallow_release = true;
                self.redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                ..
            } if self.swallow_release => self.swallow_release = false,
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let (x, y) = self.pointer;
                if state == ElementState::Released {
                    self.send(el, &InputEvent::MouseUp { x, y });
                    return;
                }
                if let (Some(d), Some(v)) = (self.resize_edge(), &self.view) {
                    let _ = v.window.drag_resize_window(d);
                    return;
                }
                let now = Instant::now();
                let clicks = match self.last_click {
                    Some((t, lx, ly, n))
                        if now - t < Duration::from_millis(500)
                            && (x - lx).abs() < 4.0
                            && (y - ly).abs() < 4.0 =>
                    {
                        n % 3 + 1
                    }
                    _ => 1,
                };
                self.last_click = Some((now, x, y, clicks));
                // Double-clic sur la barre de titre : agrandir.
                let on_title = clicks == 2
                    && self
                        .app
                        .targets()
                        .into_iter()
                        .rev()
                        .find(|h| h.r.contains(x, y))
                        .is_some_and(|h| h.action == Action::Ui(Ui::TitleBar));
                if on_title {
                    self.app.requests.push(WindowRequest::ToggleMaximize);
                    self.after(el);
                    return;
                }
                let mods = self.modifiers();
                self.send(el, &InputEvent::MouseDown { x, y, mods, clicks });
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Right,
                ..
            } => {
                let (x, y) = self.pointer;
                self.send(el, &InputEvent::ContextMenu { x, y });
            }
            WindowEvent::DroppedFile(path) => {
                #[cfg_attr(not(windows), allow(unused_mut))]
                let (mut x, mut y) = self.pointer;
                #[cfg(windows)]
                if let Some(v) = &self.view
                    && let Some((sx, sy)) = cursor_on_screen()
                    && let Ok(origin) = v.window.inner_position()
                {
                    let s = self.app.scale;
                    (x, y) = ((sx - origin.x) as f32 / s, (sy - origin.y) as f32 / s);
                }
                self.send(el, &InputEvent::Drop { path, x, y });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 60.0,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / self.app.scale,
                };
                let mods = self.modifiers();
                self.send(el, &InputEvent::Wheel { dy, mods });
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if self.tooltip_at.is_some_and(|t| now >= t) {
            self.tooltip_at = None;
            self.app.tooltip_ready = true;
            self.redraw();
        }
        if self.autosave_at.is_some_and(|t| now >= t) {
            self.autosave_at = None;
            self.app.autosave();
        }
        // Correcteur et importation travaillent à côté : on revient lire leurs réponses.
        if self.app.poll_background() {
            self.redraw();
        }
        let poll = self.app.background_pending().then(|| now + POLL);
        let mut frame = None;
        if let Some(from) = self.splash_from {
            if self.app.splash_active() && from.elapsed().as_secs_f32() * 1000.0 < crate::SPLASH_MS
            {
                frame = Some(now + FRAME);
                self.redraw();
            } else {
                // La dernière image, sans voile ; ensuite plus rien ne bouge.
                self.splash_from = None;
                self.app.end_splash();
                self.redraw();
            }
        }
        let next = [self.tooltip_at, self.autosave_at, poll, frame]
            .into_iter()
            .flatten()
            .min();
        el.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

/// `probe` : essai de la fenêtre sans la montrer ni toucher au presse-papiers.
pub fn run(
    mut app: App,
    open: Option<PathBuf>,
    probe: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if !probe {
        app.host = Box::new(System {
            clipboard: arboard::Clipboard::new().ok(),
        });
    }
    if let Some(path) = open {
        app.open(&path);
    }
    if !probe {
        app.start_system_spelling();
        app.import_autocorrect_once();
    }
    let el = EventLoop::<live::Job>::with_user_event().build()?;
    if !probe {
        let proxy = el.create_proxy();
        // Sans canal, l'application marche ; le MCP la dira occupée ou écrira le fichier.
        if let Err(e) = live::serve(move |job| {
            let _ = proxy.send_event(job);
        }) {
            eprintln!("canal MCP impossible : {e}");
        }
    }
    let mut shell = Shell {
        app,
        view: None,
        mods: ModifiersState::empty(),
        pointer: (0.0, 0.0),
        last_click: None,
        hover: String::new(),
        tooltip_at: None,
        autosave_at: None,
        title: String::new(),
        probe,
        failed: false,
        mcp: live::Session::default(),
        typed_at: None,
        animate: !probe && animations_enabled(),
        splash_from: None,
        swallow_release: false,
    };
    el.run_app(&mut shell)?;
    if shell.failed {
        return Err("la fenêtre n’a pas pu s’ouvrir".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALTGR: Modifiers = Modifiers {
        ctrl: true,
        shift: false,
        alt: true,
    };

    #[test]
    fn keys_and_typing() {
        let text = |t: &str| Some(InputEvent::Text { text: t.into() });
        let none = Modifiers::default();
        assert_eq!(route(Some("A".into()), none, Some("a")), text("a"));
        assert_eq!(route(Some("0".into()), ALTGR, Some("@")), text("@"));
        assert_eq!(route(None, none, Some("ê")), text("ê"));
        assert_eq!(route(Some("Espace".into()), none, Some(" ")), text(" "));
        assert!(matches!(
            route(Some("Entrée".into()), none, Some("\r")),
            Some(InputEvent::Key { .. })
        ));
        let ctrl = Modifiers { ctrl: true, ..none };
        assert!(matches!(
            route(Some("G".into()), ctrl, Some("\u{7}")),
            Some(InputEvent::Key { .. })
        ));
        let digit = key_name(
            PhysicalKey::Code(KeyCode::Digit8),
            &Key::Character("_".into()),
        );
        assert_eq!(digit.as_deref(), Some("8"));
    }
}
