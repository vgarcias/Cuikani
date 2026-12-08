#![cfg_attr(not(test), windows_subsystem = "windows")]
//! Cuikani: a modern window around the yt-dlp engine that saves the audio of a
//! YouTube link as an MP3 in the best quality (see MECHANICS.md).

mod engine;
mod setup;

use eframe::egui;
use egui::{Align, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Margin, RichText, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

// ---------- look ----------
const BG: Color32 = Color32::from_rgb(0x0E, 0x10, 0x16);
const PANEL: Color32 = Color32::from_rgb(0x14, 0x17, 0x20);
const CARD: Color32 = Color32::from_rgb(0x1A, 0x1E, 0x2A);
const CARD_HI: Color32 = Color32::from_rgb(0x22, 0x27, 0x36);
const BORDER: Color32 = Color32::from_rgb(0x2A, 0x30, 0x42);
const TEXT: Color32 = Color32::from_rgb(0xEC, 0xEE, 0xF4);
const MUTED: Color32 = Color32::from_rgb(0x8C, 0x93, 0xA8);
const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x3D, 0x6E);
const ACCENT2: Color32 = Color32::from_rgb(0x8B, 0x5C, 0xF6);
/// The «Abrir reproductor» button.
const PLAYER: Color32 = Color32::from_rgb(0x9F, 0x67, 0x9A);
const OK: Color32 = Color32::from_rgb(0x34, 0xD3, 0x99);
const BAD: Color32 = Color32::from_rgb(0xF8, 0x71, 0x71);
const WARN: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);

/// How to get ffmpeg where Cuikani does not download it.
const FFMPEG_HINT: &str = if cfg!(target_os = "macos") {
    ": instálalo con «brew install ffmpeg»"
} else if cfg!(windows) {
    ""
} else {
    ": instálalo con tu gestor de paquetes (p. ej. «sudo apt install ffmpeg»)"
};

/// How many links download at the same time.
const MAX_PARALLEL: usize = 2;
/// Frames drawn before the picture is taken with --screenshot.
const SCREENSHOT_FRAMES: u64 = 120;

// ---------- settings kept between runs ----------
#[derive(Serialize, Deserialize, Clone)]
struct Config {
    out_dir: PathBuf,
    tools_dir: Option<PathBuf>,
    embed_meta: bool,
    whole_playlist: bool,
}

impl Default for Config {
    fn default() -> Self {
        let music = dirs::audio_dir()
            .or_else(|| dirs::home_dir().map(|h| h.join("Music")))
            .unwrap_or_else(|| PathBuf::from("."));
        Self { out_dir: music, tools_dir: None, embed_meta: true, whole_playlist: false }
    }
}

/// `%APPDATA%\Cuikani`, `~/Library/Application Support/Cuikani` or `~/.config/Cuikani`.
fn config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|a| a.join("Cuikani").join("config.json"))
}

/// Settings saved before the app was renamed (it was called "Melodia").
fn old_config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|a| a.join("Melodia").join("config.json"))
}

fn load_config() -> Config {
    config_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .or_else(|| old_config_path().and_then(|p| std::fs::read_to_string(p).ok()))
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_config(c: &Config) {
    if let Some(p) = config_path() {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(s) = serde_json::to_string_pretty(c) {
            let _ = std::fs::write(p, s);
        }
    }
}

// ---------- downloads ----------
#[derive(Clone, PartialEq)]
enum State {
    Waiting,
    Starting,
    Downloading,
    Converting(String),
    Done,
    Failed(String),
}

#[derive(Clone)]
struct Job {
    id: u64,
    url: String,
    title: Option<String>,
    state: State,
    fraction: Option<f32>,
    speed: Option<f64>,
    eta: Option<u64>,
    files: Vec<PathBuf>,
    out_dir: PathBuf,
}

impl Job {
    fn new(id: u64, url: String, out_dir: PathBuf) -> Self {
        Self { id, url, title: None, state: State::Waiting, fraction: None, speed: None, eta: None, files: Vec::new(), out_dir }
    }
    fn running(&self) -> bool {
        matches!(self.state, State::Starting | State::Downloading | State::Converting(_))
    }
}

struct Engine {
    ytdlp: Option<PathBuf>,
    ffmpeg: Option<PathBuf>,
    deno: Option<PathBuf>,
    version: Arc<Mutex<Option<String>>>,
    updating: Arc<Mutex<Option<Result<String, String>>>>,
    update_busy: Arc<Mutex<bool>>,
}

impl Engine {
    fn detect(cfg: &Config, ctx: &egui::Context) -> Self {
        let tools = engine::find_tools(cfg.tools_dir.as_deref());
        let version = Arc::new(Mutex::new(None));
        if let Some(y) = tools.ytdlp.clone() {
            let v = version.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                *v.lock().unwrap() = engine::version(&y);
                ctx.request_repaint();
            });
        }
        Self {
            ytdlp: tools.ytdlp,
            ffmpeg: tools.ffmpeg,
            deno: tools.deno,
            version,
            updating: Arc::new(Mutex::new(None)),
            update_busy: Arc::new(Mutex::new(false)),
        }
    }
}

