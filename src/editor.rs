//! The settings window: layers, what each button does on tap and hold, lighting, light
//! shows and the firmware.
//!
//! It edits the settings file through `config::Settings` and saves it in one step; the
//! running copy notices the change and uses the new settings straight away.

mod firmware;
mod general;
mod lighting;
mod record;
mod shows;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{
    self, Color32, CornerRadius, IconData, Modal, RichText, Stroke, Vec2, ViewportBuilder,
    ViewportCommand,
};
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup};
use eframe::wgpu::{DeviceDescriptor, MemoryHints};
use windows_sys::Win32::Foundation::{CloseHandle, HWND};
use windows_sys::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_NOCHANGEDIR, OFN_NODEREFERENCELINKS,
    OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsIconic, PostMessageW, SW_RESTORE, SetForegroundWindow, ShowWindow, WM_CLOSE,
};

use crate::actions::wide;
use crate::board::{BUTTON_COUNT, Rgb};
use crate::config::{
    self, ActionSettings, ActionType, ButtonSettings, LayerSettings, LayerTarget, Settings,
};
use crate::effects;
use crate::{tray, updates};
use firmware::FirmwarePage;
use record::{Recorded, Recorder};
use shows::ShowsPage;

const TITLE: &str = "MiniBoard settings";
// Set by a second "miniboard settings firmware" to turn the open window to the Firmware page.
const SHOW_FIRMWARE_EVENT: &str = "Local\\MiniBoardSettingsShowFirmware";
const ICON: &[u8] = include_bytes!("../assets/miniboard-64.rgba");
const UPDATE_POLL: std::time::Duration = std::time::Duration::from_secs(30);
const UPDATE_FILL: Color32 = Color32::from_rgb(28, 58, 96);
/// The version the running copy can update to, shown in a banner.
static UPDATE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
const BUTTON_TITLES: [&str; BUTTON_COUNT] = [
    "Top left",
    "Top middle",
    "Top right",
    "Middle left",
    "Centre",
    "Middle right",
    "Bottom left",
    "Bottom middle",
    "Bottom right",
];
/// Colours offered to new layers, in turn.
const NEW_LAYER_COLORS: [Rgb; 6] = [
    [255, 170, 0],
    [0, 200, 200],
    [170, 80, 255],
    [255, 60, 60],
    [120, 220, 0],
    [255, 255, 255],
];
/// How much of a text its suggested label shows.
const TEXT_LABEL_LENGTH: usize = 16;
const TILE: Vec2 = Vec2::new(116.0, 68.0);
/// Tall enough for every built-in light show and a dozen more without scrolling.
pub(crate) const SHOW_LIST_HEIGHT: f32 = 460.0;
const EMPTY: Color32 = Color32::from_gray(36);
const ASSIGNED: Color32 = Color32::from_gray(56);
pub(crate) const ERROR: Color32 = Color32::from_rgb(255, 110, 110);
pub(crate) const HINT: Color32 = Color32::from_gray(150);

/// The window's pages, in the order of their tabs.
#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Buttons,
    Lighting,
    LightShows,
    General,
    Firmware,
}

impl Page {
    const ALL: [Page; 5] = [
        Page::Buttons,
        Page::Lighting,
        Page::LightShows,
        Page::General,
        Page::Firmware,
    ];

    fn title(self) -> &'static str {
        match self {
            Page::Buttons => "Buttons",
            Page::Lighting => "Lighting",
            Page::LightShows => "Light shows",
            Page::General => "General",
            Page::Firmware => "Firmware",
        }
    }
}

static SHOW_FIRMWARE: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Tap,
    Hold,
}

struct Editor {
    page: Page,
    firmware: FirmwarePage,
    shows: ShowsPage,
    /// As last saved, to tell whether there are changes.
    saved: Settings,
    settings: Settings,
    layer: usize,
    button: usize,
    recording: Option<(Part, Recorder)>,
    /// A layer whose name is being typed, and the name it had, to follow the rename.
    renaming: Option<(usize, String)>,
    status: Option<(String, bool)>,
    asking_to_close: bool,
    closing: bool,
}

