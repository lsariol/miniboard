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

/// Button names in the settings file, by position; "tl" is the layer button.
pub const BUTTON_NAMES: [&str; BUTTON_COUNT] =
    ["tl", "tm", "tr", "ml", "mm", "mr", "bl", "bm", "br"];
pub const LAYER_BUTTON: usize = 0;
pub const HOLD_MS_RANGE: std::ops::RangeInclusive<u64> = 150..=3000;
pub const OVERLAY_SECONDS_RANGE: std::ops::RangeInclusive<f32> = 0.5..=60.0;

const HEADER: &str = r#"# MiniBoard settings. Saving this file applies the changes right away. They can
# also be changed in the settings window: right-click the tray icon, Settings.
#
# The top-left button switches layers: tap it for the next layer, hold it for
# number mode, and hold it again to go back.
#
# The other buttons are named by row and column:
#   tl  tm  tr      t = top,  m = middle, b = bottom
#   ml  mm  mr      l = left, m = middle, r = right
#   bl  bm  br
#
# Each button does one of these:
#   tm = { label = "Screenshot", keys = "F13" }            presses keys, such as "Ctrl+Shift+F10"
#   tm = { label = "Calculator", run = "calc.exe" }        opens a program, file or web address
#   tm = { label = "Quick note", note = 'C:\notes.txt' }   opens a text file, or saves and closes it
#   tm = { label = "Rainbow", effect = "rainbow" }         starts a light show; press again to stop
#
# A button can do something else when held for hold_ms:
#   tm = { label = "Screenshot", keys = "F13", hold = { label = "Region", keys = "F16" } }
# Its tap action then runs when the button is let go, instead of when pressed.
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
name = "Main"
color = [0, 90, 255]
mr = { label = "ShareX GIF", keys = "F14" }
bl = { label = "Quick note", note = '%USERPROFILE%\Documents\QuickNotes.txt' }
bm = { label = "Nvidia clip", keys = "F15" }
br = { label = "Screenshot", keys = "F13", hold = { label = "Region", keys = "F16" } }

[[layers]]
name = "Green"
color = [0, 200, 60]

