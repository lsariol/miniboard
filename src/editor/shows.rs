//! The Light shows page: make shows from effects, watch them on screen, try them on the
//! board, and share them as .mbshow files.

use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, RichText, Sense, Stroke, Vec2};

use super::{ERROR, HINT, pick_file, save_file};
use crate::board::{BUTTON_COUNT, Rgb, SHOW_SLOTS};
use crate::config::{self, ActionType, LightingSettings, Settings};
use crate::effects;
use crate::lightshow::{
    Block, BlockKind, Direction, FRAME_MS, MAX_BLOCKS, Player, SHOW_SIZE, Show,
};
use crate::tray;

const SHOW_FILTER: &str = "MiniBoard light shows (*.mbshow)\0*.mbshow\0All files\0*.*\0\0";
const PREVIEW_TILE: f32 = 64.0;
// Changes are sent to the board at most this often while trying a show.
const TRY_EVERY: Duration = Duration::from_millis(300);
// The brightest an LED gets, which the preview shows at full brightness.
const LED_MAX: f32 = 230.0;

pub struct ShowsPage {
    selected: usize,
    player: Option<Player>,
    playing: [u8; SHOW_SIZE],
    last_frame: Instant,
    frame: [Rgb; BUTTON_COUNT],
    held: u16,
    trying: bool,
    try_sent: Option<[u8; SHOW_SIZE]>,
    try_at: Instant,
    /// A show whose name is being typed, and the name it had, to follow the rename.
    renaming: Option<(usize, String)>,
}

impl ShowsPage {
    pub fn new() -> ShowsPage {
        ShowsPage {
            selected: 0,
            player: None,
            playing: [0; SHOW_SIZE],
            last_frame: Instant::now(),
            frame: [[0; 3]; BUTTON_COUNT],
            held: 0,
            trying: false,
            try_sent: None,
            try_at: Instant::now(),
            renaming: None,
        }
    }

    /// Points everything that used a renamed show at its new name. A name that can't be
    /// used is still being changed, so what it was before stays known.
    pub fn finish_rename(&mut self, settings: &mut Settings) {
        let Some((index, old)) = self.renaming.clone() else {
            return;
        };
        let Some(new) = settings.shows.get(index).map(|s| s.name.clone()) else {
            self.renaming = None;
            return;
        };
        if config::check_show_name(&new, &others(settings, index)).is_ok() {
            rename_references(settings, &old, &new);
            self.renaming = None;
        }
    }

    /// For when the settings were swapped for others.
    pub fn forget_rename(&mut self) {
        self.renaming = None;
    }