/// Asks an open settings window to close, as its close button does: it still asks about
/// unsaved changes and waits out a flash. False when none is open.
pub fn close_open() -> bool {
    let open = find_open();
    if open.is_null() {
        return false;
    }
    unsafe { PostMessageW(open, WM_CLOSE, 0, 0) };
    true
}

/// Whether a settings window is open.
pub fn is_open() -> bool {
    !find_open().is_null()
}

fn find_open() -> HWND {
    let title = wide(TITLE);
    unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) }
}

/// Opens the settings window on `page` and returns when it is closed. One window at a
/// time: when it is already open, it comes to the front instead.
pub fn run(page: Page) -> Result<(), String> {
    let title = wide(TITLE);
    let open = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if !open.is_null() {
        if page == Page::Firmware {
            let name = wide(SHOW_FIRMWARE_EVENT);
            unsafe {
                let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
                if !event.is_null() {
                    SetEvent(event);
                    CloseHandle(event);
                }
            }
        }
        unsafe {
            if IsIconic(open) != 0 {
                ShowWindow(open, SW_RESTORE);
            }
            SetForegroundWindow(open);
        }
        return Ok(());
    }

    // A first start writes the defaults, as the tray program does.
    config::ensure_exists()?;
    let (settings, problem) = match config::load_settings() {
        Ok(settings) => (settings, None),
        Err(e) => (
            Settings::defaults(),
            Some(format!(
                "{e} The default settings are shown instead. Saving replaces the file, and keeps the old one as config-unreadable.toml."
            )),
        ),
    };
    let icon = IconData {
        rgba: ICON.to_vec(),
        width: 64,
        height: 64,
    };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size([800.0, 600.0])
            .with_min_inner_size([760.0, 560.0])
            .with_icon(Arc::new(icon)),
        centered: true,
        wgpu_options: small_memory(),
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            listen_for_firmware_page(&cc.egui_ctx);
            watch_for_update(&cc.egui_ctx);
            Ok(Box::new(Editor {
                page,
                firmware: FirmwarePage::new(),
                shows: ShowsPage::new(),
                saved: settings.clone(),
                settings,
                layer: 0,
                button: 1,
                recording: None,
                renaming: None,
                status: problem.map(|p| (p, true)),
                asking_to_close: false,
                closing: false,
            }))
        }),
    )
    .map_err(|e| format!("Settings window: could not open ({e})."))
}

impl eframe::App for Editor {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if SHOW_FIRMWARE.swap(false, Ordering::Relaxed) {
            self.go_to(Page::Firmware);
        }
        self.firmware.set_visible(self.page == Page::Firmware, &ctx);
        self.record_keys();
        self.confirm_close(&ctx);

        let update = UPDATE.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(version) = update {
            egui::Panel::top("update")
                .frame(
                    egui::Frame::side_top_panel(ui.style())
                        .fill(UPDATE_FILL)
                        .inner_margin(egui::Margin::symmetric(12, 8)),
                )
                .show(ui, |ui| self.update_banner(ui, &version));
        }
        egui::Panel::top("pages")
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ui, |ui| self.page_tabs(ui));
        if self.page != Page::Firmware {
            egui::Panel::bottom("actions")
                .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(12))
                .show(ui, |ui| self.save_bar(ui));
        }
        match self.page {
            Page::Buttons => self.buttons_page(ui),
            Page::Lighting => {
                egui::CentralPanel::default()
                    .frame(egui::Frame::central_panel(ui.style()).inner_margin(22))
                    .show(ui, |ui| {
                        scroll(ui, |ui| lighting::show(ui, &mut self.settings));
                    });
            }
            Page::LightShows => self.shows.show(ui, &mut self.settings, &mut self.status),
            Page::General => {
                egui::CentralPanel::default()
                    .frame(egui::Frame::central_panel(ui.style()).inner_margin(22))
                    .show(ui, |ui| {
                        scroll(ui, |ui| {
                            if general::show(ui, &mut self.settings, &mut self.status) {
                                self.settings_replaced();
                            }
                        });
                    });
            }
            Page::Firmware => {
                egui::CentralPanel::default()
                    .frame(egui::Frame::central_panel(ui.style()).inner_margin(22))
                    .show(ui, |ui| self.firmware.show(ui));
            }
        }
    }
}

