//! The Lighting page: what the board shows while no button has started a light show.

use std::hash::Hash;

use eframe::egui::{self, RichText};

use super::{ERROR, HINT, SHOW_LIST_HEIGHT, color, dot, show_title};
use crate::config::{BRIGHTNESS_RANGE, LightingSettings, Settings};
use crate::effects;

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Default,
    Off,
    LayerColors,
    Solid,
    Show,
}

impl Choice {
    const ALL: [Choice; 5] = [
        Choice::Default,
        Choice::Off,
        Choice::LayerColors,
        Choice::Solid,
        Choice::Show,
    ];

    fn of(value: &LightingSettings) -> Choice {
        match value {
            LightingSettings::Default => Choice::Default,
            LightingSettings::Off => Choice::Off,
            LightingSettings::LayerColors => Choice::LayerColors,
            LightingSettings::Solid(_) => Choice::Solid,
            LightingSettings::Show(_) => Choice::Show,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Choice::Default => "Same as the board",
            Choice::Off => "Off",
            Choice::LayerColors => "Layer colours",
            Choice::Solid => "One colour",
            Choice::Show => "Light show",
        }
    }
}

pub fn show(ui: &mut egui::Ui, settings: &mut Settings) {
    ui.heading("Lighting");
    ui.label(
        RichText::new(
            "What the board shows while no button has started a light show. Layer colours \
             light the layer button in the layer's colour and the buttons it uses dimly.",
        )
        .color(HINT),
    );
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Brightness").strong());
        ui.add(egui::Slider::new(&mut settings.brightness, BRIGHTNESS_RANGE).suffix(" %"));
    });
    ui.add_space(12.0);
    let names = effects::all_names(&settings.shows);
    let shows = settings.shows.clone();
    egui::Grid::new("lighting")
        .num_columns(2)
        .spacing([18.0, 10.0])
        .show(ui, |ui| {
            ui.label(RichText::new("Whole board").strong());
            picker(ui, "board", &mut settings.lighting, false, &names, &shows);
            ui.end_row();
            for (i, layer) in settings.layers.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    dot(ui, color(layer.color));
                    ui.label(&layer.name);
                });
                picker(ui, ("layer", i), &mut layer.lighting, true, &names, &shows);
                ui.end_row();
            }
        });
    ui.add_space(18.0);
    ui.checkbox(
        &mut settings.keep_shows_running,
        "Keep a show a button started running on other layers",
    );
    ui.label(
        RichText::new("When off, switching layers stops it.")
            .small()
            .color(HINT),
    );
    ui.checkbox(
        &mut settings.lights_off_when_locked,
        "Turn the lights off while the PC is locked",
    );
}

fn picker(
    ui: &mut egui::Ui,
    id: impl Hash + Copy + std::fmt::Debug,
    value: &mut LightingSettings,
    for_layer: bool,
    names: &[String],
    shows: &[crate::lightshow::Show],
) {
    let choice = Choice::of(value);
    ui.horizontal(|ui| {
        let mut picked = choice;
        egui::ComboBox::from_id_salt(("lighting", id))
            .width(170.0)
            .selected_text(picked.title())
            .show_ui(ui, |ui| {
                for option in Choice::ALL {
                    if option != Choice::Default || for_layer {
                        ui.selectable_value(&mut picked, option, option.title());
                    }
                }
            });
        if picked != choice {
            *value = match picked {
                Choice::Default => LightingSettings::Default,
                Choice::Off => LightingSettings::Off,
                Choice::LayerColors => LightingSettings::LayerColors,
                Choice::Solid => LightingSettings::Solid([0, 40, 120]),
                Choice::Show => LightingSettings::Show(names[0].clone()),
            };
        }
        match value {
            LightingSettings::Solid(color) => {
                ui.color_edit_button_srgb(color);
            }
            LightingSettings::Show(name) => {
                egui::ComboBox::from_id_salt(("lighting show", id))
                    .height(SHOW_LIST_HEIGHT)
                    .width(170.0)
                    .selected_text(show_title(name))
                    .show_ui(ui, |ui| {
                        for option in names {
                            ui.selectable_value(name, option.clone(), show_title(option));
                        }
                    });
                if let Err(e) = value.check(shows) {
                    ui.label(RichText::new(e).small().color(ERROR));
                }
            }
            _ => {}
        }
    });
}
