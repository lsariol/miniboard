//! The settings file: layers, their colours, what each button does on tap and hold, the
//! board's lighting and the light shows made in the program.
//!
//! The file is read into `Settings`, plain text fields the settings window can edit, and
//! checked into `Config`, what the controller runs. The window saves through
//! `Settings::to_toml`, so what it writes always reads back the same way.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Deserialize;

use crate::board::{BUTTON_COUNT, Rgb, SHOW_SLOTS};
use crate::effects::{self, RESERVED_NAMES, ShowId};
use crate::keys::KeyCombo;
use crate::lightshow::{FileShow, Show};

/// Button names in the settings file, by position.
pub const BUTTON_NAMES: [&str; BUTTON_COUNT] =
    ["tl", "tm", "tr", "ml", "mm", "mr", "bl", "bm", "br"];
/// The button that switches layers in a layer that doesn't say otherwise.
pub const LAYER_BUTTON: usize = 0;
/// The words `layer = ` takes besides a layer's name.
pub const NEXT_LAYER: &str = "next";
const PREVIOUS_LAYER: &str = "previous";
pub const HOLD_MS_RANGE: std::ops::RangeInclusive<u64> = 150..=3000;
pub const OVERLAY_SECONDS_RANGE: std::ops::RangeInclusive<f32> = 0.5..=60.0;
/// Percent; below this the LEDs are barely lit.
pub const BRIGHTNESS_RANGE: std::ops::RangeInclusive<u8> = 10..=100;

const HEADER: &str = r#"# MiniBoard settings. Saving this file applies the changes right away. They can
# also be changed in the settings window: right-click the tray icon, Settings.
#
# The buttons are named by row and column:
#   tl  tm  tr      t = top,  m = middle, b = bottom
#   ml  mm  mr      l = left, m = middle, r = right
#   bl  bm  br
#
# Each button does one of these:
#   tm = { label = "Screenshot", keys = "F13" }            presses keys, such as "Ctrl+Shift+F10"
#   tm = { label = "Calculator", run = "calc.exe" }        opens a program, file or web address;
#                                                          args = "..." is passed to a program
#   tm = { label = "Email", text = "me@example.com" }      types text; not for passwords, since
#                                                          this file isn't encrypted
#   tm = { label = "Quick note", note = 'C:\notes.txt' }   opens a text file, or saves and closes it
#   tm = { label = "Rainbow", effect = "rainbow" }         starts a light show; press again to stop
#   tl = { label = "Next layer", layer = "next" }          switches layer: "next", "previous" or a
#                                                          layer's name
#   tl = { label = "123", numbers = true }                 number mode: the buttons type 1 to 9,
#                                                          and holding this button leaves it
#
# With more than one layer, every layer needs a button that switches layer. A
# layer without a tl line gets the usual one: tap for the next layer, hold for
# number mode. tl = {} leaves the button empty.
#
# A button can do something else when held for hold_ms:
#   tm = { label = "Screenshot", keys = "F13", hold = { label = "Region", keys = "F16" } }
# Its tap action then runs when the button is let go, instead of when pressed.
#
# keep_down = true keeps a button's keys down until it's let go, for push-to-talk and
# games. It needs a button without a hold action:
#   tm = { label = "Talk", keys = "F13", keep_down = true }
#
# The layer box shows what each button does when the layer changes:
#   layer_box = "top right"      or "top left", "bottom left", "bottom right", "off"
#   layer_box_screen = "main"    or "mouse" for the screen the mouse is on, or a screen's
#                                number, such as "2"
#
# Light shows: rainbow, raindrops, comet, fire, aurora, fireworks, tree, candy
# cane, and the ones under [[shows]], made on the settings window's Light shows
# page. Raindrops, fireworks and tree also answer button presses.
#
# Lighting is what the board shows while no button has started a light show:
#   lighting = "layer colours"   the layer's colour on the buttons it uses
#   lighting = "off"             dark
#   lighting = [0, 40, 120]      one colour on every button
#   lighting = "aurora"          a light show
# The line at the top is for the whole board; a layer can have its own.
# keep_shows_running = false stops a show a button started when the layer changes.
# brightness goes from 10 to 100 and applies to everything the board shows.
# lights_off_when_locked = false keeps the lights on while the PC is locked.
#
# F13 to F24 are keys no keyboard has, so they never clash with anything. To
# use one as a hotkey in another app, click that app's hotkey box and press
# the button. Paths can use %USERPROFILE% and other environment variables.
#
# Colours are [red, green, blue], each 0 to 255.
"#;

const DEFAULT_SETTINGS: &str = r#"
[[shows]]
name = "Ocean"
blocks = [
    { effect = "wave", a = [0, 40, 255], b = [0, 220, 170], speed = 70, size = 150, direction = "diagonal", brightness = 220 },
    { effect = "sparkle", a = [255, 255, 255], b = [0, 0, 0], speed = 120, size = 30, brightness = 200 },
]

[[layers]]
name = "Media"
color = [0, 90, 255]
tm = { label = "Volume up", keys = "VolumeUp" }
tr = { label = "Mute", keys = "Mute" }
ml = { label = "Previous", keys = "PrevTrack" }
mm = { label = "Play / pause", keys = "PlayPause" }
mr = { label = "Next", keys = "NextTrack" }
bl = { label = "Calculator", run = "calc.exe" }
bm = { label = "Volume down", keys = "VolumeDown" }
br = { label = "Snip", keys = "Win+Shift+S", hold = { label = "Screenshot", keys = "Win+PrintScreen" } }

[[layers]]
name = "Editing"
color = [0, 200, 60]
tm = { label = "Undo", keys = "Ctrl+Z" }
tr = { label = "Redo", keys = "Ctrl+Y" }
ml = { label = "Cut", keys = "Ctrl+X" }
mm = { label = "Copy", keys = "Ctrl+C" }
mr = { label = "Paste", keys = "Ctrl+V" }
bl = { label = "Select all", keys = "Ctrl+A" }
bm = { label = "Find", keys = "Ctrl+F" }
br = { label = "Save", keys = "Ctrl+S" }