impl Editor {
    fn update_banner(&mut self, ui: &mut egui::Ui, version: &str) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("MiniBoard {version} is available.")).strong());
            ui.add_space(8.0);
            if ui.button("Install and restart").clicked()
                && let Err(e) = tray::request_update_install()
            {
                self.status = Some((e, true));
            }
            ui.hyperlink_to("What's new", updates::RELEASES);
        });
    }

    fn page_tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for page in Page::ALL {
                let text = RichText::new(page.title()).size(15.0);
                if ui.selectable_label(self.page == page, text).clicked() {
                    self.go_to(page);
                }
                ui.add_space(6.0);
            }
        });
    }

    fn go_to(&mut self, page: Page) {
        if self.page == Page::LightShows && page != Page::LightShows {
            self.shows.leave();
        }
        self.finish_renames();
        self.page = page;
        self.recording = None;
    }

    fn buttons_page(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("layers")
            .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(12))
            .show(ui, |ui| self.layer_tabs(ui));
        egui::Panel::right("button")
            .resizable(false)
            .exact_size(330.0)
            .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(14))
            .show(ui, |ui| scroll(ui, |ui| self.button_editor(ui)));
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(ui.style()).inner_margin(16))
            .show(ui, |ui| {
                scroll(ui, |ui| {
                    self.layer_settings(ui);
                    ui.add_space(14.0);
                    self.grid(ui);
                });
            });
    }

    fn dirty(&self) -> bool {
        self.settings != self.saved
    }

    fn layer_tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Layers").strong());
            ui.add_space(6.0);
            for (i, layer) in self.settings.layers.iter().enumerate() {
                dot(ui, color(layer.color));
                let name = if layer.name.trim().is_empty() {
                    "(no name)"
                } else {
                    layer.name.as_str()
                };
                if ui.selectable_label(i == self.layer, name).clicked() {
                    self.layer = i;
                    self.recording = None;
                }
                ui.add_space(4.0);
            }
            if ui.button("+ Add layer").clicked() {
                let n = self.settings.layers.len();
                self.settings.layers.push(LayerSettings::new(
                    format!("Layer {}", n + 1),
                    NEW_LAYER_COLORS[n % NEW_LAYER_COLORS.len()],
                ));
                self.layer = n;
            }
        });
    }

    fn layer_settings(&mut self, ui: &mut egui::Ui) {
        let count = self.settings.layers.len();
        let mut remove = false;
        let mut swap = None;
        let mut renamed = false;
        let layer = &mut self.settings.layers[self.layer];
        ui.horizontal(|ui| {
            ui.label("Name");
            let response = ui.add(egui::TextEdit::singleline(&mut layer.name).desired_width(140.0));
            // A name left empty is still being changed, so what it was before stays known.
            let unfinished = matches!(&self.renaming, Some((i, _)) if *i == self.layer);
            if response.gained_focus() && !unfinished {
                self.renaming = Some((self.layer, layer.name.clone()));
            }
            renamed = response.lost_focus();
            ui.add_space(8.0);
            ui.label("Colour");
            ui.color_edit_button_srgb(&mut layer.color);
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.layer > 0, egui::Button::new("Move left"))
                .clicked()
            {
                swap = Some(self.layer - 1);
            }
            if ui
                .add_enabled(self.layer + 1 < count, egui::Button::new("Move right"))
                .clicked()
            {
                swap = Some(self.layer + 1);
            }
            if ui
                .add_enabled(count > 1, egui::Button::new("Delete layer"))
                .on_hover_text("Undo changes brings it back until you save.")
                .clicked()
            {
                remove = true;
            }
        });
        if renamed || swap.is_some() || remove {
            self.finish_layer_rename();
        }
        if let Some(other) = swap {
            self.renaming = None;
            self.settings.layers.swap(self.layer, other);
            self.layer = other;
        }
        if remove {
            self.renaming = None;
            self.settings.layers.remove(self.layer);
            self.layer = self.layer.min(self.settings.layers.len() - 1);
        }
    }

    fn finish_renames(&mut self) {
        self.finish_layer_rename();
        self.shows.finish_rename(&mut self.settings);
    }

    fn finish_layer_rename(&mut self) {
        let Some((layer, old)) = self.renaming.clone() else {
            return;
        };
        let Some(new) = self.settings.layers.get(layer).map(|l| l.name.clone()) else {
            self.renaming = None;
            return;
        };
        if !new.trim().is_empty() {
            self.rename_layer_references(&old, &new);
            self.renaming = None;
        }
    }

    /// Keeps the selections valid after the settings were swapped for others.
    fn settings_replaced(&mut self) {
        self.layer = self.layer.min(self.settings.layers.len() - 1);
        self.renaming = None;
        self.recording = None;
        self.shows.forget_rename();
    }

    /// Points actions that went to layer `old` at its new name, unless another layer still
    /// has the old one.
    fn rename_layer_references(&mut self, old: &str, new: &str) {
        let (old, new) = (old.trim(), new.trim());
        let same = |name: &str| name.trim().eq_ignore_ascii_case(old);
        if old.is_empty() || same(new) || self.settings.layers.iter().any(|l| same(&l.name)) {
            return;
        }
        let actions = self
            .settings
            .layers
            .iter_mut()
            .flat_map(|l| l.buttons.iter_mut())
            .flat_map(|b| [&mut b.tap, &mut b.hold]);
        for action in actions {
            if action.kind == ActionType::Layer && same(&action.value) {
                if action.label.trim() == old {
                    action.label = new.to_string();
                }
                action.value = new.to_string();
            }
        }
    }

    /// The nine buttons as on the board; click one to edit it.
    fn grid(&mut self, ui: &mut egui::Ui) {
        let layer = &self.settings.layers[self.layer];
        let accent = color(layer.color);
        let mut clicked = None;
        egui::Grid::new("buttons")
            .spacing([8.0, 8.0])
            .show(ui, |ui| {
                for (i, button) in layer.buttons.iter().enumerate() {
                    let text = tile_text(&button.tap, &button.hold);
                    // Buttons that switch layer stand out in the layer's colour, as on the board.
                    let fill = if navigates(button) {
                        accent.gamma_multiply(0.35)
                    } else if text.is_empty() {
                        EMPTY
                    } else {
                        ASSIGNED
                    };
                    let stroke = if i == self.button {
                        Stroke::new(2.0, accent)
                    } else {
                        Stroke::NONE
                    };
                    let tile = egui::Button::new(text)
                        .min_size(TILE)
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(8));
                    if ui.add_sized(TILE, tile).clicked() {
                        clicked = Some(i);
                    }
                    if i % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
        if let Some(i) = clicked {
            self.button = i;
            self.recording = None;
        }
    }

    fn button_editor(&mut self, ui: &mut egui::Ui) {
        let hold_ms = self.settings.hold_ms;
        ui.heading(BUTTON_TITLES[self.button]);
        ui.add_space(10.0);
        ui.label(RichText::new("Tap").strong());
        self.action_editor(ui, Part::Tap);
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(RichText::new("Hold").strong());
        ui.label(
            RichText::new(format!(
                "Runs when the button is held for {hold_ms} ms. A button with a hold \
                 action does its tap when let go, instead of when pressed."
            ))
            .color(HINT),
        );
        ui.add_space(4.0);
        self.action_editor(ui, Part::Hold);
    }

    fn action_editor(&mut self, ui: &mut egui::Ui, part: Part) {
        let free_key = self.free_key();
        let shows = self.settings.shows.clone();
        let show_names = effects::all_names(&shows);
        let layer_names: Vec<String> = self
            .settings
            .layers
            .iter()
            .map(|l| l.name.clone())
            .collect();
        let recording = matches!(&self.recording, Some((p, _)) if *p == part);
        let mut start_recording = false;
        let button = &mut self.settings.layers[self.layer].buttons[self.button];
        let has_hold = button.hold.kind != ActionType::Nothing;
        let action = match part {
            Part::Tap => &mut button.tap,
            Part::Hold => &mut button.hold,
        };
        let id = (self.layer, self.button, part == Part::Tap);

        let before = action.kind;
        egui::ComboBox::from_id_salt(("type", id))
            .width(240.0)
            .selected_text(action.kind.title())
            .show_ui(ui, |ui| {
                for kind in ActionType::ALL {
                    ui.selectable_value(&mut action.kind, kind, kind.title());
                }
            });
        if action.kind != before {
            // Layer switching and number mode work straight away; the others need a value.
            let ready = matches!(action.kind, ActionType::Layer | ActionType::Numbers);
            action.args.clear();
            action.keep_down = false;
            action.value = match action.kind {
                ActionType::Layer => config::NEXT_LAYER.into(),
                _ => String::new(),
            };
            action.label = if ready {
                suggested_label(action.kind, &action.value)
            } else {
                String::new()
            };
        }
        if action.kind == ActionType::Nothing {
            return;
        }

        ui.add_space(6.0);
        let old_value = action.value.clone();
        match action.kind {
            ActionType::Keys => {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut action.value)
                            .hint_text("Ctrl+Shift+F10")
                            .desired_width(110.0),
                    );
                    let record = if recording { "Press keys…" } else { "Record" };
                    if ui
                        .selectable_label(recording, record)
                        .on_hover_text("Press the keys to use. Esc cancels.")
                        .clicked()
                    {
                        start_recording = true;
                    }
                    if let Some(key) = &free_key
                        && ui
                            .button("Free F-key")
                            .on_hover_text(
                                "F13 to F24 are on no keyboard, so they clash with nothing. \
                                 Good for hotkeys in other apps.",
                            )
                            .clicked()
                    {
                        action.value = key.clone();
                    }
                });
                if part == Part::Tap && (!has_hold || action.keep_down) {
                    ui.checkbox(&mut action.keep_down, "Keep the keys down while held")
                        .on_hover_text(
                            "For push-to-talk and games. Other keys are pressed and let go at \
                             once.",
                        );
                }
                if action.keep_down && has_hold {
                    ui.label(
                        RichText::new(
                            "A button with a hold action can't also keep keys down. Untick this, \
                             or set Hold to Nothing.",
                        )
                        .small()
                        .color(ERROR),
                    );
                }
            }
            ActionType::Text => {
                ui.add(
                    egui::TextEdit::multiline(&mut action.value)
                        .hint_text("Text to type")
                        .desired_rows(3)
                        .desired_width(270.0),
                );
                ui.label(
                    RichText::new(
                        "Typed wherever the cursor is. Don't put passwords here: the settings \
                         file isn't encrypted.",
                    )
                    .small()
                    .color(HINT),
                );
            }
            ActionType::Run | ActionType::Note => {
                let note = action.kind == ActionType::Note;
                ui.horizontal(|ui| {
                    let hint = if note {
                        r"C:\notes.txt"
                    } else {
                        "calc.exe, a file or https://…"
                    };
                    ui.add(
                        egui::TextEdit::singleline(&mut action.value)
                            .hint_text(hint)
                            .desired_width(200.0),
                    );
                    if ui.button("Browse…").clicked()
                        && let Some(path) = browse(note)
                    {
                        action.value = path;
                    }
                });
                if !note {
                    ui.horizontal(|ui| {
                        ui.label("Arguments");
                        ui.add(
                            egui::TextEdit::singleline(&mut action.args)
                                .hint_text("Optional")
                                .desired_width(180.0),
                        )
                        .on_hover_text(
                            "What the program is started with, such as a file to open. Put \
                             quotes around a path with spaces.",
                        );
                    });
                }
                if note {
                    ui.label(
                        RichText::new(
                            "Opens the file; pressing again saves and closes it, and only it. \
                             A missing file is created.",
                        )
                        .small()
                        .color(HINT),
                    );
                }
            }
            ActionType::Effect => {
                egui::ComboBox::from_id_salt(("effect", id))
                    .height(SHOW_LIST_HEIGHT)
                    .width(240.0)
                    .selected_text(show_title(&action.value))
                    .show_ui(ui, |ui| {
                        for name in &show_names {
                            ui.selectable_value(&mut action.value, name.clone(), show_title(name));
                        }
                    });
            }
            ActionType::Layer => {
                egui::ComboBox::from_id_salt(("layer", id))
                    .width(240.0)
                    .selected_text(LayerTarget::title(&action.value))
                    .show_ui(ui, |ui| {
                        for choice in LayerTarget::choices(&layer_names) {
                            let title = LayerTarget::title(&choice);
                            ui.selectable_value(&mut action.value, choice, title);
                        }
                    });
            }
            ActionType::Numbers => {
                ui.label(
                    RichText::new(
                        "The buttons type 1 to 9, laid out like a number pad. Hold this \
                         button again to leave.",
                    )
                    .small()
                    .color(HINT),
                );
            }
            ActionType::Nothing => {}
        }
        // A label to start from; it is easy to change.
        if action.value != old_value
            && (action.label.is_empty() || action.label == suggested_label(action.kind, &old_value))
        {
            action.label = suggested_label(action.kind, &action.value);
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Label");
            ui.add(
                egui::TextEdit::singleline(&mut action.label)
                    .hint_text("Shown in the layer box")
                    .desired_width(200.0),
            );
        });
        if let Err(e) = action.check(&shows, &layer_names) {
            ui.label(RichText::new(capitalise(&e)).small().color(ERROR));
        }

        if start_recording {
            // The old recorder goes first, since both share one hook.
            self.recording = None;
            if !recording {
                match Recorder::start(ui.ctx()) {
                    Ok(recorder) => self.recording = Some((part, recorder)),
                    Err(e) => self.status = Some((e, true)),
                }
            }
        }
    }

    /// Gives the action the keys once they're recorded.
    fn record_keys(&mut self) {
        let Some((part, recorded)) = self
            .recording
            .as_ref()
            .and_then(|(part, recorder)| Some((*part, recorder.finished()?)))
        else {
            return;
        };
        self.recording = None;
        let combo = match recorded {
            Recorded::Keys(combo) => combo,
            Recorded::Cancelled => return,
            Recorded::Unknown => {
                self.status = Some((
                    "MiniBoard can't press that key; pick another one.".into(),
                    true,
                ));
                return;
            }
        };
        let button = &mut self.settings.layers[self.layer].buttons[self.button];
        let action = match part {
            Part::Tap => &mut button.tap,
            Part::Hold => &mut button.hold,
        };
        if action.label.is_empty() || action.label == action.value {
            action.label = combo.clone();
        }
        action.value = combo;
    }

    /// The lowest of F13-F24 that no button uses yet.
    fn free_key(&self) -> Option<String> {
        let used: Vec<String> = self
            .settings
            .layers
            .iter()
            .flat_map(|l| l.buttons.iter())
            .flat_map(|b| [&b.tap, &b.hold])
            .filter(|a| a.kind == ActionType::Keys)
            .map(|a| a.value.trim().to_ascii_uppercase())
            .collect();
        (13..=24)
            .map(|n| format!("F{n}"))
            .find(|key| !used.contains(key))
    }

    fn save_bar(&mut self, ui: &mut egui::Ui) {
        let dirty = self.dirty();
        // Messages get their own line, so a long one never runs under the buttons.
        match &self.status {
            Some((text, true)) => {
                ui.label(RichText::new(text).color(ERROR));
            }
            Some((text, false)) => {
                ui.label(text);
            }
            None => {}
        }
        ui.horizontal(|ui| {
            if self.status.is_none() && dirty {
                ui.label(RichText::new("Unsaved changes").color(HINT));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(dirty, egui::Button::new(RichText::new("Save").strong()))
                    .clicked()
                {
                    self.save();
                }
                if ui
                    .add_enabled(dirty, egui::Button::new("Undo changes"))
                    .clicked()
                {
                    self.settings = self.saved.clone();
                    self.settings_replaced();
                    self.status = None;
                }
            });
        });
    }

    /// Saves when every action is complete; true when saved.
    fn save(&mut self) -> bool {
        self.finish_renames();
        let result = self
            .settings
            .to_config()
            .and_then(|_| config::save(&self.settings));
        match result {
            Ok(()) => {
                self.saved = self.settings.clone();
                self.status = Some(("Saved. MiniBoard is using the new settings.".into(), false));
                true
            }
            Err(e) => {
                self.status = Some((format!("Not saved. {e}"), true));
                false
            }
        }
    }

    /// Asks before closing with unsaved changes, and waits out a flash under way.
    fn confirm_close(&mut self, ctx: &egui::Context) {
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        if close_requested && self.firmware.busy() {
            // Closing would stop the flash halfway, leaving the board in flashing mode.
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.firmware.refuse_close();
            self.page = Page::Firmware;
            come_forward(ctx);
            return;
        }
        if close_requested && self.dirty() && !self.closing {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.asking_to_close = true;
            come_forward(ctx);
        }
        if !self.asking_to_close {
            return;
        }
        let mut choice = None;
        let modal = Modal::new(egui::Id::unique("close")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.heading("Save your changes?");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Save").strong()).clicked() {
                    choice = Some(true);
                }
                if ui.button("Don't save").clicked() {
                    choice = Some(false);
                }
                if ui.button("Cancel").clicked() {
                    self.asking_to_close = false;
                }
            });
        });
        if modal.should_close() {
            self.asking_to_close = false;
        }
        if let Some(save) = choice {
            self.asking_to_close = false;
            if !save || self.save() {
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
}

/// Shows the window, since a close it refuses may have come from the tray's Quit.
fn come_forward(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
}

/// Asks the running copy now and then whether an update is available, for the banner.
fn watch_for_update(ctx: &egui::Context) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        loop {
            let found = tray::update_available();
            let mut shown = UPDATE.lock().unwrap_or_else(|e| e.into_inner());
            if *shown != found {
                *shown = found;
                ctx.request_repaint();
            }
            drop(shown);
            std::thread::sleep(UPDATE_POLL);
        }
    });
}

