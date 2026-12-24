//! ZipFox desktop GUI — original egui front-end over the same safe core
//! the CLI uses. Windows and Linux, fully offline, no telemetry.

use crate::{
    archive_needs_password, atomic_replace, entries_of, human, is_archive_path, kind_of, run,
    safe_entry_path, unique_tmp_path, Entry, Kind, Res,
};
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
    /// Pack finished: clear the queue.
    Packed(String),
    /// SHA-256 finished off the UI thread; copy it on the next frame.
    Hashed(String),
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
    selected: Option<String>,
    show_packed: bool,
    folders_first: bool,
    sort_by_size: bool,
    favorites: Vec<PathBuf>,
    show_info: bool,
    show_about: bool,
    show_safety: bool,
    confirm_delete: bool,
    archive_password: String,
    pending_copy: Option<String>,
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
            selected: None,
            show_packed: true,
            folders_first: true,
            sort_by_size: false,
            favorites: load_favorites(),
            show_info: false,
            show_about: false,
            show_safety: false,
            confirm_delete: false,
            archive_password: String::new(),
            pending_copy: None,
        };
        if let Some(path) = initial {
            app.open_archive(PathBuf::from(path));
        }
        app
    }

    /// Spawn a background job. While one is running, further jobs are
    /// refused so a running job is never orphaned by a second click.
    fn spawn<F>(&mut self, job: F) -> bool
    where
        F: FnOnce() -> JobResult + Send + 'static,
    {
        if self.busy {
            self.status = "Still working on the previous job — please wait.".into();
            return false;
        }
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.busy = true;
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
        true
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
                // Fresh view for a fresh (or rebuilt) archive.
                self.selected = None;
                self.search.clear();
                self.confirm_delete = false;
                self.busy = false;
                self.rx = None;
            }
            Ok(JobResult::Done(msg)) => {
                self.status = msg;
                self.busy = false;
                self.rx = None;
            }
            Ok(JobResult::Packed(msg)) => {
                self.status = msg;
                self.queue.clear();
                self.busy = false;
                self.rx = None;
            }
            Ok(JobResult::Hashed(hash)) => {
                self.status = format!("SHA-256 copied: {hash}");
                self.pending_copy = Some(hash);
                self.busy = false;
                self.rx = None;
            }
            Ok(JobResult::Failed(msg)) => {
                self.status = msg;
                self.busy = false;
                self.rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                // The worker died without reporting; never stay busy.
                self.status =
                    "Background job ended unexpectedly. Nothing was changed; please retry."
                        .into();
                self.busy = false;
                self.rx = None;
            }
        }
    }

    fn run_cli(&mut self, args: Vec<String>, done: String) {
        self.run_cli_pw(args, done, None, false);
    }

    /// Run a core command in the background. When a password is given it
    /// is placed in ZIPFOX_PASSWORD only for the duration of the job and
    /// always removed afterwards (any previous value is restored).
    fn run_cli_pw(
        &mut self,
        args: Vec<String>,
        done: String,
        password: Option<String>,
        clear_queue: bool,
    ) {
        self.status = "Working…".into();
        self.spawn(move || {
            let previous = std::env::var("ZIPFOX_PASSWORD").ok();
            if let Some(pw) = &password {
                std::env::set_var("ZIPFOX_PASSWORD", pw);
            }
            let result = run(args);
            match &previous {
                Some(v) => std::env::set_var("ZIPFOX_PASSWORD", v),
                None => std::env::remove_var("ZIPFOX_PASSWORD"),
            }
            match result {
                Ok(()) if clear_queue => JobResult::Packed(done),
                Ok(()) => JobResult::Done(done),
                Err(e) => JobResult::Failed(format!("Failed: {e}")),
            }
        });
    }

    fn archive_pw(&self) -> Option<String> {
        if self.archive_password.is_empty() {
            None
        } else {
            Some(self.archive_password.clone())
        }
    }

    /// Queue files for packing, warning right away about duplicate file
    /// names (they would collide inside the archive).
    fn add_to_queue(&mut self, files: Vec<PathBuf>) {
        let mut names: Vec<String> = self
            .queue
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
            .collect();
        let mut dupes: Vec<String> = Vec::new();
        for f in &files {
            if let Some(name) = f.file_name().map(|n| n.to_string_lossy().into_owned()) {
                if names.contains(&name.to_lowercase()) && !dupes.contains(&name) {
                    dupes.push(name.clone());
                }
                names.push(name.to_lowercase());
            }
        }
        self.queue.extend(files);
        self.tab = Tab::Create;
        if dupes.is_empty() {
            self.status = format!("{} item(s) ready to pack.", self.queue.len());
        } else {
            self.status = format!(
                "Warning: duplicate file name(s) {} — entries would collide in the archive. Remove one copy before packing.",
                dupes.join(", ")
            );
        }
    }
}


