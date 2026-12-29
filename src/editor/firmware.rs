//! The Firmware page: puts MiniBoard's firmware on the board, starting from a stock board.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use eframe::egui::{self, Color32, RichText, Vec2};

use super::{ERROR, HINT, dot, pick_file};
use crate::board::PROTOCOL_VERSION;
use crate::flash::{self, Firmware, Found};

// Empty when the firmware wasn't built before the program; a file can be chosen instead.
const BUILT_IN: &str = include_str!(concat!(env!("OUT_DIR"), "/firmware.hex"));
const HEX_FILTER: &str = "Firmware (*.hex)\0*.hex\0All files\0*.*\0\0";

const GOOD: Color32 = Color32::from_rgb(90, 200, 120);
const WAITING: Color32 = Color32::from_rgb(255, 180, 60);
const IDLE: Color32 = Color32::from_gray(110);

/// What the watcher and the flashing thread report to the page.
#[derive(Clone, Default)]
struct Status {
    found: Found,
    busy: bool,
    step: String,
    progress: Option<f32>,
    outcome: Option<Result<String, String>>,
}

pub struct FirmwarePage {
    status: Arc<Mutex<Status>>,
    /// Whether the page is on screen; the board is only looked for while it is.
    visible: Arc<AtomicBool>,
    watching: bool,
    firmware: Result<Arc<Firmware>, String>,
    source: String,
    built_in: bool,
    /// Set when closing the window was refused because flashing was under way.
    close_refused: bool,
}

impl FirmwarePage {
    pub fn new() -> FirmwarePage {
        let mut page = FirmwarePage {
            status: Arc::default(),
            visible: Arc::default(),
            watching: false,
            firmware: Err(String::new()),
            source: String::new(),
            built_in: false,
            close_refused: false,
        };
        page.use_built_in();
        page
    }

    /// True while firmware is being written; the window must stay open until it's done.
    pub fn busy(&self) -> bool {
        lock(&self.status).busy
    }

    pub fn refuse_close(&mut self) {
        self.close_refused = true;
    }

    /// Called every frame, so the watcher only runs while the page is showing.
    pub fn set_visible(&mut self, visible: bool, ctx: &egui::Context) {
        self.visible.store(visible, Ordering::Relaxed);
        if visible && !self.watching {
            self.watching = true;
            let (status, visible, ctx) = (
                Arc::clone(&self.status),
                Arc::clone(&self.visible),
                ctx.clone(),
            );
            thread::spawn(move || watch(&status, &visible, &ctx));
        }
    }

    fn use_built_in(&mut self) {
        self.built_in = true;
        self.source = format!("Built in, protocol version {PROTOCOL_VERSION}");
        self.firmware = if BUILT_IN.trim().is_empty() {
            Err("This copy of MiniBoard was built without firmware. Choose a .hex file.".into())
        } else {
            Firmware::from_hex(BUILT_IN).map(Arc::new)
        };
    }

    fn choose_file(&mut self) {
        let Some(path) = pick_file(HEX_FILTER) else {
            return;
        };
        self.built_in = false;
        self.source = std::path::Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        self.firmware = std::fs::read_to_string(&path)
            .map_err(|e| format!("Firmware: could not read the file ({e})."))
            .and_then(|text| Firmware::from_hex(&text))
            .map(Arc::new);
    }

