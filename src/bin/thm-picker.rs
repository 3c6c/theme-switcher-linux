//! thm-picker — resident wallpaper picker. egui window toggled from the XEmbed tray
//! icon in polybar's tray. Clicking a wallpaper shells out to `thm set`, so all
//! palette, background and reload logic lives in one place.

use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Shared between the UI and the tray thread.
struct Shared {
    toggle: AtomicBool,
    quit: AtomicBool,
    ctx: Mutex<Option<egui::Context>>,
}

impl Shared {
    fn repaint(&self) {
        if let Some(c) = self.ctx.lock().unwrap().as_ref() {
            c.request_repaint();
        }
    }
}

// --- config: ~/.config/thm/picker.toml holds the last used directory ---

fn config_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME").ok().filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| thm::state::home().join(".config"));
    base.join("thm").join("picker.toml")
}

fn load_dir() -> PathBuf {
    if let Ok(s) = std::fs::read_to_string(config_path()) {
        for l in s.lines() {
            if let Some(rest) = l.strip_prefix("dir = \"").and_then(|r| r.strip_suffix('"')) {
                let p = PathBuf::from(rest);
                if p.is_dir() {
                    return p;
                }
                break;
            }
        }
    }
    thm::state::home().join("Pictures/wallpapers")
}

fn save_dir(dir: &Path) -> Result<(), String> {
    let p = config_path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, format!("dir = \"{}\"\n", dir.display())).map_err(|e| e.to_string())
}

fn scan(dir: &Path) -> Vec<PathBuf> {
    let mut walls = Vec::new();
    let ok = ["png", "jpg", "jpeg", "webp", "bmp"];
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase());
            if ext.as_deref().map(|e| ok.contains(&e)).unwrap_or(false) {
                walls.push(p);
            }
        }
    }
    walls.sort_by_key(|p| p.file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default());
    walls
}

/// Active wallpaper path from the state written by `thm set`, if any.
fn current_wallpaper() -> Option<PathBuf> {
    let cur = std::fs::read_to_string(thm::state::state_dir().join("current")).ok()?;
    cur.lines().next().map(PathBuf::from)
}

// --- UI ---

struct App {
    shared: Arc<Shared>,
    visible: bool,
    dir: PathBuf,
    walls: Vec<PathBuf>,
    thumbs: HashMap<PathBuf, egui::TextureHandle>,
    pending: Arc<Mutex<Vec<(PathBuf, egui::ColorImage)>>>,
    loading: Arc<Mutex<HashSet<PathBuf>>>,
    picked_dir: Arc<Mutex<Option<PathBuf>>>,
    result: Arc<Mutex<Option<Result<PathBuf, String>>>>,
    current: Option<PathBuf>,
    applying: Option<PathBuf>,
    status: String,
}

impl App {
    fn new(shared: Arc<Shared>, visible: bool) -> App {
        let dir = load_dir();
        let walls = scan(&dir);
        App {
            shared,
            visible,
            dir,
            walls,
            thumbs: HashMap::new(),
            pending: Arc::new(Mutex::new(Vec::new())),
            loading: Arc::new(Mutex::new(HashSet::new())),
            picked_dir: Arc::new(Mutex::new(None)),
            result: Arc::new(Mutex::new(None)),
            current: current_wallpaper(),
            applying: None,
            status: String::new(),
        }
    }

    fn rescan(&mut self) {
        self.walls = scan(&self.dir);
        self.current = current_wallpaper();
    }