    /// Stops trying a show on the board; called when the page is left.
    pub fn leave(&mut self) {
        if self.trying {
            let _ = tray::send_try(None);
        }
        self.trying = false;
        self.try_sent = None;
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut Settings,
        status: &mut Option<(String, bool)>,
    ) {
        egui::Panel::left("show list")
            .resizable(false)
            .exact_size(190.0)
            .frame(egui::Frame::side_top_panel(ui.style()).inner_margin(12))
            .show(ui, |ui| self.list(ui, settings, status));
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(ui.style()).inner_margin(16))
            .show(ui, |ui| {
                if settings.shows.is_empty() {
                    ui.add_space(20.0);
                    ui.label("No light shows yet. New show makes one.");
                    self.leave();
                    return;
                }
                self.selected = self.selected.min(settings.shows.len() - 1);
                self.editor(ui, settings, status);
            });
    }

    fn list(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut Settings,
        status: &mut Option<(String, bool)>,
    ) {
        ui.label(
            RichText::new(format!(
                "Light shows ({}/{SHOW_SLOTS})",
                settings.shows.len()
            ))
            .strong(),
        );
        ui.add_space(6.0);
        let room = settings.shows.len() < SHOW_SLOTS;
        let (mut new, mut import) = (false, false);
        ui.horizontal(|ui| {
            new = ui
                .add_enabled(room, egui::Button::new("New show"))
                .clicked();
            import = ui
                .add_enabled(room, egui::Button::new("Import…"))
                .on_hover_text("Adds a show from a .mbshow file someone shared.")
                .clicked();
        });
        if new {
            let name = unique_name("New show", &settings.shows);
            settings.shows.push(Show {
                name,
                blocks: vec![Block::default()],
            });
            self.selected = settings.shows.len() - 1;
            self.restart();
        }
        if import && let Some(path) = pick_file(SHOW_FILTER) {
            let read = std::fs::read_to_string(&path)
                .map_err(|e| format!("Could not read {path} ({e})."))
                .and_then(|text| Show::from_text(&text));
            match read {
                Ok(mut show) => {
                    show.name = unique_name(&show.name, &settings.shows);
                    *status = Some((
                        format!("Imported \"{}\". Save to keep it.", show.name),
                        false,
                    ));
                    settings.shows.push(show);
                    self.selected = settings.shows.len() - 1;
                    self.restart();
                }
                Err(e) => *status = Some((format!("Not imported. {e}"), true)),
            }
        }
        ui.add_space(14.0);
        ui.label(
            RichText::new(
                "Shows are kept on the board, so they play without the PC doing any work. \
                 Start one with a button, or pick it on the Lighting page.",
            )
            .small()
            .color(HINT),
        );
        ui.add_space(10.0);
        super::scroll(ui, |ui| {
            for (i, show) in settings.shows.iter().enumerate() {
                let name = if show.name.trim().is_empty() {
                    "(no name)"
                } else {
                    show.name.as_str()
                };
                if ui.selectable_label(i == self.selected, name).clicked() {
                    self.selected = i;
                    self.restart();
                }
            }
        });
    }

    fn editor(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut Settings,
        status: &mut Option<(String, bool)>,
    ) {
        let index = self.selected;
        let mut delete = false;
        ui.horizontal(|ui| {
            ui.label("Name");
            let before = settings.shows[index].name.clone();
            let response = ui.add(
                egui::TextEdit::singleline(&mut settings.shows[index].name).desired_width(170.0),
            );
            let unfinished = matches!(&self.renaming, Some((i, _)) if *i == index);
            if response.gained_focus() && !unfinished {
                self.renaming = Some((index, before));
            }
            if response.lost_focus() {
                self.finish_rename(settings);
            }
            ui.add_space(8.0);
            if ui
                .button("Export…")
                .on_hover_text("Saves the show as a .mbshow file to share.")
                .clicked()
            {
                let show = &settings.shows[index];
                if let Some(path) = save_file(SHOW_FILTER, &file_name(&show.name), "mbshow") {
                    *status = Some(match std::fs::write(&path, show.to_text()) {
                        Ok(()) => (format!("Exported \"{}\" to {path}.", show.name), false),
                        Err(e) => (format!("Not exported: could not write {path} ({e})."), true),
                    });
                }
            }
            if ui
                .button("Delete")
                .on_hover_text("Undo changes brings it back until you save.")
                .clicked()
            {
                delete = true;
            }
        });
        let others = others(settings, index);
        if let Err(e) = config::check_show_name(&settings.shows[index].name, &others) {
            ui.label(RichText::new(super::capitalise(&e)).small().color(ERROR));
        }
        if delete {
            self.finish_rename(settings);
            self.renaming = None;
            let name = settings.shows.remove(index).name;
            let cleared = clear_references(settings, &name);
            self.selected = index.saturating_sub(1);
            self.restart();
            *status = Some((
                if cleared == 0 {
                    format!("Deleted \"{name}\".")
                } else {
                    format!(
                        "Deleted \"{name}\". {cleared} buttons or layers that used it now do nothing."
                    )
                },
                false,
            ));
            return;
        }
        ui.add_space(12.0);

        let show = &mut settings.shows[index];
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(PREVIEW_TILE * 3.0 + 16.0);
                self.preview(ui, show);
                ui.add_space(10.0);
                self.try_controls(ui, show, status);
            });
            ui.add_space(12.0);
            // Its own column, or the effects would be laid out in a row.
            ui.vertical(|ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| blocks(ui, show));
            });
        });
    }

    fn restart(&mut self) {
        if let Some(player) = &mut self.player {
            player.restart();
        }
        self.last_frame = Instant::now();
    }

    /// The board on screen, playing the show; click and hold buttons to press them.
    fn preview(&mut self, ui: &mut egui::Ui, show: &Show) {
        let bytes = show.to_bytes();
        let player = self.player.get_or_insert_with(|| Player::new(show));
        if bytes != self.playing {
            player.set_show(show);
            self.playing = bytes;
        }
        let elapsed = self.last_frame.elapsed().as_millis() as u32;
        if elapsed > FRAME_MS * 30 {
            // Back from somewhere else: carry on rather than racing to catch up.
            self.frame = player.advance(FRAME_MS, self.held);
            self.last_frame = Instant::now();
        } else if elapsed >= FRAME_MS {
            let frames = elapsed / FRAME_MS;
            self.frame = player.advance(frames * FRAME_MS, self.held);
            self.last_frame += Duration::from_millis((frames * FRAME_MS) as u64);
        }

        let mut held = 0u16;
        let mut pressed = Vec::new();
        egui::Grid::new("preview")
            .spacing([8.0, 8.0])
            .show(ui, |ui| {
                for i in 0..BUTTON_COUNT {
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::splat(PREVIEW_TILE), Sense::click_and_drag());
                    let fill = screen_color(self.frame[i]);
                    ui.painter().rect(
                        rect,
                        CornerRadius::same(8),
                        fill,
                        Stroke::new(1.0, Color32::from_gray(70)),
                        egui::StrokeKind::Inside,
                    );
                    if response.is_pointer_button_down_on() {
                        held |= 1 << i;
                        if self.held & (1 << i) == 0 {
                            pressed.push(i);
                        }
                    }
                    if i % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
        for button in pressed {
            player.press(button);
        }
        self.held = held;
        ui.label(
            RichText::new("Click the buttons to press them.")
                .small()
                .color(HINT),
        );
        ui.ctx()
            .request_repaint_after(Duration::from_millis(FRAME_MS as u64));
    }

    fn try_controls(
        &mut self,
        ui: &mut egui::Ui,
        show: &Show,
        status: &mut Option<(String, bool)>,
    ) {
        ui.horizontal(|ui| {
            let label = if self.trying {
                "Stop trying"
            } else {
                "Try on the board"
            };
            if ui
                .add(egui::Button::new(label).selected(self.trying))
                .on_hover_text("Plays the show on the board as you change it. Nothing is stored until you save.")
                .clicked()
            {
                if self.trying {
                    self.leave();
                } else {
                    self.trying = true;
                    self.try_sent = None;
                }
            }
            if ui.button("Restart").clicked() {
                self.restart();
            }
        });
        if !self.trying {
            return;
        }
        let bytes = show.to_bytes();
        if self.try_sent != Some(bytes) {
            if self.try_at.elapsed() >= TRY_EVERY {
                match tray::send_try(Some(&bytes)) {
                    Ok(()) => {
                        self.try_sent = Some(bytes);
                        self.try_at = Instant::now();
                    }
                    Err(e) => {
                        *status = Some((e, true));
                        self.trying = false;
                    }
                }
            } else {
                ui.ctx().request_repaint_after(TRY_EVERY);
            }
        }
    }
}

/// The effect editors, and a button to add one.
fn blocks(ui: &mut egui::Ui, show: &mut Show) {
    let count = show.blocks.len();
    let mut remove = None;
    for (i, block) in show.blocks.iter_mut().enumerate() {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(("effect", i))
                    .height(super::SHOW_LIST_HEIGHT)
                    .width(130.0)
                    .selected_text(super::capitalise(block.kind.name()))
                    .show_ui(ui, |ui| {
                        for kind in BlockKind::ALL {
                            ui.selectable_value(
                                &mut block.kind,
                                kind,
                                super::capitalise(kind.name()),
                            );
                        }
                    });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(count > 1, egui::Button::new("Remove"))
                        .clicked()
                    {
                        remove = Some(i);
                    }
                });
            });
            ui.label(RichText::new(block.kind.describe()).small().color(HINT));
            ui.add_space(4.0);
            block_settings(ui, i, block);
        });
        ui.add_space(6.0);
    }
    if let Some(i) = remove {
        show.blocks.remove(i);
    }
    if show.blocks.len() < MAX_BLOCKS
        && ui
            .button("+ Add an effect")
            .on_hover_text("Effects add up: a sparkle over a wave, say.")
            .clicked()
    {
        show.blocks.push(Block {
            kind: BlockKind::Sparkle,
            a: [255, 255, 255],
            size: 40,
            ..Block::default()
        });
    }
}

