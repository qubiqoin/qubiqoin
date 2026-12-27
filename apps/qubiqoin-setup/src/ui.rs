// Derived from Genoryn Krypton (apps/krypton-setup/src/main.rs, the eframe window); see NOTICE.

//! The setup window: upstream's simple eframe window in the QUBIQOIN palette,
//! dark by default.

use crate::install::{self, Options, PRODUCT_NAME, Progress, System};
use crate::theme::Palette;
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Shape, Stroke, Vec2, pos2, vec2,
};
use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

const W: f32 = 960.0;
const H: f32 = 600.0;

/// What the window is started with.
pub struct Config {
    pub uninstall: bool,
    pub dir: PathBuf,
    pub palette: Palette,
    /// The embedded payload; empty in a developer build.
    pub payload: &'static [u8],
    /// The embedded `.ico`, written next to the programs; may be empty.
    pub icon_file: &'static [u8],
    /// The embedded icon picture for the window; may be empty.
    pub icon_png: &'static [u8],
    /// Creates the system interface on the worker thread.
    pub system: fn() -> Box<dyn System>,
    /// Folders the window does not install into (`install::system_folders`).
    pub system_folders: Vec<install::SystemFolder>,
    /// Where Windows says the wallet is installed already, if anywhere.
    pub registered: Option<PathBuf>,
}

/// The result of the folder picker, once it is closed: `Some(None)` when
/// the person cancelled.
type Picked = Arc<Mutex<Option<Option<PathBuf>>>>;

#[derive(PartialEq, Clone, Copy)]
enum Screen {
    Welcome,
    Working,
    Done,
    Failed,
    /// A developer build without payload: say so, offer nothing else.
    NoPayload,
}

struct App {
    config: Config,
    screen: Screen,
    opts: Options,
    path_text: String,
    launch: bool,
    progress: Arc<Progress>,
    result: Arc<Mutex<Option<Result<(), String>>>>,
    shown: f32,
    done_at: f64,
    logo: Option<egui::TextureHandle>,
    error: String,
    /// The wallet data folder, never a program folder.
    data_dir: Option<PathBuf>,
    /// The last check of the folder in the field, and the text it checked.
    choice: Option<Result<install::Choice, String>>,
    checked: String,
    edited_at: f64,
    /// The folder picker while it is open.
    picking: Option<Picked>,
}