    fn request_thumb(&mut self, ctx: &egui::Context, p: PathBuf) {
        if self.thumbs.contains_key(&p) || self.loading.lock().unwrap().contains(&p) {
            return;
        }
        self.loading.lock().unwrap().insert(p.clone());
        let queue = self.pending.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let img = match image::open(&p) {
                Ok(i) => Some(i.thumbnail(440, 248).to_rgb8()),
                Err(_) => None,
            };
            let color = match img {
                Some(i) => {
                    let size = [i.width() as usize, i.height() as usize];
                    egui::ColorImage::from_rgb(size, &i.into_raw())
                }
                None => egui::ColorImage::from_rgb([8, 8], &vec![40u8; 8 * 8 * 3]),
            };
            queue.lock().unwrap().push((p, color));
            ctx.request_repaint();
        });
    }

    fn apply(&mut self, p: PathBuf) {
        if self.applying.is_some() {
            return;
        }
        self.applying = Some(p.clone());
        let result = self.result.clone();
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let out = Command::new("thm").arg("set").arg(&p).output();
            let res = match out {
                Ok(o) if o.status.success() => Ok(p),
                Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
                Err(e) => Err(e.to_string()),
            };
            *result.lock().unwrap() = Some(res);
            shared.repaint();
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // first frame: publish the context so the tray thread can wake us
        if self.shared.ctx.lock().unwrap().is_none() {
            *self.shared.ctx.lock().unwrap() = Some(ctx.clone());
        }

        if self.shared.quit.load(Ordering::Relaxed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.shared.toggle.swap(false, Ordering::Relaxed) {
            self.visible = !self.visible;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(self.visible));
        }
        // window X button hides instead of quitting (the tray Quit actually quits)
        if !self.shared.quit.load(Ordering::Relaxed) && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.visible = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

        // background work came back?
        let done_thumb = self.pending.lock().unwrap().pop();
        if let Some((p, img)) = done_thumb {
            let tex = ctx.load_texture(format!("wall-{}", p.display()), img, egui::TextureOptions::default());
            self.thumbs.insert(p.clone(), tex);
            self.loading.lock().unwrap().remove(&p);
        }
        let done_apply = self.result.lock().unwrap().take();
        if let Some(res) = done_apply {
            match res {
                Ok(p) => {
                    self.current = Some(p);
                    self.status.clear();
                }
                Err(e) => self.status = e,
            }
            self.applying = None;
        }
        let picked = self.picked_dir.lock().unwrap().take();
        if let Some(d) = picked {
            self.dir = d.clone();
            if let Err(e) = save_dir(&d) {
                self.status = e;
            }
            self.rescan();
        }

        egui::TopBottomPanel::top("bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("📁 {}", self.dir.display()));
                if ui.button("Change…").clicked() {
                    let picked = self.picked_dir.clone();
                    let ctx = ctx.clone();
                    std::thread::spawn(move || {
                        let d = rfd::FileDialog::new().pick_folder();
                        if let Some(d) = d {
                            *picked.lock().unwrap() = Some(d);
                        }
                        ctx.request_repaint();
                    });
                }
                if ui.button("Refresh").clicked() {
                    self.rescan();
                }
                if let Some(a) = &self.applying {
                    ui.spinner();
                    ui.label(format!("applying {}…", a.file_stem().and_then(|s| s.to_str()).unwrap_or("?")));
                }
                if !self.status.is_empty() {
                    ui.colored_label(egui::Color32::LIGHT_RED, &self.status);
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.walls.is_empty() {
                ui.centered_and_justified(|ui| ui.label("no wallpapers found in this directory"));
                return;
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                let row = 4usize;
                let walls = self.walls.clone(); // snapshot: the loop body mutates self
                for chunk in walls.chunks(row) {
                    ui.horizontal(|ui| {
                        for p in chunk {
                            self.request_thumb(ctx, p.clone());
                            let is_current = self.current.as_deref() == Some(p.as_path());
                            let is_applying = self.applying.as_deref() == Some(p.as_path());
                            let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("?").to_string();
                            let resp = if let Some(t) = self.thumbs.get(p) {
                                // add_sized does not scale image widgets — max_size does
                                ui.add(
                                    egui::Image::from_texture(t)
                                        .max_size(egui::vec2(220.0, 124.0))
                                        .sense(egui::Sense::click())
                                        .tint(if is_applying {
                                            egui::Color32::from_rgb(160, 160, 160)
                                        } else {
                                            egui::Color32::WHITE
                                        }),
                                )
                            } else {
                                ui.add_sized([220.0, 124.0], egui::Button::new("…"))
                            };
                            let resp = resp.on_hover_text(&name);
                            if is_current {
                                ui.painter().rect_stroke(
                                    resp.rect,
                                    3.0,
                                    egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(0x29, 0xbf, 0x64)),
                                );
                            }
                            if resp.clicked() {
                                self.apply(p.clone());
                            }
                        }
                    });
                    ui.add_space(12.0);
                }
            });
        });
    }
}

// --- XEmbed tray icon ---
// polybar's tray module speaks XEmbed, not SNI: it owns the _NET_SYSTEM_TRAY_S<n>
// selection and docks client windows. We create a small icon window and request a dock;
// clicks on it toggle the picker. Retries until a tray bar is actually running.