fn block_settings(ui: &mut egui::Ui, i: usize, block: &mut Block) {
    let kind = block.kind;
    ui.spacing_mut().slider_width = 170.0;
    egui::Grid::new(("block settings", i))
        .num_columns(2)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            if kind.uses_colors() {
                ui.label("Colours");
                ui.horizontal(|ui| {
                    ui.label("A");
                    ui.color_edit_button_srgb(&mut block.a);
                    if kind.uses_second_color() {
                        ui.add_space(8.0);
                        ui.label("B");
                        ui.color_edit_button_srgb(&mut block.b)
                            .on_hover_text("Black fades colour A out instead.");
                        if block.b != [0, 0, 0] && ui.small_button("Black").clicked() {
                            block.b = [0, 0, 0];
                        }
                    }
                });
                ui.end_row();
            }
            if let Some(label) = kind.speed_label() {
                ui.label(label);
                ui.add(egui::Slider::new(&mut block.speed, 0..=255).show_value(false));
                ui.end_row();
            }
            if let Some(label) = kind.size_label() {
                ui.label(label);
                ui.add(egui::Slider::new(&mut block.size, 0..=255).show_value(false));
                ui.end_row();
            }
            if kind.uses_direction() {
                ui.label("Direction");
                egui::ComboBox::from_id_salt(("direction", i))
                    .width(150.0)
                    .selected_text(super::capitalise(block.direction.name()))
                    .show_ui(ui, |ui| {
                        for direction in Direction::ALL {
                            ui.selectable_value(
                                &mut block.direction,
                                direction,
                                super::capitalise(direction.name()),
                            );
                        }
                    });
                ui.end_row();
            }
            ui.label("Brightness");
            ui.add(egui::Slider::new(&mut block.brightness, 10..=255).show_value(false));
            ui.end_row();
        });
}