fn favorites_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("ZipFox").join("favorites.txt");
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".config").join("zipfox").join("favorites.txt")
}
fn load_favorites() -> Vec<PathBuf> {
    std::fs::read_to_string(favorites_path())
        .map(|t| t.lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect())
        .unwrap_or_default()
}
fn save_favorites(favs: &[PathBuf]) -> Result<(), String> {
    let path = favorites_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text: Vec<String> = favs.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    // Atomic save: unique temp file beside the target, then rename.
    let tmp = unique_tmp_path(&path);
    let result = std::fs::write(&tmp, text.join("\n"))
        .map_err(|e| e.to_string())
        .and_then(|()| atomic_replace(&tmp, &path).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

impl ZipFoxApp {
    fn act_open(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Archives", &["zip", "7z", "tar", "gz", "tgz"]).pick_file() {
            self.open_archive(p);
        }
    }
    fn act_add(&mut self) {
        if let Some(files) = rfd::FileDialog::new().pick_files() {
            self.add_to_queue(files);
        }
    }
    fn act_extract(&mut self) {
        if let (Some(archive), Some(out)) = (self.archive.clone(), rfd::FileDialog::new().pick_folder()) {
            let name = archive.file_name().unwrap_or_default().to_string_lossy().to_string();
            let pw = self.archive_pw();
            self.run_cli_pw(vec!["extract".into(), archive.to_string_lossy().into(),
                "--out".into(), out.to_string_lossy().into()],
                format!("Extracted {name} safely to {}", out.display()), pw, false);
        }
    }
    fn act_test(&mut self) {
        if let Some(archive) = self.archive.clone() {
            let pw = self.archive_pw();
            self.run_cli_pw(vec!["test".into(), archive.to_string_lossy().into()],
                "Test passed — every entry verified.".into(), pw, false);
        }
    }
    fn act_copy(&mut self, ctx: &egui::Context) {
        if let Some(sel) = &self.selected {
            ctx.copy_text(sel.clone());
            self.status = format!("Copied entry name: {sel}");
        } else if let Some(a) = &self.archive {
            ctx.copy_text(a.to_string_lossy().into_owned());
            self.status = "Copied archive path.".into();
        }
    }
    /// Move or delete the selected entry by rebuilding the archive through
    /// the same safe extract/create core. The rebuilt archive is written
    /// beside the original under a unique temp name and renamed over it
    /// atomically, so a failure never truncates the original. Encrypted
    /// 7Z archives are re-encrypted with the known password, or the edit
    /// is refused — encryption is never silently stripped.
    fn edit_selected(&mut self, move_to: Option<String>) {
        let (Some(archive), Some(sel)) = (self.archive.clone(), self.selected.clone()) else { return };
        let verb = if move_to.is_some() { "Moved" } else { "Deleted" };
        let password = self.archive_pw();
        self.status = "Rebuilding archive…".into();
        self.spawn(move || {
            let previous = std::env::var("ZIPFOX_PASSWORD").ok();
            if let Some(pw) = &password {
                std::env::set_var("ZIPFOX_PASSWORD", pw);
            }
            let result = edit_archive(&archive, &sel, move_to.as_deref(), password.as_deref());
            match &previous {
                Some(v) => std::env::set_var("ZIPFOX_PASSWORD", v),
                None => std::env::remove_var("ZIPFOX_PASSWORD"),
            }
            match result {
                Ok(entries) => JobResult::Opened(archive, entries),
                Err(e) => JobResult::Failed(format!("{verb} failed, archive unchanged: {e}")),
            }
        });
    }
    fn act_move(&mut self) {
        let Some(sel) = self.selected.clone() else {
            self.status = "Select an entry first, then Move.".into(); return;
        };
        let base = sel.trim_end_matches('/').rsplit('/').next().unwrap_or(&sel).to_string();
        if let Some(dest) = rfd::FileDialog::new().set_file_name(&base).save_file() {
            // Rename within the archive, keeping the entry's folder.
            let new_base = dest.file_name().unwrap_or_default().to_string_lossy().to_string();
            let folder = match sel.trim_end_matches('/').rfind('/') {
                Some(i) => format!("{}/", &sel[..i]),
                None => String::new(),
            };
            let new_name = format!("{folder}{new_base}");
            if !new_base.is_empty() && new_name != sel.trim_end_matches('/') {
                self.edit_selected(Some(new_name));
            }
        }
    }
}

/// Rebuild `archive` without (or with a renamed) entry. Runs on a
/// background thread; ZIPFOX_PASSWORD is already set by the caller when
/// a password is known.
fn edit_archive(
    archive: &std::path::Path,
    sel: &str,
    move_to: Option<&str>,
    password: Option<&str>,
) -> Result<Vec<Entry>, String> {
    let name = archive.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let ext = if name.ends_with(".tar.gz") || name.ends_with(".tgz") { "tar.gz" }
        else if name.ends_with(".7z") { "7z" }
        else if name.ends_with(".tar") { "tar" } else { "zip" };
    let encrypted = ext == "7z" && archive_needs_password(archive);
    if encrypted && password.is_none() {
        return Err(
            "this 7Z archive is encrypted. Enter its password in the Browse tab first —              ZipFox will not rebuild it without encryption."
                .into(),
        );
    }
    if let Some(new_name) = move_to {
        safe_entry_path(new_name).map_err(|e| e.to_string())?;
    }
    // Unique work folder per edit; always cleaned up.
    let work = PathBuf::from(format!("{}.dir", unique_tmp_path(&std::env::temp_dir().join("zipfox-edit")).display()));
    let rebuilt = PathBuf::from(format!("{}.{ext}", unique_tmp_path(archive).display()));
    let result = (|| -> Result<Vec<Entry>, String> {
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        run(vec!["extract".into(), archive.to_string_lossy().into(),
            "--out".into(), work.to_string_lossy().into(), "--force".into()])
            .map_err(|e| e.to_string())?;
        let target = work.join(sel.trim_end_matches('/'));
        if let Some(new_name) = move_to {
            let dest = work.join(new_name);
            if dest.symlink_metadata().is_ok() {
                return Err(format!(
                    "an entry named '{new_name}' already exists — refusing to overwrite it"
                ));
            }
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::rename(&target, &dest).map_err(|e| e.to_string())?;
        } else if target.is_dir() {
            std::fs::remove_dir_all(&target).map_err(|e| e.to_string())?;
        } else {
            std::fs::remove_file(&target).map_err(|e| e.to_string())?;
        }
        let mut inputs: Vec<String> = Vec::new();
        for e in std::fs::read_dir(&work).map_err(|e| e.to_string())? {
            inputs.push(e.map_err(|e| e.to_string())?.path().to_string_lossy().into_owned());
        }
        if inputs.is_empty() { return Err("Archive would become empty; refusing.".into()); }
        let mut args = vec!["create".to_string(), rebuilt.to_string_lossy().into_owned()];
        args.extend(inputs);
        args.push("--force".into());
        if encrypted {
            args.push("--encrypt".into());
        }
        run(args).map_err(|e| e.to_string())?;
        // Atomic replace beside the original — never fs::copy over it.
        atomic_replace(&rebuilt, archive).map_err(|e| e.to_string())?;
        entries_of(archive).map_err(|e| e.to_string())
    })();
    let _ = std::fs::remove_dir_all(&work);
    let _ = std::fs::remove_file(&rebuilt);
    result
}

impl eframe::App for ZipFoxApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        if let Some(text) = self.pending_copy.take() {
            ctx.copy_text(text);
        }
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
            if self.busy {
                self.status = "Still working on the previous job — drop ignored.".into();
            } else if dropped.len() == 1 && is_archive_path(&dropped[0].to_string_lossy()) {
                self.open_archive(dropped[0].clone());
            } else {
                self.add_to_queue(dropped);
            }
        }

        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = PANEL;
        visuals.widgets.active.bg_fill = ORANGE;
        visuals.selection.bg_fill = TEAL;
        ctx.set_visuals(visuals);

        // ---- Menu bar: File Edit View Favorites Tools Help ----
        egui::TopBottomPanel::top("menubar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.add_enabled(!self.busy, egui::Button::new("Open archive…")).clicked() { ui.close(); self.act_open(); }
                    if ui.button("Create archive").clicked() { ui.close(); self.tab = Tab::Create; }
                    if ui.add_enabled(!self.busy && self.archive.is_some(), egui::Button::new("Close archive")).clicked() {
                        ui.close(); self.archive = None; self.entries.clear(); self.selected = None; self.search.clear();
                        self.status = "Archive closed.".into();
                    }
                    ui.separator();
                    if ui.button("Exit").clicked() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close); }
                });
                ui.menu_button("Edit", |ui| {
                    if ui.button("Select first entry").clicked() {
                        ui.close();
                        self.selected = self.entries.first().map(|e| e.name.clone());
                    }
                    if ui.button("Deselect").clicked() { ui.close(); self.selected = None; }
                    ui.separator();
                    if ui.button("Copy entry name").clicked() { ui.close(); self.act_copy(ctx); }
                    if ui.add_enabled(!self.busy && self.selected.is_some(), egui::Button::new("Move entry…")).clicked() {
                        ui.close(); self.act_move();
                    }
                    if ui.add_enabled(!self.busy && self.selected.is_some(), egui::Button::new("Delete entry")).clicked() {
                        ui.close(); self.confirm_delete = true;
                    }
                });
                ui.menu_button("View", |ui| {
                    ui.checkbox(&mut self.show_packed, "Packed size column");
                    ui.checkbox(&mut self.folders_first, "Folders first");
                    ui.checkbox(&mut self.sort_by_size, "Sort by size");
                    ui.separator();
                    ui.selectable_value(&mut self.tab, Tab::Browse, "Browse");
                    ui.selectable_value(&mut self.tab, Tab::Create, "Create");
                });
                ui.menu_button("Favorites", |ui| {
                    if ui.add_enabled(!self.busy && self.archive.is_some(), egui::Button::new("Add current archive")).clicked() {
                        ui.close();
                        if let Some(a) = self.archive.clone() {
                            if !self.favorites.contains(&a) {
                                self.favorites.push(a);
                                self.status = match save_favorites(&self.favorites) {
                                    Ok(()) => "Added to Favorites.".into(),
                                    Err(e) => format!("Could not save Favorites: {e}"),
                                };
                            } else {
                                self.status = "Already in Favorites.".into();
                            }
                        }
                    }
                    ui.separator();
                    let favs = self.favorites.clone();
                    if favs.is_empty() { ui.label("No favorites yet."); }
                    let mut remove_fav: Option<PathBuf> = None;
                    for fav in favs {
                        ui.horizontal(|ui| {
                            if ui.add_enabled(!self.busy, egui::Button::new(fav.file_name().unwrap_or_default().to_string_lossy())).clicked() {
                                ui.close(); self.open_archive(fav.clone());
                            }
                            if ui.small_button("✕").on_hover_text("Remove from Favorites").clicked() {
                                remove_fav = Some(fav.clone());
                            }
                        });
                    }
                    if let Some(fav) = remove_fav {
                        self.favorites.retain(|f| f != &fav);
                        self.status = match save_favorites(&self.favorites) {
                            Ok(()) => "Removed from Favorites.".into(),
                            Err(e) => format!("Could not save Favorites: {e}"),
                        };
                    }
                });
                ui.menu_button("Tools", |ui| {
                    if ui.add_enabled(!self.busy, egui::Button::new("SHA-256 of a file…")).clicked() {
                        ui.close();
                        if let Some(f) = rfd::FileDialog::new().pick_file() {
                            self.status = "Hashing…".into();
                            self.spawn(move || match crate::sha256_file(&f) {
                                Ok(h) => JobResult::Hashed(h),
                                Err(e) => JobResult::Failed(format!("Hash failed: {e}")),
                            });
                        }
                    }
                    if ui.add_enabled(!self.busy, egui::Button::new("Split a file…")).clicked() {
                        ui.close();
                        if let Some(f) = rfd::FileDialog::new().pick_file() {
                            self.run_cli(vec!["split".into(), f.to_string_lossy().into(), "--size-mb".into(), "10".into()],
                                "Split into 10 MB parts beside the original.".into());
                        }
                    }
                    if ui.add_enabled(!self.busy, egui::Button::new("Join parts…")).clicked() {
                        ui.close();
                        if let Some(f) = rfd::FileDialog::new().pick_file() {
                            if let Some(out) = rfd::FileDialog::new().save_file() {
                                self.run_cli(vec!["join".into(), f.to_string_lossy().into(),
                                    "--out".into(), out.to_string_lossy().into(), "--force".into()],
                                    format!("Joined to {}", out.display()));
                            }
                        }
                    }
                    ui.separator();
                    if ui.add_enabled(!self.busy && self.archive.is_some(), egui::Button::new("Test archive")).clicked() {
                        ui.close(); self.act_test();
                    }
                    if ui.add_enabled(self.archive.is_some(), egui::Button::new("Archive info")).clicked() {
                        ui.close(); self.show_info = true;
                    }
                });
                ui.menu_button("Help", |ui| {
                    if ui.button("Safety model").clicked() { ui.close(); self.show_safety = true; }
                    if ui.button("About ZipFox").clicked() { ui.close(); self.show_about = true; }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.busy { ui.spinner(); }
                    ui.small("offline · open source");
                });
            });
        });

        // ---- Toolbar: Add Extract Test Copy Move Delete Info ----
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some(logo) = &self.logo {
                    ui.image((logo.id(), egui::vec2(36.0, 36.0)));
                }
                ui.vertical(|ui| {
                    ui.heading(egui::RichText::new("ZipFox").color(ORANGE).strong());
                    ui.small("Safe archives, no surprises");
                });
                ui.separator();
                let has = self.archive.is_some() && !self.busy;
                let sel = self.selected.is_some() && !self.busy;
                if ui.add_enabled(!self.busy, egui::Button::new("＋\nAdd")).on_hover_text("Add files to a new archive").clicked() { self.act_add(); }
                if ui.add_enabled(has, egui::Button::new("⬇\nExtract")).on_hover_text("Extract safely to a folder").clicked() { self.act_extract(); }
                if ui.add_enabled(has, egui::Button::new("✓\nTest")).on_hover_text("Verify every entry").clicked() { self.act_test(); }
                if ui.add_enabled(has, egui::Button::new("⧉\nCopy")).on_hover_text("Copy selected entry name").clicked() { self.act_copy(ctx); }
                if ui.add_enabled(sel, egui::Button::new("➜\nMove")).on_hover_text("Rename / move selected entry").clicked() { self.act_move(); }
                if ui.add_enabled(sel, egui::Button::new("🗑\nDelete")).on_hover_text("Delete selected entry").clicked() { self.confirm_delete = true; }
                if ui.add_enabled(has, egui::Button::new("ⓘ\nInfo")).on_hover_text("Archive information").clicked() { self.show_info = true; }
                ui.separator();
                if ui.add_enabled(!self.busy, egui::Button::new("Open archive")).clicked() { self.act_open(); }
                ui.selectable_value(&mut self.tab, Tab::Browse, "Browse");
                ui.selectable_value(&mut self.tab, Tab::Create, "Create");
            });
            // Address bar, like a file manager.
            ui.horizontal(|ui| {
                ui.label("Archive:");
                let path = self.archive.as_ref().map(|a| a.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "— none open —".into());
                ui.add(egui::TextEdit::singleline(&mut path.clone()).desired_width(560.0).interactive(false));
                if ui.add_enabled(!self.busy && self.archive.is_some(), egui::Button::new("★ Favorite")).clicked() {
                    if let Some(a) = self.archive.clone() {
                        if !self.favorites.contains(&a) {
                            self.favorites.push(a);
                            self.status = match save_favorites(&self.favorites) {
                                Ok(()) => "Added to Favorites.".into(),
                                Err(e) => format!("Could not save Favorites: {e}"),
                            };
                        }
                    }
                }
            });
        });

        // ---- Dialogs ----
        if self.confirm_delete {
            egui::Window::new("Delete entry").collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label(format!("Delete '{}' from the archive?", self.selected.clone().unwrap_or_default()));
                ui.label("The archive is rebuilt safely; the original stays if anything fails.");
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.busy, egui::Button::new("Delete")).clicked() { self.confirm_delete = false; self.edit_selected(None); }
                    if ui.button("Cancel").clicked() { self.confirm_delete = false; }
                });
            });
        }
        if self.show_info {
            let mut open = true;
            egui::Window::new("Archive info").open(&mut open).show(ctx, |ui| {
                if let Some(a) = &self.archive {
                    let total: u64 = self.entries.iter().map(|e| e.size).sum();
                    let packed: u64 = self.entries.iter().map(|e| e.compressed).sum();
                    ui.label(format!("File: {}", a.display()));
                    ui.label(format!("Entries: {}", self.entries.len()));
                    ui.label(format!("Unpacked: {}", human(total)));
                    if kind_of(a).ok() == Some(Kind::Tar) {
                        ui.label("Packed: same as unpacked (TAR is uncompressed)");
                    } else if packed > 0 {
                        ui.label(format!("Packed (entries): {}", human(packed)));
                    }
                    if let Ok(meta) = std::fs::metadata(a) {
                        ui.label(format!("Archive size: {}", human(meta.len())));
                    }
                    if let Some(sel) = &self.selected { ui.label(format!("Selected: {sel}")); }
                }
            });
            self.show_info = open;
        }
        if self.show_about {
            let mut open = true;
            egui::Window::new("About ZipFox").open(&mut open).show(ctx, |ui| {
                ui.heading(egui::RichText::new("ZipFox").color(ORANGE));
                ui.label("A safe, offline desktop archive manager for Windows and Linux.");
                ui.label("ZIP · 7Z · TAR · TAR.GZ, AES-256 encrypted 7Z, GUI and CLI.");
                ui.label("Open source, MIT license. No ads, no telemetry.");
            });
            self.show_about = open;
        }
        if self.show_safety {
            let mut open = true;
            egui::Window::new("Safety model").open(&mut open).show(ctx, |ui| {
                ui.label("Extraction refuses absolute paths, '..' escapes, links,");
                ui.label("devices, duplicate names, silent overwrites and");
                ui.label("decompression bombs — checked before any byte is written.");
            });
            self.show_safety = open;
        }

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
        if kind_of(&archive).ok() == Some(Kind::SevenZ) {
            ui.horizontal(|ui| {
                ui.label("7Z password (for extract / test / edit):");
                ui.add(
                    egui::TextEdit::singleline(&mut self.archive_password)
                        .password(true)
                        .hint_text("only needed if encrypted"),
                );
            });
        }
        ui.separator();
        let search = self.search.to_lowercase();
        let mut rows: Vec<Entry> = self.entries.iter()
            .filter(|e| search.is_empty() || e.name.to_lowercase().contains(&search))
            .cloned().collect();
        if self.sort_by_size { rows.sort_by(|a, b| b.size.cmp(&a.size)); }
        else { rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())); }
        if self.folders_first { rows.sort_by_key(|e| !e.is_dir); }
        let is_tar = kind_of(&archive).ok() == Some(Kind::Tar);
        let show_packed = self.show_packed;
        let mut clicked: Option<String> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("entries").striped(true).num_columns(3).show(ui, |ui| {
                ui.strong("Name");
                ui.strong("Size");
                if show_packed {
                    ui.strong(if is_tar { "Packed (= size, TAR)" } else { "Packed" });
                }
                ui.end_row();
                for e in &rows {
                    let label = format!("{}{}", if e.is_dir { "📁 " } else { "📄 " }, e.name);
                    let is_sel = self.selected.as_deref() == Some(e.name.as_str());
                    if ui.selectable_label(is_sel, label).clicked() {
                        clicked = Some(e.name.clone());
                    }
                    ui.label(human(e.size));
                    if show_packed {
                        ui.label(if e.compressed > 0 { human(e.compressed) } else { "—".into() });
                    }
                    ui.end_row();
                }
            });
        });
        if let Some(name) = clicked {
            self.status = format!("Selected: {name}");
            self.selected = Some(name);
        }
    }

    fn create_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Create archive");
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.busy, egui::Button::new("Add files")).clicked() {
                if let Some(files) = rfd::FileDialog::new().pick_files() {
                    self.add_to_queue(files);
                }
            }
            if ui.add_enabled(!self.busy, egui::Button::new("Add folder")).clicked() {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    self.add_to_queue(vec![folder]);
                }
            }
            if ui.add_enabled(!self.busy, egui::Button::new("Clear")).clicked() {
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
            for (id, label) in [("zip", "ZIP"), ("7z", "7Z"), ("tar", "TAR"), ("tar.gz", "TAR.GZ")] {
                ui.selectable_value(&mut self.format, id.to_string(), label);
            }
            ui.separator();
            ui.label("Level:");
            // TAR is uncompressed: the level slider does not apply.
            ui.add_enabled(
                self.format != "tar",
                egui::Slider::new(&mut self.level, 0..=9),
            );
            if self.format == "tar" {
                ui.small("(TAR is uncompressed)");
            }
        });
        // Encryption exists for 7Z only; clear it for other formats so
        // it can never be silently ignored.
        if self.format != "7z" && self.encrypt {
            self.encrypt = false;
            self.password.clear();
        }
        ui.horizontal(|ui| {
            ui.add_enabled(
                self.format == "7z",
                egui::Checkbox::new(&mut self.encrypt, "AES-256 encrypt"),
            );
            if self.format != "7z" {
                ui.small("(encryption is available for 7Z only)");
            } else if self.encrypt {
                ui.add(
                    egui::TextEdit::singleline(&mut self.password)
                        .password(true)
                        .hint_text("Password"),
                );
            }
        });
        let ready = !self.busy
            && !self.queue.is_empty()
            && (!self.encrypt || !self.password.is_empty());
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
                // The save picker already confirmed any overwrite.
                args.push("--force".into());
                let password = if self.encrypt && self.format == "7z" {
                    args.push("--encrypt".into());
                    Some(std::mem::take(&mut self.password))
                } else {
                    None
                };
                self.encrypt = false;
                let done = format!("Created {}", out.display());
                // Password env is set only inside the job and removed
                // afterwards; the queue clears when packing succeeds.
                self.run_cli_pw(args, done, password, true);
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