struct App {
    cfg: Config,
    url_input: String,
    input_error: Option<String>,
    jobs: Arc<Mutex<Vec<Job>>>,
    /// The song that finished downloading last, for «Abrir reproductor».
    last_song: Arc<Mutex<Option<PathBuf>>>,
    next_id: u64,
    engine: Engine,
    setup: setup::Shared,
    screenshot: Option<PathBuf>,
    frames: u64,
    shot_requested: bool,
    logo: egui::TextureHandle,
}

fn set_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let mut load = |key: &str, file: &str| -> bool {
        match std::fs::read(dir.join(file)) {
            Ok(bytes) => {
                fonts.font_data.insert(key.to_string(), Arc::new(egui::FontData::from_owned(bytes)));
                true
            }
            Err(_) => false,
        }
    };
    let has_ui = load("segoe", "segoeui.ttf");
    let has_bold = load("segoe-bold", "segoeuib.ttf");
    let has_sym = load("segoe-sym", "seguisym.ttf");
    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    if has_ui {
        prop.insert(0, "segoe".into());
    }
    if has_sym {
        prop.push("segoe-sym".into());
    }
    let mut bold = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if has_bold {
        bold.insert(0, "segoe-bold".into());
    }
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    ctx.set_fonts(fonts);
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

fn set_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        use egui::TextStyle::*;
        style.text_styles = [
            (Heading, FontId::new(24.0, FontFamily::Name("bold".into()))),
            (Body, FontId::proportional(15.0)),
            (Button, FontId::proportional(15.0)),
            (Small, FontId::proportional(12.5)),
            (Monospace, FontId::monospace(13.0)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(10.0, 10.0);
        style.spacing.button_padding = Vec2::new(14.0, 8.0);
        let v = &mut style.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.extreme_bg_color = Color32::from_rgb(0x10, 0x13, 0x1B);
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.hyperlink_color = ACCENT;
        let r = CornerRadius::same(10);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.noninteractive, &mut v.widgets.open] {
            w.corner_radius = r;
        }
        v.widgets.inactive.weak_bg_fill = CARD_HI;
        v.widgets.inactive.bg_fill = CARD_HI;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x2C, 0x32, 0x45);
        v.widgets.hovered.bg_fill = Color32::from_rgb(0x2C, 0x32, 0x45);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT2.gamma_multiply(0.7));
        v.widgets.active.weak_bg_fill = Color32::from_rgb(0x34, 0x3B, 0x52);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    });
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>) -> Self {
        set_fonts(&cc.egui_ctx);
        set_style(&cc.egui_ctx);
        let cfg = load_config();
        let engine = Engine::detect(&cfg, &cc.egui_ctx);
        let mut app = Self {
            cfg,
            url_input: String::new(),
            input_error: None,
            jobs: Arc::new(Mutex::new(Vec::new())),
            last_song: Arc::new(Mutex::new(None)),
            next_id: 1,
            engine,
            setup: Arc::new(Mutex::new(setup::Status::default())),
            screenshot,
            frames: 0,
            shot_requested: false,
            logo: logo_texture(&cc.egui_ctx),
        };
        if app.screenshot.is_some() {
            app.fill_sample();
        } else {
            app.start_setup(&cc.egui_ctx);
        }
        app
    }

    /// Downloads missing engines and updates yt-dlp in the background.
    fn start_setup(&mut self, ctx: &egui::Context) {
        let st = self.setup.clone();
        st.lock().unwrap().running = true;
        let preferred = self.cfg.tools_dir.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || setup::run(preferred, st, move || ctx.request_repaint()));
    }

    fn setup_running(&self) -> bool {
        self.setup.lock().unwrap().running
    }

    /// Sample rows shown in the --screenshot picture (nothing is downloaded).
    fn fill_sample(&mut self) {
        self.url_input = "https://www.youtube.com/watch?v=ejemplo".into();
        let dir = self.cfg.out_dir.clone();
        let mut j = Vec::new();
        let mut a = Job::new(1, "https://youtu.be/a".into(), dir.clone());
        a.title = Some("Canción de ejemplo — Artista Uno".into());
        a.state = State::Done;
        a.fraction = Some(1.0);
        a.files.push(dir.join("Canción de ejemplo — Artista Uno.mp3"));
        j.push(a);
        let mut b = Job::new(2, "https://youtu.be/b".into(), dir.clone());
        b.title = Some("Otra canción (video oficial)".into());
        b.state = State::Downloading;
        b.fraction = Some(0.62);
        b.speed = Some(3.4 * 1024.0 * 1024.0);
        b.eta = Some(8);
        j.push(b);
        let mut c = Job::new(3, "https://youtu.be/c".into(), dir.clone());
        c.title = Some("Tema en vivo — Sesión acústica".into());
        c.state = State::Converting("ExtractAudio".into());
        c.fraction = Some(1.0);
        j.push(c);
        let d = Job::new(4, "https://www.youtube.com/watch?v=d".into(), dir.clone());
        j.push(d);
        let mut e = Job::new(5, "https://youtu.be/e".into(), dir);
        e.title = Some("Video privado".into());
        e.state = State::Failed("El video no está disponible o es privado.".into());
        j.push(e);
        *self.jobs.lock().unwrap() = j;
        self.next_id = 6;
    }

    fn add_links(&mut self) {
        let text = self.url_input.trim().to_string();
        if text.is_empty() {
            self.input_error = Some("Pega primero un enlace de YouTube.".into());
            return;
        }
        let links: Vec<String> = text
            .split(|c: char| c.is_whitespace() || c == ',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        let bad: Vec<&String> = links.iter().filter(|l| !looks_like_link(l)).collect();
        if !bad.is_empty() {
            self.input_error = Some(format!("Esto no parece un enlace: {}", bad[0]));
            return;
        }
        // While the engine is being prepared, links wait in the list.
        if self.engine.ytdlp.is_none() && !self.setup_running() {
            self.input_error = Some("No se encontró yt-dlp. Usa «Buscar motor…» abajo.".into());
            return;
        }
        let _ = std::fs::create_dir_all(&self.cfg.out_dir);
        let mut jobs = self.jobs.lock().unwrap();
        for l in links {
            jobs.insert(0, Job::new(self.next_id, l, self.cfg.out_dir.clone()));
            self.next_id += 1;
        }
        drop(jobs);
        self.url_input.clear();
        self.input_error = None;
    }

    /// Starts waiting downloads while fewer than MAX_PARALLEL run.
    fn pump(&mut self, ctx: &egui::Context) {
        if self.screenshot.is_some() || self.setup_running() {
            return;
        }
        let Some(ytdlp) = self.engine.ytdlp.clone() else { return };
        let mut jobs = self.jobs.lock().unwrap();
        let running = jobs.iter().filter(|j| j.running()).count();
        let free = MAX_PARALLEL.saturating_sub(running);
        // oldest first: the list is newest-first
        let to_start: Vec<u64> = jobs.iter().rev().filter(|j| j.state == State::Waiting).take(free).map(|j| j.id).collect();
        for id in to_start {
            let Some(job) = jobs.iter_mut().find(|j| j.id == id) else { continue };
            job.state = State::Starting;
            let url = job.url.clone();
            let out_dir = job.out_dir.clone();
            let ffmpeg = self.engine.ffmpeg.clone();
            let deno = self.engine.deno.clone();
            let embed = self.cfg.embed_meta;
            let playlist = self.cfg.whole_playlist;
            let ytdlp = ytdlp.clone();
            let shared = self.jobs.clone();
            let last_song = self.last_song.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let req = engine::Request {
                    ytdlp: &ytdlp,
                    ffmpeg: ffmpeg.as_deref(),
                    deno: deno.as_deref(),
                    url: &url,
                    out_dir: &out_dir,
                    embed_meta: embed,
                    whole_playlist: playlist,
                };
                let edit = |f: &mut dyn FnMut(&mut Job)| {
                    if let Some(j) = shared.lock().unwrap().iter_mut().find(|j| j.id == id) {
                        f(j);
                    }
                    ctx.request_repaint();
                };
                let result = engine::run(&req, |u| {
                    edit(&mut |j: &mut Job| match &u {
                        engine::Update::Title(t) => {
                            j.title = Some(t.clone());
                            j.state = State::Downloading;
                            j.fraction = None;
                        }
                        engine::Update::Progress { fraction, speed, eta } => {
                            // yt-dlp prints no line while ffmpeg converts, so a finished
                            // download means the MP3 conversion has started.
                            j.state = if fraction.is_some_and(|f| f >= 0.999) {
                                State::Converting("ExtractAudio".into())
                            } else {
                                State::Downloading
                            };
                            j.fraction = *fraction;
                            j.speed = *speed;
                            j.eta = *eta;
                        }
                        engine::Update::Converting(pp) => j.state = State::Converting(pp.clone()),
                        engine::Update::File(p) => j.files.push(p.clone()),
                        engine::Update::Log(_) => {}
                    })
                });
                edit(&mut |j: &mut Job| {
                    j.state = match &result {
                        Ok(()) => State::Done,
                        Err(e) => State::Failed(e.clone()),
                    };
                    if result.is_ok() {
                        j.fraction = Some(1.0);
                        if let Some(f) = j.files.last() {
                            *last_song.lock().unwrap() = Some(f.clone());
                        }
                    }
                });
            });
        }
    }

    /// Opens the system's music player with the last song downloaded, or with the
    /// newest MP3 of the music folder when nothing was downloaded in this run.
    fn open_player(&mut self) {
        let last = self.last_song.lock().unwrap().clone().filter(|f| f.is_file());
        self.input_error = match last.or_else(|| newest_song(&self.cfg.out_dir)) {
            Some(song) if open_with_default_app(&song) => None,
            Some(_) => Some("No se pudo abrir el reproductor de música.".into()),
            None => Some("Aún no hay canciones en la carpeta de música: descarga una primero.".into()),
        };
    }

    fn header(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add(egui::Image::new((self.logo.id(), Vec2::splat(46.0))));
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new("Cuikani").font(bold(24.0)).color(TEXT));
                ui.label(RichText::new("Descarga la música de YouTube en MP3, en la mejor calidad.").color(MUTED));
            });
        });
    }

    fn input_card(&mut self, ui: &mut egui::Ui) {
        Frame::NONE
            .fill(CARD)
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(16)
            .inner_margin(Margin::same(18))
            .show(ui, |ui| {
                ui.label(RichText::new("ENLACE DE YOUTUBE").size(12.0).color(MUTED).strong());
                let mut go = false;
                ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 46.0), Layout::right_to_left(Align::Center), |ui| {
                    let dl = egui::Button::new(RichText::new("⬇  Descargar MP3").font(bold(15.5)).color(Color32::WHITE))
                        .fill(ACCENT)
                        .stroke(Stroke::NONE)
                        .corner_radius(12)
                        .min_size(Vec2::new(170.0, 44.0));
                    if ui.add(dl).on_hover_text("Descarga el audio y lo convierte a MP3 (Enter)").clicked() {
                        go = true;
                    }
                    let paste = egui::Button::new("📋  Pegar").corner_radius(12).min_size(Vec2::new(96.0, 44.0));
                    if ui.add(paste).on_hover_text("Pega el enlace copiado").clicked() {
                        if let Ok(mut cb) = arboard::Clipboard::new() {
                            if let Ok(t) = cb.get_text() {
                                self.url_input = t.trim().to_string();
                                self.input_error = None;
                            }
                        }
                    }
                    let edit = egui::TextEdit::singleline(&mut self.url_input)
                        .hint_text(RichText::new("https://www.youtube.com/watch?v=…").color(MUTED.gamma_multiply(0.7)))
                        .font(FontId::proportional(16.0))
                        .margin(Margin::symmetric(12, 11))
                        .desired_width(ui.available_width());
                    let r = ui.add(edit);
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        go = true;
                    }
                    if r.changed() {
                        self.input_error = None;
                    }
                });
                if go {
                    self.add_links();
                }
                if let Some(e) = &self.input_error {
                    ui.label(RichText::new(format!("⚠  {e}")).color(BAD));
                }
                ui.add_space(2.0);
                // The player button first (right-aligned, under «Descargar MP3») so it
                // keeps its room; the options fill what is left and wrap there.
                let mut play = false;
                ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 58.0), Layout::right_to_left(Align::Center), |ui| {
                    let player = egui::Button::new(RichText::new("▶  Abrir reproductor").color(Color32::WHITE))
                        .fill(PLAYER)
                        .stroke(Stroke::NONE)
                        .corner_radius(12)
                        .min_size(Vec2::new(170.0, 40.0));
                    if ui.add(player).on_hover_text("Abre tu reproductor de música con la última canción descargada").clicked() {
                        play = true;
                    }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            pill(ui, "🎵  MP3 · mejor calidad (VBR 0)", ACCENT2);
                            ui.add_space(6.0);
                            ui.label(RichText::new("Guardar en").color(MUTED));
                            let shown = shorten(&self.cfg.out_dir.display().to_string(), 46);
                            ui.label(RichText::new(format!("📁 {shown}")).color(TEXT))
                                .on_hover_text(self.cfg.out_dir.display().to_string());
                            if ui.small_button("Cambiar…").clicked() {
                                if let Some(d) = rfd::FileDialog::new().set_directory(&self.cfg.out_dir).pick_folder() {
                                    self.cfg.out_dir = d;
                                    save_config(&self.cfg);
                                }
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui.checkbox(&mut self.cfg.embed_meta, "Agregar portada y datos de la canción").changed() {
                                save_config(&self.cfg);
                            }
                            ui.add_space(12.0);
                            if ui
                                .checkbox(&mut self.cfg.whole_playlist, "Si el enlace es una lista, bajarla completa")
                                .changed()
                            {
                                save_config(&self.cfg);
                            }
                        });
                    });
                });
                if play {
                    self.open_player();
                }
            });
    }

    fn queue(&mut self, ui: &mut egui::Ui) {
        let jobs = self.jobs.lock().unwrap().clone();
        let active = jobs.iter().filter(|j| j.running() || j.state == State::Waiting).count();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Descargas").font(bold(18.0)));
            if !jobs.is_empty() {
                let txt = if active > 0 { format!("{} en curso · {} en total", active, jobs.len()) } else { format!("{} en total", jobs.len()) };
                ui.label(RichText::new(txt).color(MUTED));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let finished = jobs.iter().any(|j| matches!(j.state, State::Done | State::Failed(_)));
                if ui.add_enabled(finished, egui::Button::new("Limpiar terminadas").small()).clicked() {
                    self.jobs.lock().unwrap().retain(|j| !matches!(j.state, State::Done | State::Failed(_)));
                }
            });
        });

        if jobs.is_empty() {
            Frame::NONE
                .fill(PANEL)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(16)
                .inner_margin(Margin::same(28))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("♪").size(40.0).color(ACCENT2.gamma_multiply(0.8)));
                        ui.label(RichText::new("Aún no hay descargas").font(bold(16.0)));
                        ui.label(RichText::new("Copia el enlace de un video de YouTube, pulsa «Pegar» y luego «Descargar MP3».").color(MUTED));
                    });
                });
            return;
        }

        let mut remove: Option<u64> = None;
        let mut retry: Option<u64> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for job in &jobs {
                job_card(ui, job, &mut remove, &mut retry);
                ui.add_space(2.0);
            }
        });
        let mut list = self.jobs.lock().unwrap();
        if let Some(id) = remove {
            list.retain(|j| j.id != id);
        }
        if let Some(id) = retry {
            if let Some(j) = list.iter_mut().find(|j| j.id == id) {
                j.state = State::Waiting;
                j.fraction = None;
                j.files.clear();
            }
        }
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        let setup = self.setup.lock().unwrap().clone();
        ui.horizontal(|ui| {
            if setup.running {
                ui.add(egui::Spinner::new().size(12.0).color(ACCENT2));
                let text = match setup.fraction {
                    Some(f) => format!("{} {:.0}%", setup.message, f * 100.0),
                    None => setup.message.clone(),
                };
                ui.label(RichText::new(text).color(MUTED).size(13.0));
                if let Some(f) = setup.fraction {
                    ui.add(egui::ProgressBar::new(f).desired_width(120.0).desired_height(6.0).fill(ACCENT2));
                }
                return;
            }
            let (dot, text) = match (&self.engine.ytdlp, &self.engine.ffmpeg) {
                (Some(_), Some(_)) => {
                    let v = self.engine.version.lock().unwrap().clone().unwrap_or_else(|| "…".into());
                    (OK, format!("Motor yt-dlp {v} · ffmpeg listo"))
                }
                (Some(_), None) => (WARN, format!("yt-dlp listo · falta ffmpeg (necesario para MP3){FFMPEG_HINT}")),
                (None, _) => (BAD, "No se encontró yt-dlp".to_string()),
            };
            let tip = format!(
                "yt-dlp: {}\nffmpeg: {}\ndeno: {}",
                self.engine.ytdlp.as_ref().map(|p| p.display().to_string()).unwrap_or("—".into()),
                self.engine.ffmpeg.as_ref().map(|p| p.display().to_string()).unwrap_or("—".into()),
                self.engine.deno.as_ref().map(|p| p.display().to_string()).unwrap_or("—".into())
            );
            let note = self.engine.updating.lock().unwrap().clone().or(setup.note);

            // Buttons first (right-aligned) so they always keep their room;
            // the status text then fills what is left and gets truncated.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("📂 Abrir carpeta de música").clicked() {
                    open_folder(&self.cfg.out_dir);
                }
                if ui.small_button("Buscar motor…").on_hover_text("Elige la carpeta donde están yt-dlp.exe y ffmpeg.exe").clicked() {
                    if let Some(d) = rfd::FileDialog::new().pick_folder() {
                        self.cfg.tools_dir = Some(d);
                        save_config(&self.cfg);
                        self.engine = Engine::detect(&self.cfg, ui.ctx());
                    }
                }
                let busy = *self.engine.update_busy.lock().unwrap();
                let label = if busy { "Actualizando…" } else { "⟳ Actualizar motor" };
                if ui
                    .add_enabled(!busy && self.engine.ytdlp.is_some(), egui::Button::new(label).small())
                    .on_hover_text("YouTube cambia a menudo: actualizar yt-dlp lo mantiene funcionando")
                    .clicked()
                {
                    let y = self.engine.ytdlp.clone().unwrap();
                    let out = self.engine.updating.clone();
                    let flag = self.engine.update_busy.clone();
                    let ver = self.engine.version.clone();
                    let ctx = ui.ctx().clone();
                    *flag.lock().unwrap() = true;
                    std::thread::spawn(move || {
                        let r = engine::self_update(&y);
                        *out.lock().unwrap() = Some(r);
                        *ver.lock().unwrap() = engine::version(&y);
                        *flag.lock().unwrap() = false;
                        ctx.request_repaint();
                    });
                }

                ui.add_space(8.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.5, dot);
                    ui.add(egui::Label::new(RichText::new(text).color(MUTED).size(13.0)).truncate())
                        .on_hover_text(tip);
                    if let Some(res) = note {
                        let (m, c) = match res {
                            Ok(m) => (m, OK),
                            Err(m) => (m, BAD),
                        };
                        ui.add(egui::Label::new(RichText::new(format!("· {m}")).color(c).size(13.0)).truncate());
                    }
                });
            });
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Engines just got ready: look for them again (new paths, new version).
        let finished = std::mem::take(&mut self.setup.lock().unwrap().finished);
        if finished {
            self.engine = Engine::detect(&self.cfg, &ctx);
        }
        self.pump(&ctx);

        egui::Panel::bottom("footer")
            .frame(Frame::NONE.fill(PANEL).inner_margin(Margin::symmetric(20, 10)).stroke(Stroke::new(1.0, BORDER)))
            .show(ui, |ui| self.footer(ui));

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(BG).inner_margin(Margin::symmetric(28, 22)))
            .show(ui, |ui| {
                self.header(ui);
                ui.add_space(6.0);
                self.input_card(ui);
                ui.add_space(8.0);
                self.queue(ui);
            });

        if self.jobs.lock().unwrap().iter().any(|j| j.running()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }

        if let Some(path) = self.screenshot.clone() {
            self.frames += 1;
            if self.frames >= SCREENSHOT_FRAMES && !self.shot_requested {
                self.shot_requested = true;
                ctx.request_screenshot(move |img| {
                    let [w, h] = img.resolution();
                    let mut rgba = Vec::with_capacity(w * h * 4);
                    for p in img.pixels() {
                        rgba.extend_from_slice(&p.to_srgba_unmultiplied());
                    }
                    if let Some(d) = path.parent() {
                        let _ = std::fs::create_dir_all(d);
                    }
                    let code = match image::save_buffer(&path, &rgba, w as u32, h as u32, image::ExtendedColorType::Rgba8) {
                        Ok(()) => 0,
                        Err(e) => {
                            eprintln!("could not save screenshot: {e}");
                            1
                        }
                    };
                    std::process::exit(code);
                });
            }
            ctx.request_repaint();
        }
    }
}

