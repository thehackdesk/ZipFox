//! ZipFox desktop GUI — original egui front-end over the same safe core
//! the CLI uses. Windows and Linux, fully offline, no telemetry.

use crate::{entries_of, human, is_archive_path, run, Entry, Res};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

const TEAL: egui::Color32 = egui::Color32::from_rgb(13, 84, 94);
const ORANGE: egui::Color32 = egui::Color32::from_rgb(255, 122, 24);
const PANEL: egui::Color32 = egui::Color32::from_rgb(18, 28, 33);

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Browse,
    Create,
}

enum JobResult {
    Opened(PathBuf, Vec<Entry>),
    Done(String),
    Failed(String),
}

pub struct ZipFoxApp {
    tab: Tab,
    archive: Option<PathBuf>,
    entries: Vec<Entry>,
    search: String,
    queue: Vec<PathBuf>,
    format: String,
    level: u8,
    encrypt: bool,
    password: String,
    status: String,
    busy: bool,
    rx: Option<Receiver<JobResult>>,
    logo: Option<egui::TextureHandle>,
}

impl ZipFoxApp {
    fn new(initial: Option<String>) -> Self {
        let mut app = Self {
            tab: Tab::Browse,
            archive: None,
            entries: Vec::new(),
            search: String::new(),
            queue: Vec::new(),
            format: "zip".into(),
            level: 6,
            encrypt: false,
            password: String::new(),
            status: "Drop an archive to open it, or drop files to pack them.".into(),
            busy: false,
            rx: None,
            logo: None,
        };
        if let Some(path) = initial {
            app.open_archive(PathBuf::from(path));
        }
        app
    }

    fn spawn<F>(&mut self, job: F)
    where
        F: FnOnce() -> JobResult + Send + 'static,
    {
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.busy = true;
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
    }

    fn open_archive(&mut self, path: PathBuf) {
        self.status = format!("Opening {}…", path.display());
        self.spawn(move || match entries_of(&path) {
            Ok(entries) => JobResult::Opened(path, entries),
            Err(e) => JobResult::Failed(format!("Could not open archive: {e}")),
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        match rx.try_recv() {
            Ok(JobResult::Opened(path, entries)) => {
                self.status = format!(
                    "{} — {} entries. Safe to inspect; nothing extracted yet.",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    entries.len()
                );
                self.archive = Some(path);
                self.entries = entries;
                self.tab = Tab::Browse;
                self.busy = false;
                self.rx = None;
            }
            Ok(JobResult::Done(msg)) => {
                self.status = msg;
                self.busy = false;
                self.rx = None;
            }
            Ok(JobResult::Failed(msg)) => {
                self.status = msg;
                self.busy = false;
                self.rx = None;
            }
            Err(_) => {}
        }
    }

    fn run_cli(&mut self, args: Vec<String>, done: String) {
        self.status = "Working…".into();
        self.spawn(move || match run(args) {
            Ok(()) => JobResult::Done(done),
            Err(e) => JobResult::Failed(format!("Failed: {e}")),
        });
    }
}

impl eframe::App for ZipFoxApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        if self.busy {
            ctx.request_repaint();
        }
        if self.logo.is_none() {
            if let Ok(img) = image::load_from_memory(include_bytes!("../assets/zipfox-icon-256.png")) {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                self.logo = Some(ctx.load_texture(
                    "zipfox-logo",
                    egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw()),
                    Default::default(),
                ));
            }
        }

        // Drag & drop: one archive opens, anything else queues for packing.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            if dropped.len() == 1 && is_archive_path(&dropped[0].to_string_lossy()) {
                self.open_archive(dropped[0].clone());
            } else {
                self.queue.extend(dropped);
                self.tab = Tab::Create;
                self.status = format!("{} item(s) ready to pack.", self.queue.len());
            }
        }

        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = PANEL;
        visuals.widgets.active.bg_fill = ORANGE;
        visuals.selection.bg_fill = TEAL;
        ctx.set_visuals(visuals);

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some(logo) = &self.logo {
                    ui.image((logo.id(), egui::vec2(40.0, 40.0)));
                }
                ui.vertical(|ui| {
                    ui.heading(egui::RichText::new("ZipFox").color(ORANGE).strong());
                    ui.small("Safe archives, no surprises — offline, open source");
                });
                ui.separator();
                if ui.button("Open archive").clicked() {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("Archives", &["zip", "7z", "tar", "gz", "tgz"])
                        .pick_file()
                    {
                        self.open_archive(p);
                    }
                }
                if ui.button("Create archive").clicked() {
                    self.tab = Tab::Create;
                }
                let has = self.archive.is_some();
                if ui.add_enabled(has, egui::Button::new("⬇ Extract…")).clicked() {
                    if let (Some(archive), Some(out)) = (
                        self.archive.clone(),
                        rfd::FileDialog::new().pick_folder(),
                    ) {
                        let name = archive.file_name().unwrap_or_default().to_string_lossy().to_string();
                        self.run_cli(
                            vec![
                                "extract".into(),
                                archive.to_string_lossy().into(),
                                "--out".into(),
                                out.to_string_lossy().into(),
                            ],
                            format!("Extracted {name} safely to {}", out.display()),
                        );
                    }
                }
                if ui.add_enabled(has, egui::Button::new("✓ Test")).clicked() {
                    if let Some(archive) = self.archive.clone() {
                        self.run_cli(
                            vec!["test".into(), archive.to_string_lossy().into()],
                            "Test passed — every entry verified.".into(),
                        );
                    }
                }
                if self.busy {
                    ui.spinner();
                }
            });
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Browse, "Browse");
                ui.selectable_value(&mut self.tab, Tab::Create, "Create");
            });
        });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.label(&self.status);
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Browse => self.browse_ui(ui),
            Tab::Create => self.create_ui(ui),
        });
    }
}