[[layers]]
name = "Lights"
color = [255, 40, 160]
tm = { label = "Xmas tree", effect = "tree" }
tr = { label = "Candy cane", effect = "candy cane" }
ml = { label = "Rainbow", effect = "rainbow" }
mm = { label = "Raindrops", effect = "raindrops" }
mr = { label = "Comet", effect = "comet" }
bl = { label = "Fire", effect = "fire" }
bm = { label = "Aurora", effect = "aurora" }
br = { label = "Fireworks", effect = "fireworks" }
"#;

// ---------- The file's layout ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileSettings {
    #[serde(default = "default_hold_ms")]
    hold_ms: u64,
    #[serde(default = "default_overlay_seconds")]
    overlay_seconds: f32,
    layer_box: Option<String>,
    layer_box_screen: Option<String>,
    #[serde(default = "default_numbers_color")]
    numbers_color: Rgb,
    lighting: Option<FileLighting>,
    #[serde(default = "default_brightness")]
    brightness: u8,
    #[serde(default = "default_true")]
    keep_shows_running: bool,
    #[serde(default = "default_true")]
    lights_off_when_locked: bool,
    #[serde(default)]
    shows: Vec<FileShow>,
    layers: Vec<FileLayer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileLayer {
    name: String,
    color: Rgb,
    lighting: Option<FileLighting>,
    /// Left out, it gets the usual layer switching.
    tl: Option<FileButton>,
    tm: Option<FileButton>,
    tr: Option<FileButton>,
    ml: Option<FileButton>,
    mm: Option<FileButton>,
    mr: Option<FileButton>,
    bl: Option<FileButton>,
    bm: Option<FileButton>,
    br: Option<FileButton>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileButton {
    label: Option<String>,
    keys: Option<String>,
    keep_down: Option<bool>,
    text: Option<String>,
    run: Option<String>,
    args: Option<String>,
    note: Option<String>,
    effect: Option<String>,
    layer: Option<String>,
    numbers: Option<bool>,
    hold: Option<FileAction>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileAction {
    label: Option<String>,
    keys: Option<String>,
    keep_down: Option<bool>,
    text: Option<String>,
    run: Option<String>,
    args: Option<String>,
    note: Option<String>,
    effect: Option<String>,
    layer: Option<String>,
    numbers: Option<bool>,
}

/// A name ("off", "layer colours", a show) or a colour.
#[derive(Deserialize)]
#[serde(untagged)]
enum FileLighting {
    Name(String),
    Color(Rgb),
}

fn default_true() -> bool {
    true
}

fn default_brightness() -> u8 {
    100
}

fn default_hold_ms() -> u64 {
    500
}

fn default_overlay_seconds() -> f32 {
    3.0
}

fn default_numbers_color() -> Rgb {
    [255, 120, 0]
}

// ---------- Settings: what the settings window edits ----------

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub hold_ms: u64,
    pub overlay_seconds: f32,
    /// None never shows the layer box by itself.
    pub layer_box: Option<Corner>,
    pub layer_box_screen: Screen,
    pub numbers_color: Rgb,
    /// The board's lighting; never `Default`.
    pub lighting: LightingSettings,
    /// Percent, for everything the board shows.
    pub brightness: u8,
    pub keep_shows_running: bool,
    pub lights_off_when_locked: bool,
    pub shows: Vec<Show>,
    pub layers: Vec<LayerSettings>,
}

/// The corner of the screen the layer box and messages appear in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

/// The settings file's word for no layer box.
const NO_LAYER_BOX: &str = "off";

impl Corner {
    pub const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::BottomRight,
    ];

    /// The name in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            Corner::TopLeft => "top left",
            Corner::TopRight => "top right",
            Corner::BottomLeft => "bottom left",
            Corner::BottomRight => "bottom right",
        }
    }

    fn from_file(value: Option<String>) -> Result<Option<Corner>, String> {
        let Some(value) = value else {
            return Ok(Some(Corner::default()));
        };
        let name = value.trim();
        if name.eq_ignore_ascii_case(NO_LAYER_BOX) {
            return Ok(None);
        }
        Corner::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(name))
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "Settings: layer_box can't be \"{name}\". Use one of: {}, {NO_LAYER_BOX}.",
                    Corner::ALL.map(Corner::name).join(", ")
                )
            })
    }
}

/// The screen the layer box and messages appear on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Main,
    /// The one the mouse is on.
    Mouse,
    /// By Windows' number; the main one is used while it isn't connected.
    Number(u32),
}

impl Screen {
    /// The value in the settings file.
    fn name(self) -> String {
        match self {
            Screen::Main => "main".into(),
            Screen::Mouse => "mouse".into(),
            Screen::Number(n) => n.to_string(),
        }
    }