fn job_card(ui: &mut egui::Ui, job: &Job, remove: &mut Option<u64>, retry: &mut Option<u64>) {
    let border = match job.state {
        State::Failed(_) => BAD.gamma_multiply(0.45),
        State::Done => OK.gamma_multiply(0.35),
        _ => BORDER,
    };
    Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(14)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), egui::Sense::hover());
                let (a, b) = cover_colors(job.id);
                gradient_rect(ui.painter(), rect, a, b, CARD);
                draw_note(ui.painter(), rect, Color32::from_white_alpha(230));

                ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 52.0), Layout::right_to_left(Align::Center), |ui| {
                    if !job.running() && ui.small_button("✕").on_hover_text("Quitar de la lista").clicked() {
                        *remove = Some(job.id);
                    }
                    match &job.state {
                        State::Done => {
                            if ui.button("📂 Mostrar").on_hover_text("Abrir la carpeta con la canción").clicked() {
                                match job.files.last() {
                                    Some(f) => select_file(f),
                                    None => open_folder(&job.out_dir),
                                }
                            }
                        }
                        State::Failed(_) => {
                            if ui.button("⟳ Reintentar").clicked() {
                                *retry = Some(job.id);
                            }
                        }
                        _ => {}
                    }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let title = job.title.clone().unwrap_or_else(|| job.url.clone());
                        ui.add(egui::Label::new(RichText::new(title).font(bold(15.5)).color(TEXT)).truncate());
                        let (status, color) = status_text(job);
                        ui.add(egui::Label::new(RichText::new(status).size(13.0).color(color)).truncate());
                        let bar_color = match job.state {
                            State::Done => OK,
                            State::Failed(_) => BAD,
                            State::Converting(_) => ACCENT2,
                            _ => ACCENT,
                        };
                        let frac = match job.state {
                            State::Done => 1.0,
                            State::Failed(_) => job.fraction.unwrap_or(0.0),
                            _ => job.fraction.unwrap_or(0.0),
                        };
                        let indeterminate = matches!(job.state, State::Starting | State::Converting(_))
                            || (job.state == State::Downloading && job.fraction.is_none());
                        thin_bar(ui, frac, bar_color, indeterminate);
                    });
                });
            });
        });
}