impl ZipFoxApp {
    fn browse_ui(&mut self, ui: &mut egui::Ui) {
        let Some(archive) = self.archive.clone() else {
            ui.vertical_centered(|ui| {
                ui.add_space(60.0);
                ui.heading("Drop an archive here");
                ui.label("ZIP · 7Z · TAR · TAR.GZ — inspected before anything is extracted.");
                ui.label("Path escapes, links, overwrites and decompression bombs are refused.");
            });
            return;
        };
        let total: u64 = self.entries.iter().map(|e| e.size).sum();
        ui.horizontal(|ui| {
            ui.strong(archive.file_name().unwrap_or_default().to_string_lossy());
            ui.label(format!("{} entries · {} unpacked", self.entries.len(), human(total)));
            ui.separator();
            ui.label("Search:");
            ui.text_edit_singleline(&mut self.search);
        });
        ui.separator();
        let search = self.search.to_lowercase();
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("entries").striped(true).num_columns(3).show(ui, |ui| {
                ui.strong("Name");
                ui.strong("Size");
                ui.strong("Packed");
                ui.end_row();
                for e in self.entries.iter().filter(|e| {
                    search.is_empty() || e.name.to_lowercase().contains(&search)
                }) {
                    ui.label(format!("{}{}", if e.is_dir { "[folder] " } else { "" }, e.name));
                    ui.label(human(e.size));
                    ui.label(if e.compressed > 0 { human(e.compressed) } else { "—".into() });
                    ui.end_row();
                }
            });
        });
    }

    fn create_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Create archive");
        ui.horizontal(|ui| {
            if ui.button("Add files").clicked() {
                if let Some(files) = rfd::FileDialog::new().pick_files() {
                    self.queue.extend(files);
                }
            }
            if ui.button("Add folder").clicked() {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    self.queue.push(folder);
                }
            }
            if ui.button("Clear").clicked() {
                self.queue.clear();
            }
        });
        ui.label("…or drag files and folders onto this window.");
        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
            let mut remove = None;
            for (i, p) in self.queue.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button("✕").clicked() {
                        remove = Some(i);
                    }
                    ui.label(p.display().to_string());
                });
            }
            if let Some(i) = remove {
                self.queue.remove(i);
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Format:");
            for (id, label) in [("zip", "ZIP"), ("7z", "7Z"), ("tar.gz", "TAR.GZ")] {
                ui.selectable_value(&mut self.format, id.to_string(), label);
            }
            ui.separator();
            ui.label("Level:");
            ui.add(egui::Slider::new(&mut self.level, 0..=9));
        });
        if self.format == "7z" {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.encrypt, "AES-256 encrypt");
                if self.encrypt {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.password)
                            .password(true)
                            .hint_text("Password"),
                    );
                }
            });
        }
        let ready = !self.queue.is_empty() && (!self.encrypt || !self.password.is_empty());
        if ui
            .add_enabled(ready, egui::Button::new("Pack it"))
            .clicked()
        {
            let ext = self.format.clone();
            if let Some(out) = rfd::FileDialog::new()
                .set_file_name(format!("archive.{ext}"))
                .save_file()
            {
                let mut args = vec![
                    "create".into(),
                    out.to_string_lossy().into(),
                ];
                args.extend(self.queue.iter().map(|p| p.to_string_lossy().into()));
                args.push("--level".into());
                args.push(self.level.to_string());
                if self.encrypt && self.format == "7z" {
                    std::env::set_var("ZIPFOX_PASSWORD", &self.password);
                    args.push("--encrypt".into());
                }
                let done = format!("Created {}", out.display());
                self.run_cli(args, done);
            }
        }
    }
}

pub fn run_gui(initial: Option<String>) -> Res<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("ZipFox — safe archives")
        .with_inner_size([980.0, 640.0])
        .with_min_inner_size([720.0, 460.0]);
    if let Ok(img) = image::load_from_memory(include_bytes!("../assets/zipfox-icon-256.png")) {
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        viewport = viewport.with_icon(egui::IconData {
            rgba: rgba.into_raw(),
            width: w,
            height: h,
        });
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "ZipFox",
        options,
        Box::new(move |_cc| Ok(Box::new(ZipFoxApp::new(initial)))),
    )
    .map_err(|e| format!("GUI failed: {e}").into())
}