    fn from_file(value: Option<String>) -> Result<Screen, String> {
        let Some(value) = value else {
            return Ok(Screen::default());
        };
        match value.trim().to_ascii_lowercase().as_str() {
            "main" => Ok(Screen::Main),
            "mouse" => Ok(Screen::Mouse),
            other => match other.parse() {
                Ok(n) if n > 0 => Ok(Screen::Number(n)),
                _ => Err(format!(
                    "Settings: layer_box_screen can't be \"{other}\". Use \"main\", \"mouse\" or a \
                     screen's number, such as \"2\"."
                )),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayerSettings {
    pub name: String,
    pub color: Rgb,
    pub lighting: LightingSettings,
    /// Indexed by button.
    pub buttons: [ButtonSettings; BUTTON_COUNT],
}

impl LayerSettings {
    /// A new layer, with the usual layer switching on the top-left button.
    pub fn new(name: String, color: Rgb) -> LayerSettings {
        let mut buttons: [ButtonSettings; BUTTON_COUNT] = Default::default();
        buttons[LAYER_BUTTON] = ButtonSettings::layer_switch();
        LayerSettings {
            name,
            color,
            lighting: LightingSettings::Default,
            buttons,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonSettings {
    pub tap: ActionSettings,
    pub hold: ActionSettings,
}

impl ButtonSettings {
    /// What the top-left button has always done: tap for the next layer, hold for numbers.
    pub fn layer_switch() -> ButtonSettings {
        ButtonSettings {
            tap: ActionSettings {
                label: "Next layer".into(),
                kind: ActionType::Layer,
                value: NEXT_LAYER.into(),
                ..Default::default()
            },
            hold: ActionSettings {
                label: "123".into(),
                kind: ActionType::Numbers,
                ..Default::default()
            },
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionSettings {
    pub label: String,
    pub kind: ActionType,
    /// The keys, text, program, note path, light show or layer, as written in the file;
    /// empty for number mode.
    pub value: String,
    /// What a program is started with.
    pub args: String,
    /// Keys stay down until the button is let go.
    pub keep_down: bool,
}

/// What the board shows while no button has started a light show.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum LightingSettings {
    /// A layer uses the board's lighting.
    #[default]
    Default,
    Off,
    LayerColors,
    Solid(Rgb),
    /// A light show by name.
    Show(String),
}

impl LightingSettings {
    fn from_file(value: Option<FileLighting>, default: LightingSettings) -> LightingSettings {
        match value {
            None => default,
            Some(FileLighting::Color(color)) => LightingSettings::Solid(color),
            Some(FileLighting::Name(name)) => match name.trim().to_ascii_lowercase().as_str() {
                "default" => LightingSettings::Default,
                "off" => LightingSettings::Off,
                "layer colours" | "layer colors" => LightingSettings::LayerColors,
                _ => LightingSettings::Show(name),
            },
        }
    }

    /// The value in the settings file; None for `Default`, which is left out.
    fn to_toml(&self) -> Option<String> {
        match self {
            LightingSettings::Default => None,
            LightingSettings::Off => Some("\"off\"".into()),
            LightingSettings::LayerColors => Some("\"layer colours\"".into()),
            LightingSettings::Solid(color) => Some(rgb(*color)),
            LightingSettings::Show(name) => Some(quote(name.trim())),
        }
    }

    /// The lighting this describes, None for `Default`, or what is wrong with it.
    pub fn check(&self, shows: &[Show]) -> Result<Option<Lighting>, String> {
        Ok(Some(match self {
            LightingSettings::Default => return Ok(None),
            LightingSettings::Off => Lighting::Off,
            LightingSettings::LayerColors => Lighting::LayerColors,
            LightingSettings::Solid(color) => Lighting::Solid(*color),
            LightingSettings::Show(name) => Lighting::Show(ShowId::find(name, shows)?),
        }))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActionType {
    #[default]
    Nothing,
    Keys,
    Text,
    Run,
    Note,
    Effect,
    Layer,
    Numbers,
}

impl ActionType {
    pub const ALL: [ActionType; 8] = [
        ActionType::Nothing,
        ActionType::Keys,
        ActionType::Text,
        ActionType::Run,
        ActionType::Note,
        ActionType::Effect,
        ActionType::Layer,
        ActionType::Numbers,
    ];

    pub fn title(self) -> &'static str {
        match self {
            ActionType::Nothing => "Nothing",
            ActionType::Keys => "Press keys",
            ActionType::Text => "Type text",
            ActionType::Run => "Open a program or file",
            ActionType::Note => "Quick note",
            ActionType::Effect => "Light show",
            ActionType::Layer => "Switch layer",
            ActionType::Numbers => "Number mode",
        }
    }

    /// The field name in the settings file.
    fn field(self) -> &'static str {
        match self {
            ActionType::Nothing => "",
            ActionType::Keys => "keys",
            ActionType::Text => "text",
            ActionType::Run => "run",
            ActionType::Note => "note",
            ActionType::Effect => "effect",
            ActionType::Layer => "layer",
            ActionType::Numbers => "numbers",
        }
    }
}

/// Where a switch-layer action goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerTarget {
    Next,
    Previous,
    /// A layer by its place in the list.
    Go(usize),
}

impl LayerTarget {
    /// The choices for `layer = `: next, previous, then each layer by name.
    pub fn choices(layers: &[String]) -> Vec<String> {
        let mut out = vec![NEXT_LAYER.to_string(), PREVIOUS_LAYER.to_string()];
        out.extend(layers.iter().map(|name| name.trim().to_string()));
        out
    }

    /// A choice as the settings window shows it.
    pub fn title(value: &str) -> String {
        match value.trim().to_ascii_lowercase().as_str() {
            NEXT_LAYER => "Next layer".into(),
            PREVIOUS_LAYER => "Previous layer".into(),
            _ => format!("Go to {}", value.trim()),
        }
    }

    fn find(value: &str, layers: &[String]) -> Result<LayerTarget, String> {
        let value = value.trim();
        match value.to_ascii_lowercase().as_str() {
            NEXT_LAYER => return Ok(LayerTarget::Next),
            PREVIOUS_LAYER => return Ok(LayerTarget::Previous),
            _ => {}
        }
        let mut found = layers
            .iter()
            .enumerate()
            .filter(|(_, name)| name.trim().eq_ignore_ascii_case(value));
        match (found.next(), found.next()) {
            (Some((i, _)), None) => Ok(LayerTarget::Go(i)),
            (Some(_), Some(_)) => Err(format!(
                "two layers are called \"{value}\". Give each its own name."
            )),
            (None, _) => Err(format!(
                "there's no layer called \"{value}\". Use \"next\", \"previous\" or a layer's name."
            )),
        }
    }
}

impl Settings {
    pub fn defaults() -> Settings {
        Settings::from_text(DEFAULT_SETTINGS).expect("the default settings are valid")
    }

    /// Reads the settings file's layout; the values are checked by `to_config`.
    pub fn from_text(text: &str) -> Result<Settings, String> {
        let file: FileSettings =
            toml::from_str(text).map_err(|e| format!("Settings: {}", e.to_string().trim()))?;
        let shows = file
            .shows
            .into_iter()
            .map(|show| show.into_show().map_err(|e| format!("Settings: {e}")))
            .collect::<Result<Vec<_>, _>>()?;
        let mut layers = Vec::new();
        for layer in file.layers {
            let lighting = LightingSettings::from_file(layer.lighting, LightingSettings::Default);
            let mut buttons: [ButtonSettings; BUTTON_COUNT] = Default::default();
            if layer.tl.is_none() {
                buttons[LAYER_BUTTON] = ButtonSettings::layer_switch();
            }
            let file_buttons = [
                layer.tl, layer.tm, layer.tr, layer.ml, layer.mm, layer.mr, layer.bl, layer.bm,
                layer.br,
            ];
            for (i, button) in file_buttons.into_iter().enumerate() {
                let Some(button) = button else { continue };
                let at = |e: String| {
                    format!(
                        "Settings: layer \"{}\", button {}: {e}",
                        layer.name, BUTTON_NAMES[i]
                    )
                };
                let tap = FileAction {
                    label: button.label,
                    keys: button.keys,
                    keep_down: button.keep_down,
                    text: button.text,
                    run: button.run,
                    args: button.args,
                    note: button.note,
                    effect: button.effect,
                    layer: button.layer,
                    numbers: button.numbers,
                };
                buttons[i].tap = action_settings(tap).map_err(at)?;
                if let Some(hold) = button.hold {
                    buttons[i].hold = action_settings(hold).map_err(at)?;
                }
            }
            layers.push(LayerSettings {
                name: layer.name,
                color: layer.color,
                lighting,
                buttons,
            });
        }
        Ok(Settings {
            hold_ms: file.hold_ms,
            overlay_seconds: file.overlay_seconds,
            layer_box: Corner::from_file(file.layer_box)?,
            layer_box_screen: Screen::from_file(file.layer_box_screen)?,
            numbers_color: file.numbers_color,
            lighting: LightingSettings::from_file(file.lighting, LightingSettings::LayerColors),
            brightness: file.brightness,
            keep_shows_running: file.keep_shows_running,
            lights_off_when_locked: file.lights_off_when_locked,
            shows,
            layers,
        })
    }

    /// Checks every value and turns the settings into what the controller runs.
    pub fn to_config(&self) -> Result<Config, String> {
        if self.layers.is_empty() {
            return Err("Settings: add at least one layer.".into());
        }
        if !HOLD_MS_RANGE.contains(&self.hold_ms) {
            return Err(format!(
                "Settings: hold_ms must be between {} and {}.",
                HOLD_MS_RANGE.start(),
                HOLD_MS_RANGE.end()
            ));
        }
        if !BRIGHTNESS_RANGE.contains(&self.brightness) {
            return Err(format!(
                "Settings: brightness must be between {} and {}.",
                BRIGHTNESS_RANGE.start(),
                BRIGHTNESS_RANGE.end()
            ));
        }
        if !OVERLAY_SECONDS_RANGE.contains(&self.overlay_seconds) {
            return Err("Settings: overlay_seconds must be between 0.5 and 60.".into());
        }
        check_shows(&self.shows)?;
        let shows = &self.shows;
        let lighting = match self.lighting.check(shows) {
            Ok(Some(lighting)) => lighting,
            Ok(None) => return Err("Settings: the board's lighting can't be \"default\".".into()),
            Err(e) => return Err(format!("Settings: lighting: {e}")),
        };
        let names: Vec<String> = self.layers.iter().map(|l| l.name.clone()).collect();
        let mut layers = Vec::new();
        for layer in &self.layers {
            let name = layer.name.trim().to_ascii_lowercase();
            if name == NEXT_LAYER || name == PREVIOUS_LAYER {
                return Err(format!(
                    "Settings: a layer can't be called \"{}\", since switching to it would mean \
                     the {name} layer. Rename it.",
                    layer.name.trim()
                ));
            }
            let mut buttons: [Option<Button>; BUTTON_COUNT] = Default::default();
            for (i, button) in layer.buttons.iter().enumerate() {
                let at = |part: &str, e: String| {
                    format!(
                        "Settings: layer \"{}\", button {}{part}: {e}",
                        layer.name, BUTTON_NAMES[i]
                    )
                };
                let action = |a: &ActionSettings, kind: Option<ActionKind>| {
                    kind.map(|kind| Action {
                        label: a.label.trim().to_string(),
                        kind,
                    })
                };
                let tap = action(
                    &button.tap,
                    button.tap.check(shows, &names).map_err(|e| at("", e))?,
                );
                let hold = action(
                    &button.hold,
                    button
                        .hold
                        .check(shows, &names)
                        .map_err(|e| at(" (hold)", e))?,
                );
                if button.hold.keep_down || (button.tap.keep_down && hold.is_some()) {
                    return Err(at(
                        "",
                        "keep_down needs a tap action on a button without a hold action.".into(),
                    ));
                }
                if tap.is_some() || hold.is_some() {
                    buttons[i] = Some(Button { tap, hold });
                }
            }
            let switches = buttons.iter().flatten().any(Button::switches_layer);
            if self.layers.len() > 1 && !switches {
                return Err(format!(
                    "Settings: layer \"{}\" has no button that switches layer, so you couldn't \
                     leave it. Give one of its buttons a Switch layer action.",
                    layer.name.trim()
                ));
            }
            let lighting = layer
                .lighting
                .check(shows)
                .map_err(|e| format!("Settings: layer \"{}\", lighting: {e}", layer.name))?;
            layers.push(Layer {
                name: layer.name.clone(),
                color: layer.color,
                lighting,
                buttons,
            });
        }
        Ok(Config {
            hold: Duration::from_millis(self.hold_ms),
            overlay: Duration::from_secs_f32(self.overlay_seconds),
            layer_box: self.layer_box,
            layer_box_screen: self.layer_box_screen,
            numbers_color: self.numbers_color,
            lighting,
            brightness: (self.brightness as u16 * 255 / 100) as u8,
            keep_shows_running: self.keep_shows_running,
            lights_off_when_locked: self.lights_off_when_locked,
            shows: self.shows.clone(),
            layers,
        })
    }

    /// The settings file's text, with the explanation at the top.
    pub fn to_toml(&self) -> String {
        let mut out = String::from(HEADER);
        let _ = writeln!(out);
        let hold = format!("hold_ms = {}", self.hold_ms);
        let overlay = format!("overlay_seconds = {}", self.overlay_seconds);
        let _ = writeln!(
            out,
            "{hold:<27}# how long a button is held for its hold action"
        );
        let _ = writeln!(out, "{overlay:<27}# how long the layer box stays on screen");
        let corner = self.layer_box.map_or(NO_LAYER_BOX, Corner::name);
        let _ = writeln!(out, "layer_box = {}", quote(corner));
        let screen = self.layer_box_screen.name();
        let _ = writeln!(out, "layer_box_screen = {}", quote(&screen));
        let _ = writeln!(out, "numbers_color = {}", rgb(self.numbers_color));
        let lighting = self
            .lighting
            .to_toml()
            .unwrap_or_else(|| "\"layer colours\"".into());
        let _ = writeln!(out, "lighting = {lighting}");
        let _ = writeln!(out, "brightness = {}", self.brightness);
        let _ = writeln!(out, "keep_shows_running = {}", self.keep_shows_running);
        let _ = writeln!(
            out,
            "lights_off_when_locked = {}",
            self.lights_off_when_locked
        );
        for show in &self.shows {
            let _ = writeln!(out, "\n[[shows]]");
            let _ = writeln!(out, "name = {}", quote(show.name.trim()));
            out.push_str(&show.blocks_toml());
        }
        for layer in &self.layers {
            let _ = writeln!(out, "\n[[layers]]");
            let _ = writeln!(out, "name = {}", quote(&layer.name));
            let _ = writeln!(out, "color = {}", rgb(layer.color));
            if let Some(lighting) = layer.lighting.to_toml() {
                let _ = writeln!(out, "lighting = {lighting}");
            }
            for (i, button) in layer.buttons.iter().enumerate() {
                let mut fields = Vec::new();
                if button.tap.kind != ActionType::Nothing {
                    fields.push(action_fields(&button.tap));
                }
                if button.hold.kind != ActionType::Nothing {
                    fields.push(format!("hold = {{ {} }}", action_fields(&button.hold)));
                }
                if !fields.is_empty() {
                    let _ = writeln!(out, "{} = {{ {} }}", BUTTON_NAMES[i], fields.join(", "));
                } else if i == LAYER_BUTTON {
                    // Left out, it would read back as the usual layer switching.
                    let _ = writeln!(out, "{} = {{}}", BUTTON_NAMES[i]);
                }
            }
        }
        out
    }
}

/// Show names must be unique and unlike the built-in shows' and the settings file's words.
pub fn check_shows(shows: &[Show]) -> Result<(), String> {
    if shows.len() > SHOW_SLOTS {
        return Err(format!(
            "Settings: there are {} light shows; the board stores up to {SHOW_SLOTS}.",
            shows.len()
        ));
    }
    for (i, show) in shows.iter().enumerate() {
        check_show_name(&show.name, &shows[..i]).map_err(|e| format!("Settings: {e}"))?;
    }
    Ok(())
}

/// Whether `name` can be given to a show, next to the `others`.
pub fn check_show_name(name: &str, others: &[Show]) -> Result<(), String> {
    let name = name.trim();
    let lower = name.to_ascii_lowercase();
    if name.is_empty() {
        Err("a light show has no name. Give it one.".into())
    } else if RESERVED_NAMES.contains(&lower.as_str())
        || effects::Kind::ALL.iter().any(|k| k.name() == lower)
    {
        Err(format!(
            "\"{name}\" is taken by a built-in light show or setting. Choose another name."
        ))
    } else if others
        .iter()
        .any(|s| s.name.trim().eq_ignore_ascii_case(name))
    {
        Err(format!(
            "two light shows are called \"{name}\". Give each its own name."
        ))
    } else {
        Ok(())
    }
}

impl ActionSettings {
    /// The action this describes, None for nothing, or what is wrong with it. `layers` are
    /// the layers' names, in order.
    pub fn check(&self, shows: &[Show], layers: &[String]) -> Result<Option<ActionKind>, String> {
        match self.kind {
            ActionType::Nothing => return Ok(None),
            _ if self.label.trim().is_empty() => return Err("give it a label.".into()),
            ActionType::Numbers => return Ok(Some(ActionKind::Numbers)),
            _ => {}
        }
        let value = self.value.trim();
        if value.is_empty() {
            return Err(match self.kind {
                ActionType::Keys => "choose the keys to press.",
                ActionType::Text => "write the text to type.",
                ActionType::Run => "choose a program, file or web address.",
                ActionType::Note => "choose a text file.",
                ActionType::Layer => "choose the layer to switch to.",
                _ => "choose a light show.",
            }
            .into());
        }
        Ok(Some(match self.kind {
            ActionType::Keys => ActionKind::Keys {
                combo: KeyCombo::parse(value)?,
                keep_down: self.keep_down,
            },
            // As written: spaces and line ends may be part of it.
            ActionType::Text => ActionKind::Text(self.value.clone()),
            ActionType::Run => ActionKind::Run {
                target: expand_env(value),
                args: expand_env(self.args.trim()),
            },
            ActionType::Note => ActionKind::Note(PathBuf::from(expand_env(value))),
            ActionType::Layer => ActionKind::Layer(LayerTarget::find(value, layers)?),
            _ => ActionKind::Show(ShowId::find(value, shows)?),
        }))
    }
}

fn action_settings(action: FileAction) -> Result<ActionSettings, String> {
    let numbers = match action.numbers {
        Some(true) => Some(String::new()),
        Some(false) => {
            return Err("numbers can only be true; leave it out for no number mode.".into());
        }
        None => None,
    };
    let given = [
        (ActionType::Keys, action.keys),
        (ActionType::Text, action.text),
        (ActionType::Run, action.run),
        (ActionType::Note, action.note),
        (ActionType::Effect, action.effect),
        (ActionType::Layer, action.layer),
        (ActionType::Numbers, numbers),
    ];
    let mut given = given
        .into_iter()
        .filter_map(|(kind, value)| value.map(|v| (kind, v)));
    let (kind, value) = match (given.next(), given.next()) {
        (None, _) => (ActionType::Nothing, String::new()),
        (Some(one), None) => one,
        (Some(_), Some(_)) => {
            return Err("give only one of keys, text, run, note, effect, layer or numbers.".into());
        }
    };
    if kind == ActionType::Nothing && action.label.is_some() {
        return Err(
            "a label needs keys, text, run, note, effect, layer or numbers to go with it.".into(),
        );
    }
    if action.args.is_some() && kind != ActionType::Run {
        return Err("args only goes with run.".into());
    }
    if action.keep_down.is_some() && kind != ActionType::Keys {
        return Err("keep_down only goes with keys.".into());
    }
    Ok(ActionSettings {
        label: action.label.unwrap_or_default(),
        kind,
        value,
        args: action.args.unwrap_or_default(),
        keep_down: action.keep_down.unwrap_or_default(),
    })
}

fn action_fields(action: &ActionSettings) -> String {
    if action.kind == ActionType::Numbers {
        return format!("label = {}, numbers = true", quote(action.label.trim()));
    }
    let value = match action.kind {
        ActionType::Text => action.value.as_str(),
        _ => action.value.trim(),
    };
    let mut fields = format!(
        "label = {}, {} = {}",
        quote(action.label.trim()),
        action.kind.field(),
        quote(value)
    );
    if action.kind == ActionType::Run && !action.args.trim().is_empty() {
        let _ = write!(fields, ", args = {}", quote(action.args.trim()));
    }
    if action.kind == ActionType::Keys && action.keep_down {
        fields.push_str(", keep_down = true");
    }
    fields
}

pub(crate) fn rgb(c: Rgb) -> String {
    format!("[{}, {}, {}]", c[0], c[1], c[2])
}

/// A TOML string: single quotes for paths, so backslashes stay as typed.
pub(crate) fn quote(text: &str) -> String {
    if text.contains('\\') && !text.contains('\'') && !text.chars().any(char::is_control) {
        return format!("'{text}'");
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// ---------- Config: what the controller runs ----------

pub struct Config {
    pub hold: Duration,
    pub overlay: Duration,
    /// None shows the layer box only when asked for.
    pub layer_box: Option<Corner>,
    pub layer_box_screen: Screen,
    pub numbers_color: Rgb,
    /// The board's lighting, for layers without their own.
    pub lighting: Lighting,
    /// As the board takes it, up to 255.
    pub brightness: u8,
    /// Whether a show a button started keeps running when the layer changes.
    pub keep_shows_running: bool,
    pub lights_off_when_locked: bool,
    /// Shows made in the program; each one's place is its slot on the board.
    pub shows: Vec<Show>,
    pub layers: Vec<Layer>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lighting {
    Off,
    LayerColors,
    Solid(Rgb),
    Show(ShowId),
}

pub struct Layer {
    pub name: String,
    pub color: Rgb,
    /// None uses the board's lighting.
    pub lighting: Option<Lighting>,
    /// Indexed by button.
    pub buttons: [Option<Button>; BUTTON_COUNT],
}

pub struct Button {
    pub tap: Option<Action>,
    pub hold: Option<Action>,
}

pub struct Action {
    pub label: String,
    pub kind: ActionKind,
}

#[derive(Clone)]
pub enum ActionKind {
    Keys {
        combo: KeyCombo,
        /// Until the button is let go, instead of a quick press.
        keep_down: bool,
    },
    Text(String),
    Run {
        target: String,
        args: String,
    },
    Note(PathBuf),
    /// Starts a light show, or stops it when it is running.
    Show(ShowId),
    Layer(LayerTarget),
    /// Turns the buttons into digits until the same button is held again.
    Numbers,
}

impl Button {
    /// Whether its tap or hold switches layer.
    pub fn switches_layer(&self) -> bool {
        [&self.tap, &self.hold]
            .into_iter()
            .flatten()
            .any(|a| matches!(a.kind, ActionKind::Layer(_)))
    }

    /// Whether its tap or hold switches layer or starts number mode; these buttons are lit
    /// brighter, as the way around the layers.
    pub fn navigates(&self) -> bool {
        [&self.tap, &self.hold]
            .into_iter()
            .flatten()
            .any(|a| matches!(a.kind, ActionKind::Layer(_) | ActionKind::Numbers))
    }

    /// The text in the layer box: the tap label, then the hold label on its own line.
    pub fn overlay_label(&self) -> String {
        let tap = self.tap.as_ref().map(|a| a.label.as_str()).unwrap_or("");
        match &self.hold {
            Some(hold) if tap.is_empty() => format!("Hold: {}", hold.label),
            Some(hold) => format!("{tap}\nHold: {}", hold.label),
            None => tap.to_string(),
        }
    }
}

impl Config {
    /// Used when the settings file can't be read: one red layer whose buttons do nothing.
    pub fn empty() -> Config {
        Config {
            hold: Duration::from_millis(default_hold_ms()),
            overlay: Duration::from_secs_f32(default_overlay_seconds()),
            layer_box: Some(Corner::default()),
            layer_box_screen: Screen::default(),
            numbers_color: default_numbers_color(),
            lighting: Lighting::LayerColors,
            brightness: 255,
            keep_shows_running: true,
            lights_off_when_locked: true,
            shows: Vec::new(),
            layers: vec![Layer {
                name: "No settings".into(),
                color: [255, 0, 0],
                lighting: None,
                buttons: Default::default(),
            }],
        }
    }
}

/// `%AppData%\MiniBoard`, where the settings live.
fn data_dir() -> PathBuf {
    folder("APPDATA")
}

/// `%LocalAppData%\MiniBoard`, for what belongs to this PC: the log and the last update check.
pub fn local_dir() -> PathBuf {
    folder("LOCALAPPDATA")
}

fn folder(variable: &str) -> PathBuf {
    let base = std::env::var_os(variable).unwrap_or_else(|| ".".into());
    Path::new(&base).join("MiniBoard")
}

pub fn path() -> PathBuf {
    data_dir().join("config.toml")
}

/// Writes the default settings if there is no settings file yet.
pub fn ensure_exists() -> Result<(), String> {
    if path().exists() {
        return Ok(());
    }
    save(&Settings::defaults())
}

/// Where a settings file that couldn't be read is kept when a save replaces it.
pub fn unreadable_path() -> PathBuf {
    data_dir().join("config-unreadable.toml")
}

/// Writes the settings file in one step, so the running copy never reads half of it.
pub fn save(settings: &Settings) -> Result<(), String> {
    let path = path();
    if path.exists() && load_settings().is_err() {
        let kept = unreadable_path();
        std::fs::copy(&path, &kept).map_err(|e| {
            format!(
                "Settings: could not keep a copy of the old file as {} ({e}).",
                kept.display()
            )
        })?;
    }
    let partial = path.with_extension("toml.saving");
    std::fs::create_dir_all(data_dir())
        .and_then(|_| std::fs::write(&partial, settings.to_toml()))
        .and_then(|_| std::fs::rename(&partial, &path))
        .map_err(|e| format!("Settings: could not save {} ({e}).", path.display()))
}

pub fn modified() -> Option<SystemTime> {
    std::fs::metadata(path()).and_then(|m| m.modified()).ok()
}

pub fn load_settings() -> Result<Settings, String> {
    let path = path();
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("Settings: could not read {} ({e}).", path.display()))?;
    Settings::from_text(&text)
}

pub fn load() -> Result<Config, String> {
    load_settings()?.to_config()
}

/// Replaces `%NAME%` with the environment variable's value; unknown names stay as written.
fn expand_env(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(value) if !name.is_empty() => out.push_str(&value),
                    _ => out.push_str(&rest[start..start + end + 2]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Config, String> {
        Settings::from_text(text)?.to_config()
    }

    #[test]
    fn default_settings_load() {
        let config = Settings::defaults().to_config().unwrap();
        assert_eq!(config.layers.len(), 3);
        let screenshot = config.layers[0].buttons[8].as_ref().unwrap();
        assert!(screenshot.tap.is_some() && screenshot.hold.is_some());
        // The default settings have no tl lines, so every layer gets the usual switching.
        let top_left = config.layers[0].buttons[LAYER_BUTTON].as_ref().unwrap();
        assert!(matches!(
            top_left.tap.as_ref().unwrap().kind,
            ActionKind::Layer(LayerTarget::Next)
        ));
        assert!(matches!(
            top_left.hold.as_ref().unwrap().kind,
            ActionKind::Numbers
        ));
    }

    #[test]
    fn layer_switching_can_move_and_round_trips() {
        let text = "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\ntl = {}\n\
                    br = { label = \"Next\", layer = \"next\", hold = { label = \"Pad\", numbers = true } }\n\
                    [[layers]]\nname = \"B\"\ncolor = [1, 2, 3]\n\
                    tm = { label = \"Back\", layer = \"a\" }\n";
        let settings = Settings::from_text(text).unwrap();
        // "tl = {}" keeps it empty; B has no tl line, so it gets the usual switching.
        assert_eq!(settings.layers[0].buttons[0], ButtonSettings::default());
        assert_eq!(
            settings.layers[1].buttons[0],
            ButtonSettings::layer_switch()
        );
        let config = settings.to_config().unwrap();
        let back = config.layers[1].buttons[1].as_ref().unwrap();
        assert!(matches!(
            back.tap.as_ref().unwrap().kind,
            ActionKind::Layer(LayerTarget::Go(0))
        ));
        let saved = settings.to_toml();
        assert!(saved.contains("tl = {}"));
        assert!(saved.contains("numbers = true"));
        assert_eq!(Settings::from_text(&saved).unwrap(), settings);
    }

    #[test]
    fn every_layer_needs_a_way_out() {
        let text = "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\ntl = {}\n\
                    [[layers]]\nname = \"B\"\ncolor = [1, 2, 3]\n";
        assert!(
            parse(text)
                .err()
                .unwrap()
                .contains("layer \"A\" has no button")
        );
        // With one layer there is nowhere to go, so nothing is needed.
        let one = "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\ntl = {}\n";
        assert!(parse(one).is_ok());
    }

    #[test]
    fn layer_names_are_checked() {
        let missing =
            "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\ntm = { label = \"x\", layer = \"Z\" }\n";
        assert!(
            parse(missing)
                .err()
                .unwrap()
                .contains("no layer called \"Z\"")
        );
        let reserved = "[[layers]]\nname = \"Next\"\ncolor = [1, 2, 3]\n";
        assert!(parse(reserved).err().unwrap().contains("can't be called"));
        let off = "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\ntm = { label = \"x\", numbers = false }\n";
        assert!(parse(off).is_err());
    }

    #[test]
    fn saved_text_reads_back_the_same() {
        let mut settings = Settings::defaults();
        settings.layers[0].lighting = LightingSettings::Off;
        settings.layers[1].lighting = LightingSettings::Solid([1, 2, 3]);
        settings.layers[2].lighting = LightingSettings::Show("Ocean".into());
        settings.lighting = LightingSettings::Show("aurora".into());
        settings.keep_shows_running = false;
        settings.layers[1].name = "Say \"hi\"".into();
        settings.layers[1].buttons[4].hold = ActionSettings {
            label: "Notes".into(),
            kind: ActionType::Run,
            value: r"C:\Users\me\notes.txt".into(),
            args: "/p \"two words\"".into(),
            ..Default::default()
        };
        settings.layers[1].buttons[5].tap = ActionSettings {
            label: "Sign".into(),
            kind: ActionType::Text,
            value: " Bye,\n\t\"Me\" \\o/ ".into(),
            ..Default::default()
        };
        settings.layers[1].buttons[6].tap = ActionSettings {
            label: "Talk".into(),
            kind: ActionType::Keys,
            value: "Ctrl+\\".into(),
            keep_down: true,
            ..Default::default()
        };
        settings.layer_box = None;
        settings.layer_box_screen = Screen::Number(2);
        settings.brightness = 40;
        settings.lights_off_when_locked = false;
        let text = settings.to_toml();
        assert!(text.contains(r"run = 'C:\Users\me\notes.txt'"));
        assert_eq!(Settings::from_text(&text).unwrap(), settings);
        settings.layer_box = Some(Corner::BottomLeft);
        settings.layer_box_screen = Screen::Mouse;
        assert_eq!(Settings::from_text(&settings.to_toml()).unwrap(), settings);
        assert!(settings.to_config().is_ok());
    }

    #[test]
    fn values_out_of_range_are_errors() {
        let layer = "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\n";
        for bad in [
            "hold_ms = 20",
            "brightness = 5",
            "overlay_seconds = 0",
            "layer_box = \"middle\"",
            "layer_box_screen = \"0\"",
        ] {
            let name = bad.split(' ').next().unwrap();
            let error = parse(&format!("{bad}\n{layer}")).err().unwrap();
            assert!(error.contains(name), "{error}");
        }
    }

    #[test]
    fn keep_down_needs_a_button_without_a_hold_action() {
        let layer = |tm: &str| format!("[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\ntm = {tm}\n");
        let keys = "label = \"x\", keys = \"F13\"";
        assert!(parse(&layer(&format!("{{ {keys}, keep_down = true }}"))).is_ok());
        for bad in [
            format!("{{ {keys}, keep_down = true, hold = {{ {keys} }} }}"),
            format!("{{ hold = {{ {keys}, keep_down = true }} }}"),
            "{ label = \"x\", run = \"calc\", keep_down = true }".into(),
        ] {
            assert!(
                parse(&layer(&bad)).err().unwrap().contains("keep_down"),
                "{bad}"
            );
        }
    }

    #[test]
    fn hold_only_buttons_are_allowed() {
        let text = "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\ntm = { hold = { label = \"x\", keys = \"F13\" } }\n";
        let config = parse(text).unwrap();
        let button = config.layers[0].buttons[1].as_ref().unwrap();
        assert!(button.tap.is_none());
        assert_eq!(button.overlay_label(), "Hold: x");
    }

    #[test]
    fn rejects_two_kinds_in_one_action() {
        let text = "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\ntm = { label = \"x\", keys = \"F13\", run = \"calc\" }\n";
        assert!(parse(text).err().unwrap().contains("button tm"));
    }

    #[test]
    fn names_the_hold_action_in_errors() {
        let text = "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\ntm = { label = \"x\", keys = \"F13\", hold = { label = \"y\", keys = \"Banana\" } }\n";
        assert!(parse(text).err().unwrap().contains("button tm (hold)"));
    }

    #[test]
    fn rejects_unknown_button_names() {
        let text =
            "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\nzz = { label = \"x\", keys = \"F13\" }\n";
        assert!(parse(text).is_err());
    }

    #[test]
    fn left_out_lighting_gets_the_defaults() {
        let text = "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\n";
        let settings = Settings::from_text(text).unwrap();
        assert_eq!(settings.layers[0].lighting, LightingSettings::Default);
        assert_eq!(settings.lighting, LightingSettings::LayerColors);
        assert!(settings.keep_shows_running);
    }

    #[test]
    fn buttons_start_shows_made_in_the_program() {
        let config = Settings::defaults().to_config().unwrap();
        assert_eq!(config.shows[0].name, "Ocean");
        let mut settings = Settings::defaults();
        settings.layers[1].buttons[4].tap = ActionSettings {
            label: "Sea".into(),
            kind: ActionType::Effect,
            value: "ocean".into(),
            ..Default::default()
        };
        let config = settings.to_config().unwrap();
        let action = config.layers[1].buttons[4]
            .as_ref()
            .unwrap()
            .tap
            .as_ref()
            .unwrap();
        assert!(matches!(action.kind, ActionKind::Show(ShowId::Custom(0))));
    }

    #[test]
    fn show_names_must_be_free() {
        let mut settings = Settings::defaults();
        settings.shows[0].name = "Rainbow".into();
        assert!(settings.to_config().err().unwrap().contains("built-in"));
        let mut settings = Settings::defaults();
        settings.shows.push(settings.shows[0].clone());
        assert!(
            settings
                .to_config()
                .err()
                .unwrap()
                .contains("two light shows")
        );
    }

    #[test]
    fn unknown_lighting_shows_are_errors() {
        let text = "lighting = \"disco\"\n[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\n";
        assert!(parse(text).err().unwrap().contains("disco"));
    }

    #[test]
    fn expands_environment_variables() {
        unsafe { std::env::set_var("MINIBOARD_TEST_DIR", "C:\\x") };
        assert_eq!(expand_env("%MINIBOARD_TEST_DIR%\\a.txt"), "C:\\x\\a.txt");
        assert_eq!(expand_env("100% done"), "100% done");
        assert_eq!(expand_env("%NOT_SET_ANYWHERE%"), "%NOT_SET_ANYWHERE%");
    }
}