fn status_text(job: &Job) -> (String, Color32) {
    match &job.state {
        State::Waiting => ("En espera…".into(), MUTED),
        State::Starting => ("Buscando el mejor audio…".into(), MUTED),
        State::Downloading => {
            let mut s = String::from("Descargando");
            if let Some(f) = job.fraction {
                s += &format!(" · {:.0}%", f * 100.0);
            }
            if let Some(sp) = job.speed {
                s += &format!(" · {}", human_speed(sp));
            }
            if let Some(e) = job.eta {
                s += &format!(" · quedan {}", human_eta(e));
            }
            (s, TEXT.gamma_multiply(0.85))
        }
        State::Converting(pp) => {
            let s = match pp.as_str() {
                "EmbedThumbnail" | "FFmpegThumbnailsConvertor" | "ThumbnailsConvertor" => "Agregando la portada…",
                "FFmpegMetadata" | "Metadata" => "Guardando título y artista…",
                _ => "Convirtiendo a MP3 de alta calidad…",
            };
            (s.into(), ACCENT2.gamma_multiply(1.2))
        }
        State::Done => {
            let name = match job.files.len() {
                0 => String::new(),
                1 => format!(" · {}", job.files[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                n => format!(" · {n} canciones"),
            };
            (format!("✔ Listo{name}"), OK)
        }
        State::Failed(e) => (format!("✖ {e}"), BAD),
    }
}

fn thin_bar(ui: &mut egui::Ui, frac: f32, color: Color32, indeterminate: bool) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, Color32::from_rgb(0x2A, 0x2F, 0x3F));
    if indeterminate {
        let t = ui.input(|i| i.time) as f32;
        let seg = rect.width() * 0.28;
        let x = rect.left() + ((t * 0.7).fract() * (rect.width() + seg)) - seg;
        let r = egui::Rect::from_min_max(
            egui::pos2(x.max(rect.left()), rect.top()),
            egui::pos2((x + seg).min(rect.right()), rect.bottom()),
        );
        if r.width() > 0.0 {
            p.rect_filled(r, 3.0, color);
        }
        ui.ctx().request_repaint();
    } else if frac > 0.0 {
        let mut r = rect;
        r.set_width(rect.width() * frac.clamp(0.0, 1.0));
        p.rect_filled(r, 3.0, color);
    }
}

fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    Frame::NONE
        .fill(color.gamma_multiply(0.18))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.5)))
        .corner_radius(20)
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(13.0).color(TEXT));
        });
}

/// A rectangle with a diagonal two-colour gradient.
fn gradient_rect(p: &egui::Painter, rect: egui::Rect, a: Color32, b: Color32, bg: Color32) {
    let mid = lerp_color(a, b, 0.5);
    let mut mesh = egui::Mesh::default();
    let i = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), a);
    mesh.colored_vertex(rect.right_top(), mid);
    mesh.colored_vertex(rect.right_bottom(), b);
    mesh.colored_vertex(rect.left_bottom(), mid);
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
    p.add(mesh);
    // soften the corners with the background colour
    p.rect_stroke(rect.expand(1.0), 12.0, Stroke::new(3.0, bg), egui::StrokeKind::Outside);
}

/// A simple eighth note drawn with shapes.
fn draw_note(p: &egui::Painter, rect: egui::Rect, color: Color32) {
    let s = rect.width();
    let c = rect.center();
    let head = egui::pos2(c.x - s * 0.08, c.y + s * 0.16);
    p.circle_filled(head, s * 0.11, color);
    let stem_x = head.x + s * 0.095;
    p.line_segment([egui::pos2(stem_x, head.y), egui::pos2(stem_x, c.y - s * 0.24)], Stroke::new(s * 0.055, color));
    p.line_segment(
        [egui::pos2(stem_x, c.y - s * 0.24), egui::pos2(stem_x + s * 0.17, c.y - s * 0.1)],
        Stroke::new(s * 0.055, color),
    );
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

fn cover_colors(id: u64) -> (Color32, Color32) {
    const PAIRS: [(Color32, Color32); 5] = [
        (Color32::from_rgb(0xFF, 0x3D, 0x6E), Color32::from_rgb(0x8B, 0x5C, 0xF6)),
        (Color32::from_rgb(0x06, 0xB6, 0xD4), Color32::from_rgb(0x63, 0x66, 0xF1)),
        (Color32::from_rgb(0xF5, 0x9E, 0x0B), Color32::from_rgb(0xEF, 0x44, 0x44)),
        (Color32::from_rgb(0x10, 0xB9, 0x81), Color32::from_rgb(0x06, 0xB6, 0xD4)),
        (Color32::from_rgb(0xA8, 0x55, 0xF7), Color32::from_rgb(0xEC, 0x48, 0x99)),
    ];
    PAIRS[(id as usize) % PAIRS.len()]
}

fn human_speed(bps: f64) -> String {
    if bps >= 1024.0 * 1024.0 {
        format!("{:.1} MB/s", bps / 1024.0 / 1024.0)
    } else {
        format!("{:.0} KB/s", bps / 1024.0)
    }
}

fn human_eta(s: u64) -> String {
    if s >= 60 { format!("{} min {} s", s / 60, s % 60) } else { format!("{s} s") }
}

fn shorten(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        s.to_string()
    } else {
        let tail: String = s.chars().skip(n - (max - 1)).collect();
        format!("…{tail}")
    }
}