/// Decodes a PNG to RGBA. `None` for anything that is not a usable picture,
/// including the empty placeholder of a build without the design assets.
pub fn decode_png(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    if bytes.is_empty() {
        return None;
    }
    let mut dec = png::Decoder::new(bytes);
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .chunks(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf
            .chunks(2)
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        _ => return None,
    };
    (rgba.len() == info.width as usize * info.height as usize * 4).then_some((
        rgba,
        info.width,
        info.height,
    ))
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn faded(c: [u8; 3], a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn st(w: f32, c: Color32) -> Stroke {
    Stroke::new(w, c)
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

impl App {
    fn new(cc: &eframe::CreationContext, config: Config) -> Self {
        let pal = config.palette;
        let logo = decode_png(config.icon_png).map(|(rgba, w, h)| {
            cc.egui_ctx.load_texture(
                "icon",
                egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba),
                egui::TextureOptions::LINEAR,
            )
        });
        let mut visuals = if pal.is_dark() {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = rgb(pal.bg_app);
        visuals.extreme_bg_color = rgb(pal.bg_field);
        visuals.override_text_color = Some(rgb(pal.text_primary));
        visuals.selection.bg_fill = faded(pal.accent, 0.30);
        visuals.selection.stroke = st(1.0, rgb(pal.accent));
        cc.egui_ctx.set_visuals(visuals);
        let no_payload = config.payload.is_empty() && !config.uninstall;
        Self {
            screen: if no_payload {
                Screen::NoPayload
            } else {
                Screen::Welcome
            },
            path_text: config.dir.display().to_string(),
            opts: Options {
                dir: config.dir.clone(),
                desktop: true,
                start_menu: true,
            },
            launch: true,
            progress: Arc::new(Progress::default()),
            result: Arc::new(Mutex::new(None)),
            shown: 0.0,
            done_at: 0.0,
            logo,
            error: String::new(),
            data_dir: (config.system)().data_dir(),
            choice: None,
            checked: String::new(),
            edited_at: 0.0,
            picking: None,
            config,
        }
    }

    /// Checks the folder in the field and keeps the answer for the window.
    /// `try_write` only when the person acts (Install, a folder picked): it
    /// creates and removes a small file.
    fn check_folder(&mut self, try_write: bool) -> Option<install::Choice> {
        let chosen = PathBuf::from(self.path_text.trim());
        let result = install::check_choice(
            &chosen,
            self.data_dir.as_deref(),
            &self.config.system_folders,
            try_write,
        );
        self.checked = self.path_text.clone();
        let accepted = result.as_ref().ok().cloned();
        self.choice = Some(result);
        accepted
    }

    /// What the window says under the folder, and whether it is a refusal.
    fn folder_note(&self) -> Option<(String, bool)> {
        let note = match self.choice.as_ref()? {
            Err(why) => return Some((why.clone(), true)),
            Ok(c) if c.existing => format!(
                "{PRODUCT_NAME} is installed here: it is updated in place. Your wallets are \
                 not in this folder and stay as they are."
            ),
            Ok(c) if c.dir != Path::new(self.path_text.trim()) => format!(
                "That folder holds other files, so the programs go into a new folder inside \
                 it: {}",
                c.dir.display()
            ),
            Ok(_) => {
                "The programs go into this folder; only your account can change them.".to_string()
            }
        };
        let elsewhere = self.config.registered.as_ref().filter(|r| {
            install::is_ours(r)
                && self
                    .choice
                    .as_ref()
                    .and_then(|c| c.as_ref().ok())
                    .is_some_and(|c| !c.dir.as_os_str().eq_ignore_ascii_case(r.as_os_str()))
        });
        Some(match elsewhere {
            Some(r) => (
                format!(
                    "{note} {PRODUCT_NAME} is also installed in {}; that copy stays, and \
                     Windows will list the new one.",
                    r.display()
                ),
                false,
            ),
            None => (note, false),
        })
    }

    /// Opens Windows' folder picker on a thread of its own.
    #[cfg(windows)]
    fn browse(&mut self) {
        if self.picking.is_some() {
            return;
        }
        let owner = crate::windows::active_window();
        let start = PathBuf::from(self.path_text.trim());
        let slot: Picked = Arc::new(Mutex::new(None));
        let done = slot.clone();
        std::thread::spawn(move || {
            let picked = crate::windows::pick_folder(owner, &start);
            *done.lock().unwrap_or_else(|e| e.into_inner()) = Some(picked);
        });
        self.picking = Some(slot);
    }

    /// Takes the folder the picker returned, if it has been closed.
    fn take_picked(&mut self) {
        let Some(slot) = &self.picking else {
            return;
        };
        let Some(picked) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        self.picking = None;
        if let Some(dir) = picked {
            self.path_text = dir.display().to_string();
            self.check_folder(true);
        }
    }

    fn start(&mut self) {
        self.opts.dir = PathBuf::from(self.path_text.trim());
        if !self.config.uninstall {
            let Some(choice) = self.check_folder(true) else {
                return;
            };
            self.opts.dir = choice.dir;
            self.path_text = self.opts.dir.display().to_string();
        }
        self.screen = Screen::Working;
        let (opts, p, res) = (
            self.opts.clone(),
            self.progress.clone(),
            self.result.clone(),
        );
        let (uninstall, payload, icon, system) = (
            self.config.uninstall,
            self.config.payload,
            self.config.icon_file,
            self.config.system,
        );
        std::thread::spawn(move || {
            let sys = system();
            let r = if uninstall {
                install::uninstall(&opts.dir, payload, sys.as_ref(), &p)
            } else {
                install::install(&opts, payload, icon, sys.as_ref(), &p)
            };
            *res.lock().unwrap_or_else(|e| e.into_inner()) = Some(r.map_err(|e| format!("{e:#}")));
        });
    }
}

fn button(ui: &mut egui::Ui, pal: &Palette, rect: Rect, label: &str, primary: bool) -> bool {
    let r = ui.allocate_rect(rect, Sense::click());
    let hover = r.hovered();
    let p = ui.painter();
    if primary {
        if hover {
            p.rect_stroke(
                rect.expand(3.0),
                Rounding::same(11.0),
                st(2.0, faded(pal.accent, 0.30)),
            );
        }
        p.rect_filled(
            rect,
            Rounding::same(8.0),
            rgb(if hover {
                pal.btn_primary_bg_hover
            } else {
                pal.btn_primary_bg
            }),
        );
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(16.0),
            rgb(pal.btn_primary_text),
        );
    } else {
        p.rect_filled(
            rect,
            Rounding::same(8.0),
            rgb(if hover { pal.bg_disabled } else { pal.bg_card }),
        );
        p.rect_stroke(rect, Rounding::same(8.0), st(1.0, rgb(pal.line_strong)));
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(15.0),
            rgb(pal.text_primary),
        );
    }
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    r.clicked()
}

fn checkbox(ui: &mut egui::Ui, pal: &Palette, pos: Pos2, label: &str, on: &mut bool) {
    let rect = Rect::from_min_size(pos, vec2(320.0, 26.0));
    let r = ui.allocate_rect(rect, Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    let p = ui.painter();
    let b = Rect::from_min_size(pos + vec2(0.0, 3.0), vec2(20.0, 20.0));
    p.rect_filled(
        b,
        Rounding::same(6.0),
        rgb(if *on { pal.accent } else { pal.bg_field }),
    );
    p.rect_stroke(
        b,
        Rounding::same(6.0),
        st(
            1.0,
            rgb(if *on || r.hovered() {
                pal.accent
            } else {
                pal.line_strong
            }),
        ),
    );
    if *on {
        let c = b.center();
        p.add(Shape::line(
            vec![
                c + vec2(-5.0, 0.0),
                c + vec2(-1.5, 3.5),
                c + vec2(5.0, -4.0),
            ],
            st(2.2, rgb(pal.btn_primary_text)),
        ));
    }
    p.text(
        pos + vec2(32.0, 13.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(15.0),
        rgb(pal.text_secondary),
    );
}

fn draw_background(p: &egui::Painter, pal: &Palette, rect: Rect) {
    p.rect_filled(rect, Rounding::ZERO, rgb(pal.bg_app));
    // The left column is a card; a hairline divides it from the form.
    let card = Rect::from_min_max(rect.min, pos2(rect.left() + 440.0, rect.bottom()));
    p.rect_filled(card, Rounding::ZERO, rgb(pal.bg_card));
    p.line_segment(
        [card.right_top(), card.right_bottom()],
        st(1.0, rgb(pal.line_solid)),
    );
}

fn draw_logo(
    p: &egui::Painter,
    pal: &Palette,
    logo: &Option<egui::TextureHandle>,
    c: Pos2,
    size: f32,
    t: f32,
    energy: f32,
) {
    // Orbit ring with travelling lights.
    let ring = size * 0.82;
    p.circle_stroke(c, ring, st(1.0, rgb(pal.line_solid)));
    let n = 36;
    for i in 0..n {
        let a = i as f32 / n as f32 * TAU + t * (0.4 + energy * 1.6);
        let head = (i as f32 / n as f32 * 3.0 + t * 0.9).fract();
        let alpha = (head.powi(6) * 0.9 + 0.10) * (0.5 + 0.5 * energy.max(0.3));
        p.circle_filled(
            c + vec2(a.cos(), a.sin()) * ring,
            1.6 + head.powi(6) * 2.4,
            faded(pal.accent, alpha),
        );
    }
    let r = Rect::from_center_size(c, Vec2::splat(size));
    match logo {
        Some(tex) => {
            p.image(
                tex.id(),
                r,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            // No icon in this build: a plain tile in the brand colour.
            p.rect_filled(r, Rounding::same(size * 0.22), rgb(pal.btn_primary_bg));
            p.text(
                c,
                Align2::CENTER_CENTER,
                "Q",
                FontId::proportional(size * 0.6),
                rgb(pal.btn_primary_text),
            );
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        let [r, g, b] = self.config.palette.bg_app;
        [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let pal = self.config.palette;
        let uninstall = self.config.uninstall;
        let now = ctx.input(|i| i.time);
        let t = now as f32;
        ctx.request_repaint();
        if self.screen == Screen::Working
            && let Some(r) = self.result.lock().unwrap_or_else(|e| e.into_inner()).take()
        {
            match r {
                Ok(()) => {
                    self.screen = Screen::Done;
                    self.done_at = now;
                }
                Err(e) => {
                    self.error = e;
                    self.screen = Screen::Failed;
                }
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                let full = ui.max_rect();
                let p = ui.painter().clone();
                draw_background(&p, &pal, full);
                // Title bar: drag to move, close button.
                let bar = Rect::from_min_size(full.min, vec2(W, 44.0));
                let drag = ui.allocate_rect(
                    Rect::from_min_size(full.min, vec2(W - 60.0, 44.0)),
                    Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                p.text(
                    bar.left_center() + vec2(20.0, 0.0),
                    Align2::LEFT_CENTER,
                    if uninstall {
                        format!("{PRODUCT_NAME} · Uninstall")
                    } else {
                        format!("{PRODUCT_NAME} · Setup")
                    },
                    FontId::proportional(13.0),
                    rgb(pal.text_tertiary),
                );
                let close = Rect::from_center_size(
                    pos2(full.right() - 28.0, full.top() + 22.0),
                    vec2(34.0, 28.0),
                );
                let cr = ui.allocate_rect(close, Sense::click());
                if cr.hovered() {
                    p.rect_filled(close, Rounding::same(7.0), rgb(pal.bg_disabled));
                }
                let x_mark = st(1.6, rgb(pal.text_secondary));
                let cc = close.center();
                p.line_segment([cc + vec2(-5.0, -5.0), cc + vec2(5.0, 5.0)], x_mark);
                p.line_segment([cc + vec2(-5.0, 5.0), cc + vec2(5.0, -5.0)], x_mark);
                if cr.clicked() && self.screen != Screen::Working {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }

                let pm = self.progress.permille.load(Ordering::Relaxed) as f32 / 1000.0;
                self.shown += (pm - self.shown) * 0.08;
                let energy = if self.screen == Screen::Working {
                    1.0
                } else {
                    0.0
                };
                let logo_c = pos2(full.left() + 220.0, full.top() + 300.0);
                draw_logo(&p, &pal, &self.logo, logo_c, 150.0, t, energy);

                let x = full.left() + 500.0;
                let fade = ease((t - 0.1) / 0.6);
                p.text(
                    pos2(x, full.top() + 150.0),
                    Align2::LEFT_TOP,
                    "QBQ",
                    FontId::proportional(14.0),
                    faded(pal.accent, fade),
                );
                p.text(
                    pos2(x, full.top() + 172.0),
                    Align2::LEFT_TOP,
                    "Wallet",
                    FontId::proportional(52.0),
                    faded(pal.text_primary, fade),
                );
                p.text(
                    pos2(x, full.top() + 240.0),
                    Align2::LEFT_TOP,
                    format!("Setup · version {}", install::VERSION),
                    FontId::proportional(16.0),
                    faded(pal.text_secondary, fade),
                );

                match self.screen {
                    Screen::Welcome => {
                        let y = full.top() + if uninstall { 290.0 } else { 280.0 };
                        if uninstall {
                            p.text(
                                pos2(x, y),
                                Align2::LEFT_TOP,
                                "Remove the program files and shortcuts.",
                                FontId::proportional(15.0),
                                rgb(pal.text_primary),
                            );
                            p.text(
                                pos2(x, y + 24.0),
                                Align2::LEFT_TOP,
                                "Your wallets and recovery data are kept.",
                                FontId::proportional(15.0),
                                rgb(pal.text_secondary),
                            );
                        } else {
                            p.text(
                                pos2(x, y),
                                Align2::LEFT_TOP,
                                "Install location",
                                FontId::proportional(13.0),
                                rgb(pal.text_tertiary),
                            );
                            self.take_picked();
                            // A folder that was typed is checked once typing pauses,
                            // without writing anything.
                            if self.path_text != self.checked
                                && self.picking.is_none()
                                && now - self.edited_at > 0.35
                            {
                                self.check_folder(false);
                            }
                            let refused = matches!(self.choice, Some(Err(_)));
                            let browse_w = if cfg!(windows) { 100.0 } else { 0.0 };
                            let field = Rect::from_min_size(
                                pos2(x, y + 20.0),
                                vec2(400.0 - browse_w, 36.0),
                            );
                            p.rect_filled(field, Rounding::same(8.0), rgb(pal.bg_field));
                            p.rect_stroke(
                                field,
                                Rounding::same(8.0),
                                st(
                                    1.0,
                                    rgb(if refused {
                                        pal.status_error
                                    } else {
                                        pal.line_strong
                                    }),
                                ),
                            );
                            let edit = ui.put(
                                field.shrink2(vec2(10.0, 6.0)),
                                egui::TextEdit::singleline(&mut self.path_text)
                                    .frame(false)
                                    .text_color(rgb(pal.text_primary))
                                    .font(FontId::proportional(14.0)),
                            );
                            if edit.changed() {
                                self.edited_at = now;
                            }
                            #[cfg(windows)]
                            {
                                let b = Rect::from_min_size(
                                    pos2(field.right() + 8.0, y + 20.0),
                                    vec2(browse_w - 8.0, 36.0),
                                );
                                let label = if self.picking.is_some() {
                                    "Choosing"
                                } else {
                                    "Browse"
                                };
                                if button(ui, &pal, b, label, false) {
                                    self.browse();
                                }
                            }
                            if let Some((note, bad)) = self.folder_note() {
                                let colour = if bad {
                                    pal.status_error
                                } else {
                                    pal.text_tertiary
                                };
                                let galley = ui.fonts(|f| {
                                    f.layout(note, FontId::proportional(12.5), rgb(colour), 400.0)
                                });
                                p.galley(pos2(x, y + 64.0), galley, rgb(colour));
                            }
                            checkbox(
                                ui,
                                &pal,
                                pos2(x, y + 124.0),
                                "Desktop shortcut",
                                &mut self.opts.desktop,
                            );
                            checkbox(
                                ui,
                                &pal,
                                pos2(x, y + 152.0),
                                "Start menu entry",
                                &mut self.opts.start_menu,
                            );
                            checkbox(
                                ui,
                                &pal,
                                pos2(x, y + 180.0),
                                "Launch the wallet when finished",
                                &mut self.launch,
                            );
                        }
                        let (button_y, footer_y) = if uninstall {
                            (470.0, 540.0)
                        } else {
                            (500.0, 562.0)
                        };
                        let b =
                            Rect::from_min_size(pos2(x, full.top() + button_y), vec2(190.0, 48.0));
                        let label = if uninstall { "Uninstall" } else { "Install" };
                        if button(ui, &pal, b, label, true) && self.picking.is_none() {
                            self.start();
                        }
                        p.text(
                            pos2(x, full.top() + footer_y),
                            Align2::LEFT_TOP,
                            "Open source · MIT or Apache-2.0 · no account, no telemetry",
                            FontId::proportional(12.5),
                            rgb(pal.text_tertiary),
                        );
                    }
                    Screen::Working | Screen::Done => {
                        let y = full.top() + 300.0;
                        let bar = Rect::from_min_size(pos2(x, y + 40.0), vec2(400.0, 10.0));
                        p.rect_filled(bar, Rounding::same(5.0), rgb(pal.line_solid));
                        let fill = Rect::from_min_size(
                            bar.min,
                            vec2(bar.width() * self.shown.clamp(0.0, 1.0), bar.height()),
                        );
                        p.rect_filled(fill, Rounding::same(5.0), rgb(pal.accent));
                        p.text(
                            pos2(x, y),
                            Align2::LEFT_TOP,
                            if self.screen == Screen::Done {
                                if uninstall {
                                    "Removed".to_string()
                                } else {
                                    "Installed".to_string()
                                }
                            } else {
                                self.progress.step()
                            },
                            FontId::proportional(17.0),
                            rgb(pal.text_primary),
                        );
                        p.text(
                            pos2(bar.right(), y + 2.0),
                            Align2::RIGHT_TOP,
                            format!("{:>3.0} %", self.shown * 100.0),
                            FontId::monospace(15.0),
                            rgb(pal.text_secondary),
                        );
                        let steps = if uninstall {
                            [
                                "Stopping running programs",
                                "Removing shortcuts",
                                "Removing program files",
                                "Cleaning up",
                            ]
                        } else {
                            [
                                "Checking the installer",
                                "Installing node, miner and wallet",
                                "Creating shortcuts",
                                "Registering with Windows",
                            ]
                        };
                        for (i, s) in steps.iter().enumerate() {
                            let th = (i as f32 + 1.0) / steps.len() as f32;
                            let ok = self.shown >= th - 0.02;
                            let sy = y + 74.0 + i as f32 * 28.0;
                            let c = pos2(x + 9.0, sy + 9.0);
                            if ok {
                                p.circle_filled(c, 9.0, rgb(pal.status_success));
                                p.add(Shape::line(
                                    vec![
                                        c + vec2(-4.0, 0.0),
                                        c + vec2(-1.0, 3.0),
                                        c + vec2(4.5, -3.5),
                                    ],
                                    st(2.0, rgb(pal.bg_card)),
                                ));
                            } else {
                                p.circle_stroke(c, 8.0, st(1.2, rgb(pal.line_strong)));
                                let a = t * 4.0;
                                p.circle_filled(
                                    c + vec2(a.cos(), a.sin()) * 8.0,
                                    2.0,
                                    rgb(pal.accent),
                                );
                            }
                            p.text(
                                pos2(x + 28.0, sy + 9.0),
                                Align2::LEFT_CENTER,
                                *s,
                                FontId::proportional(14.5),
                                rgb(if ok {
                                    pal.text_primary
                                } else {
                                    pal.text_tertiary
                                }),
                            );
                        }
                        if self.screen == Screen::Done {
                            // Animated checkmark drawn on the logo ring.
                            let k = ease(((now - self.done_at) as f32) / 0.9);
                            let c = logo_c + vec2(78.0, 78.0);
                            p.circle_filled(c, 26.0 * k, rgb(pal.status_success));
                            let pts = [
                                c + vec2(-11.0, 0.0),
                                c + vec2(-3.0, 8.0),
                                c + vec2(12.0, -9.0),
                            ];
                            let seg = k * 2.0;
                            let mut line = vec![pts[0]];
                            line.push(pts[0] + (pts[1] - pts[0]) * seg.min(1.0));
                            if seg > 1.0 {
                                line.push(pts[1] + (pts[2] - pts[1]) * (seg - 1.0));
                            }
                            p.add(Shape::line(line, st(3.5, rgb(pal.bg_card))));
                            let launch = self.launch && !uninstall;
                            let label = if uninstall {
                                "Close".to_string()
                            } else if launch {
                                String::from("Launch QBQ Wallet")
                            } else {
                                "Finish".to_string()
                            };
                            let b = Rect::from_min_size(
                                pos2(x, full.top() + 470.0),
                                vec2(if launch { 260.0 } else { 170.0 }, 48.0),
                            );
                            if button(ui, &pal, b, &label, true) {
                                if launch {
                                    install::launch(&self.opts.dir);
                                }
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            if uninstall {
                                p.text(
                                    pos2(x, full.top() + 540.0),
                                    Align2::LEFT_TOP,
                                    format!(
                                        "Your wallets in %APPDATA%\\{} were kept.",
                                        install::DATA_FOLDER
                                    ),
                                    FontId::proportional(12.5),
                                    rgb(pal.text_tertiary),
                                );
                            }
                        }
                    }
                    Screen::Failed | Screen::NoPayload => {
                        let y = full.top() + 300.0;
                        let (title, text, colour) = if self.screen == Screen::NoPayload {
                            (
                                "Developer build",
                                "This installer has no payload: it was built without the \
                                 programs it is meant to install. Nothing was installed and \
                                 nothing was changed.\n\nDownload the installer of a release \
                                 instead."
                                    .to_string(),
                                pal.text_secondary,
                            )
                        } else {
                            ("Something went wrong", self.error.clone(), pal.status_error)
                        };
                        p.text(
                            pos2(x, y),
                            Align2::LEFT_TOP,
                            title,
                            FontId::proportional(18.0),
                            rgb(pal.text_primary),
                        );
                        let galley = ui.fonts(|f| {
                            f.layout(text, FontId::proportional(13.5), rgb(colour), 400.0)
                        });
                        p.galley(pos2(x, y + 32.0), galley, rgb(colour));
                        let b = Rect::from_min_size(pos2(x, full.top() + 470.0), vec2(150.0, 48.0));
                        if button(ui, &pal, b, "Close", false) {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                }
                p.rect_stroke(
                    full.shrink(0.5),
                    Rounding::same(0.0),
                    st(1.0, rgb(pal.line_strong)),
                );
            });
    }
}

/// Opens the setup window and returns when it is closed.
pub fn run(config: Config) -> eframe::Result<()> {
    let title = format!("{PRODUCT_NAME} Setup");
    let icon = decode_png(config.icon_png).map(|(rgba, width, height)| egui::IconData {
        rgba,
        width,
        height,
    });
    let mut vp = egui::ViewportBuilder::default()
        .with_inner_size([W, H])
        .with_resizable(false)
        .with_decorations(false)
        .with_title(&title);
    if let Some(i) = icon {
        vp = vp.with_icon(Arc::new(i));
    }
    let opts = eframe::NativeOptions {
        viewport: vp,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        &title,
        opts,
        Box::new(move |cc| Ok(Box::new(App::new(cc, config)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_or_broken_icon_is_not_an_error() {
        assert_eq!(decode_png(&[]), None);
        assert_eq!(decode_png(b"not a png"), None);
        assert_eq!(
            decode_png(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]),
            None
        );
    }

    #[test]
    fn the_embedded_icon_decodes_when_the_design_assets_exist() {
        let icon: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../design/assets/icons/qbq-coin-192.png");
        if source.is_file() {
            let (rgba, w, h) = decode_png(icon).expect("the design icon is a PNG");
            assert_eq!((w, h), (192, 192));
            assert_eq!(rgba.len(), 192 * 192 * 4);
            // A tile with rounded corners still covers (20,20). A circular
            // silhouette leaves all four inset diagonals transparent.
            let alpha = |x: usize, y: usize| rgba[4 * (y * 192 + x) + 3];
            for pos in [20, 171] {
                assert_eq!(alpha(pos, 20), 0);
                assert_eq!(alpha(pos, 171), 0);
                assert_eq!(alpha(pos, 96), 255);
                assert_eq!(alpha(96, pos), 255);
            }
        } else {
            assert!(icon.is_empty());
        }
    }
}