[[layers]]
name = "Pink"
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
    #[serde(default = "default_numbers_color")]
    numbers_color: Rgb,
    lighting: Option<FileLighting>,
    #[serde(default = "default_keep_shows_running")]
    keep_shows_running: bool,
    #[serde(default)]
    shows: Vec<FileShow>,
    layers: Vec<FileLayer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileLayer {
    name: String,
    color: Rgb,
    /// Older files' way to keep a layer dark.
    lights: Option<bool>,
    lighting: Option<FileLighting>,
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
    run: Option<String>,
    note: Option<String>,
    effect: Option<String>,
    hold: Option<FileAction>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileAction {
    label: Option<String>,
    keys: Option<String>,
    run: Option<String>,
    note: Option<String>,
    effect: Option<String>,
}

/// A name ("off", "layer colours", a show) or a colour.
#[derive(Deserialize)]
#[serde(untagged)]
enum FileLighting {
    Name(String),
    Color(Rgb),
}

fn default_keep_shows_running() -> bool {
    true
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
    pub numbers_color: Rgb,
    /// The board's lighting; never `Default`.
    pub lighting: LightingSettings,
    pub keep_shows_running: bool,
    pub shows: Vec<Show>,
    pub layers: Vec<LayerSettings>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayerSettings {
    pub name: String,
    pub color: Rgb,
    pub lighting: LightingSettings,
    /// Indexed by button; the layer button's entry stays empty.
    pub buttons: [ButtonSettings; BUTTON_COUNT],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonSettings {
    pub tap: ActionSettings,
    pub hold: ActionSettings,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionSettings {
    pub label: String,
    pub kind: ActionType,
    /// The keys, program, note path or light show name, as written in the file.
    pub value: String,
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
    Run,
    Note,
    Effect,
}

impl ActionType {
    pub const ALL: [ActionType; 5] = [
        ActionType::Nothing,
        ActionType::Keys,
        ActionType::Run,
        ActionType::Note,
        ActionType::Effect,
    ];

    pub fn title(self) -> &'static str {
        match self {
            ActionType::Nothing => "Nothing",
            ActionType::Keys => "Press keys",
            ActionType::Run => "Open a program or file",
            ActionType::Note => "Quick note",
            ActionType::Effect => "Light show",
        }
    }

    /// The field name in the settings file.
    fn field(self) -> &'static str {
        match self {
            ActionType::Nothing => "",
            ActionType::Keys => "keys",
            ActionType::Run => "run",
            ActionType::Note => "note",
            ActionType::Effect => "effect",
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
            let lighting = match (layer.lights, layer.lighting) {
                (Some(_), Some(_)) => {
                    return Err(format!(
                        "Settings: layer \"{}\" has both lights and lighting; keep only lighting.",
                        layer.name
                    ));
                }
                (Some(false), None) => LightingSettings::Off,
                (_, lighting) => LightingSettings::from_file(lighting, LightingSettings::Default),
            };
            let file_buttons = [
                None, layer.tm, layer.tr, layer.ml, layer.mm, layer.mr, layer.bl, layer.bm,
                layer.br,
            ];
            let mut buttons: [ButtonSettings; BUTTON_COUNT] = Default::default();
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
                    run: button.run,
                    note: button.note,
                    effect: button.effect,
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
            numbers_color: file.numbers_color,
            lighting: LightingSettings::from_file(file.lighting, LightingSettings::LayerColors),
            keep_shows_running: file.keep_shows_running,
            shows,
            layers,
        })
    }

    /// Checks every value and turns the settings into what the controller runs.
    pub fn to_config(&self) -> Result<Config, String> {
        if self.layers.is_empty() {
            return Err("Settings: add at least one layer.".into());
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
        let mut layers = Vec::new();
        for layer in &self.layers {
            let mut buttons: [Option<Button>; BUTTON_COUNT] = Default::default();
            for (i, button) in layer.buttons.iter().enumerate().skip(1) {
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
                let tap = action(&button.tap, button.tap.check(shows).map_err(|e| at("", e))?);
                let hold = action(
                    &button.hold,
                    button.hold.check(shows).map_err(|e| at(" (hold)", e))?,
                );
                if tap.is_some() || hold.is_some() {
                    buttons[i] = Some(Button { tap, hold });
                }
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
            hold: Duration::from_millis(self.hold_ms.clamp(150, 3000)),
            overlay: Duration::from_secs_f32(self.overlay_seconds),
            numbers_color: self.numbers_color,
            lighting,
            keep_shows_running: self.keep_shows_running,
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
        let _ = writeln!(out, "numbers_color = {}", rgb(self.numbers_color));
        let lighting = self
            .lighting
            .to_toml()
            .unwrap_or_else(|| "\"layer colours\"".into());
        let _ = writeln!(out, "lighting = {lighting}");
        let _ = writeln!(out, "keep_shows_running = {}", self.keep_shows_running);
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
            for (i, button) in layer.buttons.iter().enumerate().skip(1) {
                let mut fields = Vec::new();
                if button.tap.kind != ActionType::Nothing {
                    fields.push(action_fields(&button.tap));
                }
                if button.hold.kind != ActionType::Nothing {
                    fields.push(format!("hold = {{ {} }}", action_fields(&button.hold)));
                }
                if !fields.is_empty() {
                    let _ = writeln!(out, "{} = {{ {} }}", BUTTON_NAMES[i], fields.join(", "));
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
    /// The action this describes, None for nothing, or what is wrong with it.
    pub fn check(&self, shows: &[Show]) -> Result<Option<ActionKind>, String> {
        if self.kind == ActionType::Nothing {
            return Ok(None);
        }
        if self.label.trim().is_empty() {
            return Err("give it a label.".into());
        }
        let value = self.value.trim();
        if value.is_empty() {
            return Err(match self.kind {
                ActionType::Keys => "choose the keys to press.",
                ActionType::Run => "choose a program, file or web address.",
                ActionType::Note => "choose a text file.",
                _ => "choose a light show.",
            }
            .into());
        }
        Ok(Some(match self.kind {
            ActionType::Keys => ActionKind::Keys(KeyCombo::parse(value)?),
            ActionType::Run => ActionKind::Run(expand_env(value)),
            ActionType::Note => ActionKind::Note(PathBuf::from(expand_env(value))),
            _ => ActionKind::Show(ShowId::find(value, shows)?),
        }))
    }
}

fn action_settings(action: FileAction) -> Result<ActionSettings, String> {
    let (kind, value) = match (action.keys, action.run, action.note, action.effect) {
        (None, None, None, None) => (ActionType::Nothing, String::new()),
        (Some(v), None, None, None) => (ActionType::Keys, v),
        (None, Some(v), None, None) => (ActionType::Run, v),
        (None, None, Some(v), None) => (ActionType::Note, v),
        (None, None, None, Some(v)) => (ActionType::Effect, v),
        _ => return Err("give only one of keys, run, note or effect.".into()),
    };
    if kind == ActionType::Nothing && action.label.is_some() {
        return Err("a label needs keys, run, note or effect to go with it.".into());
    }
    Ok(ActionSettings {
        label: action.label.unwrap_or_default(),
        kind,
        value,
    })
}

fn action_fields(action: &ActionSettings) -> String {
    format!(
        "label = {}, {} = {}",
        quote(action.label.trim()),
        action.kind.field(),
        quote(action.value.trim())
    )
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
    pub numbers_color: Rgb,
    /// The board's lighting, for layers without their own.
    pub lighting: Lighting,
    /// Whether a show a button started keeps running when the layer changes.
    pub keep_shows_running: bool,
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
    /// Indexed by button; the layer button (0) never has one.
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
    Keys(KeyCombo),
    Run(String),
    Note(PathBuf),
    /// Starts a light show, or stops it when it is running.
    Show(ShowId),
}

impl Button {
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
    /// Used when the settings file can't be read, so the board still switches layers.
    pub fn empty() -> Config {
        Config {
            hold: Duration::from_millis(default_hold_ms()),
            overlay: Duration::from_secs_f32(default_overlay_seconds()),
            numbers_color: default_numbers_color(),
            lighting: Lighting::LayerColors,
            keep_shows_running: true,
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

/// `%AppData%\MiniBoard`, where the settings and the log live.
pub fn data_dir() -> PathBuf {
    let app_data = std::env::var_os("APPDATA").unwrap_or_else(|| ".".into());
    Path::new(&app_data).join("MiniBoard")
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

/// Writes the settings file in one step, so the running copy never reads half of it.
pub fn save(settings: &Settings) -> Result<(), String> {
    let path = path();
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
        assert!(config.layers[0].buttons[0].is_none());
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
        };
        let text = settings.to_toml();
        assert!(text.contains(r"run = 'C:\Users\me\notes.txt'"));
        assert_eq!(Settings::from_text(&text).unwrap(), settings);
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
            "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\ntl = { label = \"x\", keys = \"F13\" }\n";
        assert!(parse(text).is_err());
    }

    #[test]
    fn reads_older_files_lights_setting() {
        let text = "[[layers]]\nname = \"A\"\ncolor = [1, 2, 3]\nlights = false\n";
        let settings = Settings::from_text(text).unwrap();
        assert_eq!(settings.layers[0].lighting, LightingSettings::Off);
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