fn looks_like_link(s: &str) -> bool {
    let l = s.to_lowercase();
    l.starts_with("http://") || l.starts_with("https://") || l.starts_with("www.") || l.starts_with("youtu.be/") || l.starts_with("youtube.com/") || l.starts_with("music.youtube.com/")
}

/// The program that opens a folder, or a file with its default app, on this platform.
const FILE_BROWSER: &str = if cfg!(windows) {
    "explorer"
} else if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

fn open_folder(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::process::Command::new(FILE_BROWSER).arg(dir).spawn();
}

/// What Explorer is told to show `f` selected, to be passed as-is (`raw_arg`).
/// Only the path goes in quotes: with the whole argument quoted, which is what
/// `Command::arg` does for a path with spaces, Explorer opens Documents instead.
#[cfg(any(windows, test))]
fn explorer_select_arg(f: &Path) -> std::ffi::OsString {
    let mut a = std::ffi::OsString::from("/select,\"");
    a.push(f);
    a.push("\"");
    a
}

/// Shows the file selected in its folder (only the folder on Linux).
fn select_file(f: &Path) {
    if !f.exists() {
        if let Some(d) = f.parent() {
            open_folder(d);
        }
        return;
    }
    let mut cmd = std::process::Command::new(FILE_BROWSER);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.raw_arg(explorer_select_arg(f));
    }
    #[cfg(target_os = "macos")]
    cmd.arg("-R").arg(f);
    #[cfg(not(any(windows, target_os = "macos")))]
    cmd.arg(f.parent().unwrap_or(f));
    let _ = cmd.spawn();
}