/// An LED's colour as the screen shows it. LEDs look bright even at low values, so dim
/// colours are brightened, all channels alike so the colour itself stays true.
fn screen_color(led: Rgb) -> Color32 {
    let brightest = led.into_iter().max().unwrap_or(0) as f32;
    if brightest < 1.0 {
        return Color32::from_gray(18);
    }
    let shown = (brightest / LED_MAX).min(1.0).sqrt() * 255.0;
    let [r, g, b] = led.map(|v| (v as f32 * shown / brightest).round().min(255.0) as u8);
    if r < 18 && g < 18 && b < 18 {
        Color32::from_gray(18)
    } else {
        Color32::from_rgb(r, g, b)
    }
}

/// `base`, or `base 2`, `base 3`... whichever no other show has and is allowed.
fn unique_name(base: &str, shows: &[Show]) -> String {
    let base = base.trim();
    let base = if base.is_empty() { "Light show" } else { base };
    (1..)
        .map(|n| {
            if n == 1 {
                base.to_string()
            } else {
                format!("{base} {n}")
            }
        })
        .find(|name| config::check_show_name(name, shows).is_ok())
        .expect("some numbered name is free")
}

/// Every show but the one at `index`.
fn others(settings: &Settings, index: usize) -> Vec<Show> {
    let mut shows = settings.shows.clone();
    shows.remove(index);
    shows
}

/// Points buttons and lighting that named the show by its old name at the new one.
fn rename_references(settings: &mut Settings, old: &str, new: &str) {
    let old = old.trim();
    let builtin = effects::Kind::ALL
        .iter()
        .any(|k| k.name().eq_ignore_ascii_case(old));
    if old.is_empty() || builtin {
        return;
    }
    let matches = |name: &str| name.trim().eq_ignore_ascii_case(old);
    for layer in &mut settings.layers {
        for button in &mut layer.buttons {
            for action in [&mut button.tap, &mut button.hold] {
                if action.kind == ActionType::Effect && matches(&action.value) {
                    if action.label.trim() == old {
                        action.label = new.to_string();
                    }
                    action.value = new.to_string();
                }
            }
        }
        if let LightingSettings::Show(name) = &mut layer.lighting
            && matches(name)
        {
            *name = new.to_string();
        }
    }
    if let LightingSettings::Show(name) = &mut settings.lighting
        && matches(name)
    {
        *name = new.to_string();
    }
}