/// Waits on a named event, so another start of the window can turn this one to the
/// Firmware page.
fn listen_for_firmware_page(ctx: &egui::Context) {
    let name = wide(SHOW_FIRMWARE_EVENT);
    let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
    if event.is_null() {
        return;
    }
    // A handle isn't Send; the event lives as long as the window, so pass it as a number.
    let (event, ctx) = (event as isize, ctx.clone());
    std::thread::spawn(move || {
        loop {
            if unsafe { WaitForSingleObject(event as _, INFINITE) } != 0 {
                return;
            }
            SHOW_FIRMWARE.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        }
    });
}

/// The text on a tile: the tap label, then the hold label.
fn tile_text(tap: &ActionSettings, hold: &ActionSettings) -> String {
    let label = |a: &ActionSettings| {
        if a.kind == ActionType::Nothing {
            String::new()
        } else if a.label.trim().is_empty() {
            "(no label)".into()
        } else {
            a.label.trim().to_string()
        }
    };
    let (tap, hold) = (label(tap), label(hold));
    match (tap.is_empty(), hold.is_empty()) {
        (_, true) => tap,
        (true, false) => format!("Hold: {hold}"),
        (false, false) => format!("{tap}\nHold: {hold}"),
    }
}

fn suggested_label(kind: ActionType, value: &str) -> String {
    let value = value.trim();
    match kind {
        ActionType::Run | ActionType::Note => {
            let name = value.rsplit(['\\', '/']).next().unwrap_or(value);
            name.rsplit_once('.')
                .map(|(stem, _)| stem)
                .filter(|stem| !stem.is_empty())
                .unwrap_or(name)
                .to_string()
        }
        ActionType::Effect => show_title(value),
        ActionType::Layer => match LayerTarget::title(value).strip_prefix("Go to ") {
            Some(name) => name.to_string(),
            None => LayerTarget::title(value),
        },
        ActionType::Numbers => "123".into(),
        ActionType::Text => value
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(TEXT_LABEL_LENGTH)
            .collect(),
        _ => value.to_string(),
    }
}