/// The MP3 of `dir` that was written last (subfolders are not searched).
fn newest_song(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mp3")))
        .filter_map(|p| {
            let m = std::fs::metadata(&p).ok().filter(|m| m.is_file())?;
            Some((m.modified().ok()?, p))
        })
        .max_by_key(|(written, _)| *written)
        .map(|(_, p)| p)
}

/// What Explorer is told to open `f`, to be passed as-is (`raw_arg`). Explorer
/// separates its options with commas, so the path always goes in quotes
/// (`Command::arg` only adds them to a path with spaces).
#[cfg(any(windows, test))]
fn explorer_open_arg(f: &Path) -> std::ffi::OsString {
    let mut a = std::ffi::OsString::from("\"");
    a.push(f);
    a.push("\"");
    a
}

/// Opens `f` with the app the system uses for it: for a song, the music player.
/// Returns whether the system's opener could be started.
fn open_with_default_app(f: &Path) -> bool {
    let mut cmd = std::process::Command::new(FILE_BROWSER);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.raw_arg(explorer_open_arg(f));
    }
    #[cfg(not(windows))]
    cmd.arg(f);
    cmd.spawn().is_ok()
}

/// App logo (generated from branding/Cuikani-logo.png), 256×256 RGBA.
const LOGO_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

fn logo_rgba() -> image::RgbaImage {
    image::load_from_memory_with_format(LOGO_PNG, image::ImageFormat::Png)
        .expect("embedded logo is a valid PNG")
        .to_rgba8()
}