/// Stops buttons and lighting from naming a deleted show; returns how many did.
fn clear_references(settings: &mut Settings, name: &str) -> usize {
    let matches = |value: &str| value.trim().eq_ignore_ascii_case(name.trim());
    let mut cleared = 0;
    for layer in &mut settings.layers {
        for button in &mut layer.buttons {
            for action in [&mut button.tap, &mut button.hold] {
                if action.kind == ActionType::Effect && matches(&action.value) {
                    *action = Default::default();
                    cleared += 1;
                }
            }
        }
        if matches!(&layer.lighting, LightingSettings::Show(n) if matches(n)) {
            layer.lighting = LightingSettings::Default;
            cleared += 1;
        }
    }
    if matches!(&settings.lighting, LightingSettings::Show(n) if matches(n)) {
        settings.lighting = LightingSettings::LayerColors;
        cleared += 1;
    }
    cleared
}

/// A file name for the show, without characters Windows doesn't allow.
fn file_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c })
        .collect();
    if cleaned.is_empty() {
        "light show.mbshow".into()
    } else {
        format!("{cleaned}.mbshow")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renames_follow_the_show() {
        let mut settings = Settings::defaults();
        settings.layers[1].buttons[4].tap = crate::config::ActionSettings {
            label: "Ocean".into(),
            kind: ActionType::Effect,
            value: "Ocean".into(),
            ..Default::default()
        };
        settings.layers[2].lighting = LightingSettings::Show("ocean".into());
        rename_references(&mut settings, "Ocean", "Sea");
        assert_eq!(settings.layers[1].buttons[4].tap.value, "Sea");
        assert_eq!(settings.layers[1].buttons[4].tap.label, "Sea");
        assert_eq!(
            settings.layers[2].lighting,
            LightingSettings::Show("Sea".into())
        );
        assert_eq!(clear_references(&mut settings, "sea"), 2);
        assert_eq!(settings.layers[1].buttons[4].tap.kind, ActionType::Nothing);
    }

    /// Types each name in turn, leaving the name box after the ones marked true.
    fn rename(names: &[(&str, bool)], settings: &mut Settings) {
        let mut page = ShowsPage::new();
        for &(name, leave) in names {
            if page.renaming.is_none() {
                page.renaming = Some((0, settings.shows[0].name.clone()));
            }
            settings.shows[0].name = name.into();
            if leave {
                page.finish_rename(settings);
            }
        }
    }

    #[test]
    fn typing_a_name_never_loses_or_steals_buttons() {
        let uses = |show: &str| crate::config::ActionSettings {
            label: "x".into(),
            kind: ActionType::Effect,
            value: show.into(),
            ..Default::default()
        };
        let mut start = Settings::defaults();
        let mut sea = start.shows[0].clone();
        sea.name = "Sea".into();
        start.shows.push(sea);
        start.layers[1].buttons[4].tap = uses("Ocean");
        start.layers[1].buttons[5].tap = uses("Sea");
        // Through nothing, a built-in show's name and another show's name.
        for names in [
            &[("", true), ("Lake", true)][..],
            &[("Fire", true), ("Lake", true)],
            &[("Sea", false), ("Seaweed", false), ("Lake", true)],
            &[("Sea", true), ("Lake", true)],
        ] {
            let mut settings = start.clone();
            rename(names, &mut settings);
            assert_eq!(settings.layers[1].buttons[4].tap.value, "Lake");
            assert_eq!(settings.layers[1].buttons[5].tap.value, "Sea");
            assert!(settings.to_config().is_ok());
        }
    }

    #[test]
    fn preview_keeps_colours_true() {
        // Full colour A as the board shows it looks like colour A on screen.
        let shown = screen_color([0, 81, 229]);
        assert_eq!((shown.r(), shown.g()), (0, 90));
        assert!(shown.b() >= 254);
        assert_eq!(screen_color([0, 0, 0]), Color32::from_gray(18));
    }

    #[test]
    fn names_stay_unique() {
        let shows = Settings::defaults().shows;
        assert_eq!(unique_name("Ocean", &shows), "Ocean 2");
        assert_eq!(unique_name("rainbow", &shows), "rainbow 2");
        assert_eq!(unique_name("Lava", &shows), "Lava");
        assert_eq!(file_name("A/B: C?"), "A_B_ C_.mbshow");
    }
}