/// Whether the button switches layer or starts number mode.
fn navigates(button: &ButtonSettings) -> bool {
    [&button.tap, &button.hold]
        .iter()
        .any(|a| matches!(a.kind, ActionType::Layer | ActionType::Numbers))
}

fn title_case(text: &str) -> String {
    text.split(' ')
        .map(capitalise)
        .collect::<Vec<_>>()
        .join(" ")
}

/// A show's name as shown: built-in ones in title case, others as their maker wrote them.
fn show_title(name: &str) -> String {
    if effects::Kind::ALL.iter().any(|k| k.name() == name) {
        title_case(name)
    } else {
        name.to_string()
    }
}

pub(crate) fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Reserves graphics memory in small pieces; the usual large ones double what the window uses.
fn small_memory() -> WgpuConfiguration {
    let mut options = WgpuConfiguration::default();
    if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_setup {
        let usual = Arc::clone(&setup.device_descriptor);
        setup.device_descriptor = Arc::new(move |adapter| DeviceDescriptor {
            memory_hints: MemoryHints::MemoryUsage,
            ..usual(adapter)
        });
    }
    options
}

/// Lets a page scroll when it's taller than the window.
fn scroll(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, contents);
}

/// A small filled circle in the layer's colour, before its name.
pub(crate) fn dot(ui: &mut egui::Ui, fill: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, fill);
}