fn app_icon() -> egui::IconData {
    let img = logo_rgba();
    let (width, height) = img.dimensions();
    egui::IconData { rgba: img.into_raw(), width, height }
}

fn logo_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let img = logo_rgba();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    ctx.load_texture("cuikani-logo", color, egui::TextureOptions::LINEAR)
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let screenshot = args.iter().position(|a| a == "--screenshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Cuikani — Descargador de música MP3")
            .with_inner_size([900.0, 660.0])
            .with_min_inner_size([640.0, 480.0])
            .with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native("Cuikani", options, Box::new(move |cc| Ok(Box::new(App::new(cc, screenshot)))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Explorer opens Documents instead of the song's folder when the whole
    /// `/select,…` argument is in quotes; only the path may be quoted.
    #[test]
    fn explorer_gets_only_the_path_in_quotes() {
        let a = explorer_select_arg(Path::new(r"D:\Youtube Music\BAD TIMES (Long Version).mp3"));
        assert_eq!(a, std::ffi::OsString::from(r#"/select,"D:\Youtube Music\BAD TIMES (Long Version).mp3""#));
    }

    /// A song's name can have commas and no spaces: it still goes in quotes.
    #[test]
    fn explorer_opens_a_song_with_its_path_in_quotes() {
        let a = explorer_open_arg(Path::new(r"D:\Musica\Hola,Mundo.mp3"));
        assert_eq!(a, std::ffi::OsString::from(r#""D:\Musica\Hola,Mundo.mp3""#));
    }

    #[test]
    fn newest_song_is_the_mp3_written_last() {
        let dir = std::env::temp_dir().join(format!("cuikani-songs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // A folder is never a song, whatever its name and however new it is.
        std::fs::create_dir_all(dir.join("carpeta.mp3")).unwrap();
        assert_eq!(newest_song(&dir), None);

        let day = std::time::Duration::from_secs(86_400);
        let now = std::time::SystemTime::now();
        for (name, days_old) in [("vieja.mp3", 3), ("nueva.MP3", 2), ("notas.txt", 1)] {
            let p = dir.join(name);
            std::fs::write(&p, b"x").unwrap();
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(now - day * days_old).unwrap();
        }
        assert_eq!(newest_song(&dir), Some(dir.join("nueva.MP3")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
