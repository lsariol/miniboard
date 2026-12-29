//! The General page: timing, the layer box, and the settings file itself.

use eframe::egui::{self, RichText};

use super::{HINT, pick_file, save_file};
use crate::config::{self, Corner, HOLD_MS_RANGE, OVERLAY_SECONDS_RANGE, Screen, Settings};
use crate::{actions, log, overlay};

const FILTER: &str = "MiniBoard settings (*.mbsettings)\0*.mbsettings;*.toml\0All files\0*.*\0\0";

/// Shows the page; true when imported settings replaced the ones being edited.
pub fn show(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    status: &mut Option<(String, bool)>,
) -> bool {
    ui.heading("General");
    ui.add_space(12.0);
    egui::Grid::new("general")
        .num_columns(2)
        .spacing([18.0, 10.0])
        .show(ui, |ui| {
            ui.label("Hold time");
            ui.add(
                egui::Slider::new(&mut settings.hold_ms, HOLD_MS_RANGE)
                    .step_by(50.0)
                    .suffix(" ms"),
            )
            .on_hover_text("How long a button is held for its hold action.");
            ui.end_row();

            ui.label("Layer box");
            corner_picker(ui, &mut settings.layer_box);
            ui.end_row();
            ui.label("On screen");
            screen_picker(ui, &mut settings.layer_box_screen);
            ui.end_row();
            ui.label("Shown for");
            ui.add_enabled(
                settings.layer_box.is_some(),
                egui::Slider::new(&mut settings.overlay_seconds, OVERLAY_SECONDS_RANGE)
                    .logarithmic(true)
                    .max_decimals(1)
                    .suffix(" s"),
            );
            ui.end_row();

            ui.label("Number mode colour");
            ui.color_edit_button_srgb(&mut settings.numbers_color);
            ui.end_row();
        });
    ui.label(
        RichText::new(
            "The layer box shows what each button does when the layer changes. When it's off, \
             clicking the MiniBoard icon still shows it. Messages use the same place.",
        )
        .small()
        .color(HINT),
    );

    ui.add_space(20.0);
    ui.label(RichText::new("All settings").strong());
    ui.label(
        RichText::new(
            "One file with every layer, button and light show, to keep as a backup or to \
             move to another PC.",
        )
        .color(HINT),
    );
    let mut imported = false;
    ui.horizontal(|ui| {
        if ui.button("Export…").clicked()
            && let Some(path) = save_file(FILTER, "MiniBoard.mbsettings", "mbsettings")
        {
            *status = Some(match export(settings, &path) {
                Ok(()) => (format!("Exported all settings to {path}."), false),
                Err(e) => (format!("Not exported. {e}"), true),
            });
        }
        if ui
            .button("Import…")
            .on_hover_text("Replaces every setting. Undo changes brings them back until you save.")
            .clicked()
            && let Some(path) = pick_file(FILTER)
        {
            match import(&path) {
                Ok(read) => {
                    *settings = read;
                    imported = true;
                    *status = Some(("Imported. Look it over, then Save to use it.".into(), false));
                }
                Err(e) => *status = Some((format!("Not imported. {e}"), true)),
            }
        }
    });

    ui.add_space(20.0);
    ui.label(RichText::new("Files").strong());
    ui.horizontal(|ui| {
        if ui
            .button("Open settings file")
            .on_hover_text("For editing by hand. The top of the file explains every setting.")
            .clicked()
        {
            open(config::path());
        }
        if ui.button("Open log").clicked() {
            open(log::path());
        }
    });
    imported
}

/// Off this thread, since Windows can take a while to open a file.
fn open(path: std::path::PathBuf) {
    std::thread::spawn(move || actions::open_text(&path));
}

/// Writes the settings as they are in the window, saved or not, once they're complete.
fn export(settings: &Settings, path: &str) -> Result<(), String> {
    settings.to_config()?;
    std::fs::write(path, settings.to_toml()).map_err(|e| format!("Could not write {path} ({e})."))
}

fn import(path: &str) -> Result<Settings, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("Could not read {path} ({e})."))?;
    let settings = Settings::from_text(&text)?;
    settings.to_config()?;
    Ok(settings)
}

fn corner_picker(ui: &mut egui::Ui, value: &mut Option<Corner>) {
    let title = |c: Option<Corner>| c.map_or("Off".into(), |c| super::capitalise(c.name()));
    egui::ComboBox::from_id_salt("layer box corner")
        .width(200.0)
        .selected_text(title(*value))
        .show_ui(ui, |ui| {
            for corner in Corner::ALL.into_iter().map(Some).chain([None]) {
                ui.selectable_value(value, corner, title(corner));
            }
        });
}

fn screen_picker(ui: &mut egui::Ui, value: &mut Screen) {
    let title = |s: Screen| match s {
        Screen::Main => "The main screen".to_string(),
        Screen::Mouse => "The one the mouse is on".into(),
        Screen::Number(n) => format!("Screen {n}"),
    };
    egui::ComboBox::from_id_salt("layer box screen")
        .width(200.0)
        .selected_text(title(*value))
        .show_ui(ui, |ui| {
            let numbered = overlay::screen_numbers().into_iter().map(Screen::Number);
            for screen in [Screen::Main, Screen::Mouse].into_iter().chain(numbered) {
                ui.selectable_value(value, screen, title(screen));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_settings_import_the_same() {
        let path =
            std::env::temp_dir().join(format!("miniboard-{}.mbsettings", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        let mut settings = Settings::defaults();
        settings.brightness = 55;
        export(&settings, &path).unwrap();
        let read = import(&path);
        std::fs::write(&path, "[[layers]]\nname = 1").unwrap();
        let broken = import(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read.unwrap(), settings);
        assert!(broken.is_err());
        settings.hold_ms = 1;
        assert!(export(&settings, &path).is_err());
    }
}