pub(crate) fn color(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Windows' file picker; for a note, a new file name can be typed in.
fn browse(note: bool) -> Option<String> {
    pick_file(if note {
        "Text files\0*.txt;*.md\0All files\0*.*\0\0"
    } else {
        "Programs and shortcuts\0*.exe;*.lnk;*.bat;*.cmd\0All files\0*.*\0\0"
    })
}

/// Windows' file picker. `filter` holds pairs of a name and its patterns, each ending in
/// a nul, and one more nul at the end.
pub fn pick_file(filter: &str) -> Option<String> {
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let mut file = vec![0u16; 1024];
    let mut dialog: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = file.as_mut_ptr();
    dialog.nMaxFile = file.len() as u32;
    // Shortcuts stay shortcuts, so a Start menu entry opens like it does from the menu.
    dialog.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_NODEREFERENCELINKS;
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let end = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Some(String::from_utf16_lossy(&file[..end]))
}

/// Windows' Save As dialog, starting with `name`; `extension` is added when left out.
pub fn save_file(filter: &str, name: &str, extension: &str) -> Option<String> {
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let extension = wide(extension);
    let mut file = vec![0u16; 1024];
    let start: Vec<u16> = name.encode_utf16().take(file.len() - 1).collect();
    file[..start.len()].copy_from_slice(&start);
    let mut dialog: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = file.as_mut_ptr();
    dialog.nMaxFile = file.len() as u32;
    dialog.lpstrDefExt = extension.as_ptr();
    dialog.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT;
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let end = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Some(String::from_utf16_lossy(&file[..end]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_labels() {
        assert_eq!(
            suggested_label(ActionType::Run, r"C:\Apps\obs64.exe"),
            "obs64"
        );
        assert_eq!(
            suggested_label(ActionType::Effect, "candy cane"),
            "Candy Cane"
        );
        assert_eq!(suggested_label(ActionType::Keys, "F16"), "F16");
    }

    #[test]
    fn tiles_show_tap_and_hold() {
        let tap = ActionSettings {
            label: "Shot".into(),
            kind: ActionType::Keys,
            value: "F13".into(),
            ..Default::default()
        };
        let hold = ActionSettings {
            label: "Region".into(),
            kind: ActionType::Keys,
            value: "F16".into(),
            ..Default::default()
        };
        assert_eq!(tile_text(&tap, &hold), "Shot\nHold: Region");
        assert_eq!(tile_text(&ActionSettings::default(), &hold), "Hold: Region");
        assert_eq!(tile_text(&tap, &ActionSettings::default()), "Shot");
    }
}