    fn start(&mut self, ctx: &egui::Context) {
        let Ok(firmware) = &self.firmware else { return };
        let (firmware, status, ctx) = (Arc::clone(firmware), Arc::clone(&self.status), ctx.clone());
        {
            let mut status = lock(&status);
            status.busy = true;
            status.outcome = None;
            status.step.clear();
        }
        self.close_refused = false;
        thread::spawn(move || {
            let outcome = {
                // The running copy would otherwise reach for the board meanwhile.
                let _flashing = flash::begin();
                flash_board(&status, &ctx, &firmware)
            };
            let found = flash::find();
            let mut status = lock(&status);
            status.busy = false;
            status.progress = None;
            status.found = found;
            status.outcome = Some(outcome);
            ctx.request_repaint();
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let status = lock(&self.status).clone();
        let ctx = ui.ctx().clone();
        ui.heading("Firmware");
        ui.label(
            RichText::new(
                "Puts MiniBoard's firmware on the board. Do it once for a new board, \
                 and again when MiniBoard says the board needs new firmware.",
            )
            .color(HINT),
        );
        ui.add_space(18.0);
        self.board_section(ui, &status);
        ui.add_space(14.0);
        self.firmware_section(ui, status.busy);
        ui.add_space(20.0);

        let ready = !status.busy
            && self.firmware.is_ok()
            && matches!(status.found, Found::MiniBoard | Found::Bootloader);
        let flash = egui::Button::new(RichText::new("Flash").strong().size(16.0))
            .min_size(Vec2::new(160.0, 34.0));
        if ui.add_enabled(ready, flash).clicked() {
            self.start(&ctx);
        }
        ui.add_space(12.0);
        if status.busy {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new());
                ui.label(&status.step);
            });
            if let Some(done) = status.progress {
                ui.add(egui::ProgressBar::new(done).show_percentage());
            }
            if self.close_refused {
                ui.label(RichText::new("The window closes once flashing is done.").color(WAITING));
            }
        } else {
            match &status.outcome {
                Some(Ok(text)) => {
                    ui.label(RichText::new(text).color(GOOD));
                }
                Some(Err(text)) => {
                    ui.label(RichText::new(text).color(ERROR));
                }
                None => {}
            }
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.label(
                RichText::new(
                    "Flashing replaces the firmware the board came with, which can't be put \
                     back. A flash that fails can always be tried again.",
                )
                .small()
                .color(HINT),
            );
        });
    }

    fn board_section(&self, ui: &mut egui::Ui, status: &Status) {
        let (color, title, hint) = match status.found {
            Found::Nothing => (IDLE, "No board found", "Plug in your MiniBoard."),
            Found::MiniBoard => (
                GOOD,
                "Found, running MiniBoard firmware",
                "Ready. It restarts into flashing mode by itself.",
            ),
            Found::OtherFirmware => (
                WAITING,
                "Found, running other firmware",
                "To flash it, unplug it, then plug it back in while holding the top-left \
                 button. Let go after a second; its lights stay off.",
            ),
            Found::Bootloader => (GOOD, "Found, in flashing mode", "Ready to flash."),
        };
        ui.label(RichText::new("Board").strong());
        ui.horizontal(|ui| {
            dot(ui, color);
            ui.label(title);
        });
        ui.label(RichText::new(hint).color(HINT));
    }

    fn firmware_section(&mut self, ui: &mut egui::Ui, busy: bool) {
        ui.label(RichText::new("Firmware to flash").strong());
        match &self.firmware {
            Ok(firmware) => {
                ui.horizontal(|ui| {
                    dot(ui, GOOD);
                    ui.label(&self.source);
                    ui.label(
                        RichText::new(format!("{:.1} KB", firmware.size() as f32 / 1024.0))
                            .color(HINT),
                    );
                });
            }
            Err(e) => {
                ui.horizontal(|ui| {
                    dot(ui, ERROR);
                    ui.label(&self.source);
                });
                ui.label(RichText::new(e).color(ERROR));
            }
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new("Choose a file…"))
                .on_hover_text("For firmware you built yourself.")
                .clicked()
            {
                self.choose_file();
            }
            if !self.built_in
                && ui
                    .add_enabled(!busy, egui::Button::new("Use the built-in firmware"))
                    .clicked()
            {
                self.use_built_in();
            }
        });
    }
}

fn lock(status: &Mutex<Status>) -> MutexGuard<'_, Status> {
    status.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps `found` up to date while the page shows and nothing is being flashed.
fn watch(status: &Mutex<Status>, visible: &AtomicBool, ctx: &egui::Context) {
    loop {
        if visible.load(Ordering::Relaxed) && !lock(status).busy {
            let found = flash::find();
            let mut status = lock(status);
            if status.found != found && !status.busy {
                status.found = found;
                ctx.request_repaint();
            }
        }
        thread::sleep(Duration::from_millis(500));
    }
}

/// Sends the board to flashing mode if needed, writes the firmware and waits for it to start.
fn flash_board(
    status: &Mutex<Status>,
    ctx: &egui::Context,
    firmware: &Firmware,
) -> Result<String, String> {
    let step = |text: &str, progress: Option<f32>| {
        let mut status = lock(status);
        status.step = text.to_string();
        status.progress = progress;
        ctx.request_repaint();
    };
    match flash::find() {
        Found::Bootloader => {}
        Found::MiniBoard => {
            step("Restarting the board into flashing mode…", None);
            flash::enter_bootloader()?;
            lock(status).found = Found::Bootloader;
        }
        _ => {
            return Err(
                "The board isn't in flashing mode. Unplug it, then plug it back in while \
                 holding the top-left button."
                    .into(),
            );
        }
    }
    step("Writing the firmware…", Some(0.0));
    flash::write(firmware, |done| step("Writing the firmware…", Some(done)))?;
    step("Starting the new firmware…", None);
    Ok(
        if flash::wait_for(Found::MiniBoard, Duration::from_secs(15)) {
            "Done. Your MiniBoard is ready, and lights up while MiniBoard is running.".into()
        } else {
            "The firmware is written. If the board doesn't come back, unplug it and plug it \
             back in."
                .into()
        },
    )
}