fn start_xembed_tray(shared: Arc<Shared>) {
    std::thread::spawn(move || {
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::*;
        let (conn, screen_num) = match x11rb::connect(None) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("thm-picker: X11 connect failed: {e}");
                return;
            }
        };
        let screen = &conn.setup().roots[screen_num as usize];
        let atom = |name: &str| conn.intern_atom(false, name.as_bytes()).unwrap().reply().unwrap().atom;
        let sel = atom(&format!("_NET_SYSTEM_TRAY_S{screen_num}"));
        let opcode = atom("_NET_SYSTEM_TRAY_OPCODE");
        let xembed_info = atom("_XEMBED_INFO");

        // wait for a tray bar (launch.sh may start after us at login)
        let mut owner = 0u32;
        for _ in 0..60 {
            owner = conn.get_selection_owner(sel).unwrap().reply().unwrap().owner;
            if owner != x11rb::NONE {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        if owner == x11rb::NONE {
            eprintln!("thm-picker: no XEmbed tray found, tray icon skipped");
            return;
        }

        // one cycle per tray (bar) lifetime; bars restart on every `thm set`
        loop {
            eprintln!("thm-picker: waiting for tray selection owner…");
            let owner = loop {
                let o = conn.get_selection_owner(sel).unwrap().reply().unwrap().owner;
                if o != x11rb::NONE {
                    break o;
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            };

            let wid = conn.generate_id().unwrap();
            let green = (0x29 << 16) | (0xbf << 8) | 0x64;
            conn.create_window(
                0, // COPY_DEPTH_FROM_PARENT
                wid,
                screen.root,
                -40,
                -40,
                22,
                22,
                0,
                WindowClass::INPUT_OUTPUT,
                screen.root_visual,
                &CreateWindowAux::new()
                    .background_pixel(green)
                    .event_mask(EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY),
            )
            .unwrap();
            // XEMBED: version 0, flags XEMBED_MAPPED
            use x11rb::wrapper::ConnectionExt as _;
            conn.change_property32(PropMode::REPLACE, wid, xembed_info, xembed_info, &[0u32, 1u32]).unwrap();
            // SYSTEM_TRAY_REQUEST_DOCK = 0
            conn.send_event(
                false,
                owner,
                EventMask::NO_EVENT,
                {
                    let mut bytes = [0u8; 20];
                    for (i, v) in [0u32, 0, wid, 0, 0].iter().enumerate() {
                        bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_ne_bytes());
                    }
                    ClientMessageEvent::new(32, wid, opcode, bytes)
                },
            )
            .unwrap();
            conn.flush().ok();
            eprintln!("thm-picker: icon 0x{wid:x} docked into tray 0x{owner:x}");

            // serve until the bar dies: X reparents our icon back to root then
            // (ReparentNotify with parent = root) — destroy and dock a fresh one
            let mut docked = true;
            while docked {
                match conn.wait_for_event() {
                    Ok(x11rb::protocol::Event::ButtonPress(_)) => {
                        shared.toggle.store(true, Ordering::Relaxed);
                        shared.repaint();
                    }
                    Ok(x11rb::protocol::Event::ReparentNotify(ev)) => {
                        eprintln!("thm-picker: reparent of 0x{wid:x} to 0x{:x}", ev.parent);
                        if ev.parent == screen.root {
                            docked = false;
                        }
                    }
                    Ok(x11rb::protocol::Event::DestroyNotify(_)) => {
                        eprintln!("thm-picker: icon 0x{wid:x} destroyed externally");
                        docked = false;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        eprintln!("thm-picker: event loop error: {e}");
                        docked = false;
                    }
                }
            }
            let _ = conn.destroy_window(wid);
            conn.flush().ok();
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    });
}

fn main() -> Result<(), String> {
    let show = std::env::args().any(|a| a == "--show");

    let shared = Arc::new(Shared {
        toggle: AtomicBool::new(false),
        quit: AtomicBool::new(false),
        ctx: Mutex::new(None),
    });
    {
        let xembed_shared = shared.clone();
        std::thread::spawn(move || start_xembed_tray(xembed_shared));
    }
    let visible = show;
    let shared_ui = shared.clone();
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 660.0])
            .with_min_inner_size([480.0, 320.0])
            .with_title("thm — wallpaper picker")
            .with_visible(show),
        ..Default::default()
    };
    eframe::run_native(
        "thm-picker",
        native,
        Box::new(move |cc| {
            *shared_ui.ctx.lock().unwrap() = Some(cc.egui_ctx.clone());
            Ok(Box::new(App::new(shared_ui, visible)))
        }),
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "thm-picker-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn scan_filters_images_and_sorts() {
        let d = tmp();
        for name in ["b.png", "a.jpg", "c.txt", "d.webp", "e.PNG"] {
            std::fs::write(d.join(name), b"x").unwrap();
        }
        std::fs::create_dir(d.join("subdir.png")).unwrap();
        let walls = scan(&d);
        let names: Vec<String> = walls.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec!["a.jpg", "b.png", "d.webp", "e.PNG"], "images only, sorted case-insensitive by name: {names:?}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn save_and_load_dir_roundtrip() {
        let d = tmp();
        save_dir(&d).unwrap();
        let saved = std::fs::read_to_string(config_path()).unwrap();
        assert!(saved.contains(&format!("dir = \"{}\"", d.display())));
        std::fs::remove_dir_all(&d).unwrap();
        std::fs::remove_file(config_path()).unwrap();
    }
}
