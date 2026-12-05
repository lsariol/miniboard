//! Turns button events into layer changes, number mode, actions and LED colours.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::actions;
use crate::board::{BUTTON_COUNT, Board, EFFECT_TRY, KeyEvent, PROTOCOL_VERSION, Rgb, Writer};
use crate::config::{self, ActionKind, Config, LayerTarget, Lighting};
use crate::effects::ShowId;
use crate::flash::{self, Found};
use crate::keys::KeyCombo;
use crate::lightshow::{self, SHOW_SIZE};
use crate::overlay::{self, View};
use crate::{log, tray};

// The board shows itself offline, and reconnects, after 3 seconds without a message.
const HEARTBEAT: Duration = Duration::from_secs(1);
// Every LED is resent this often, in case an update was lost.
const FULL_RESEND: Duration = Duration::from_secs(10);
const RECONNECT_DELAY: Duration = Duration::from_secs(1);
// The board reconnects itself when its USB channel jams; that is not worth a message.
const MISSING_GRACE: Duration = Duration::from_secs(5);
const SETTINGS_CHECK: Duration = Duration::from_secs(1);
const MESSAGE_TIME: Duration = Duration::from_secs(8);
// Short, so a held button is noticed on time.
const READ_TIMEOUT_MS: i32 = 10;
/// Digits by button in number mode, laid out like a keyboard's number pad.
const DIGITS: [u8; BUTTON_COUNT] = [1, 2, 3, 4, 5, 6, 7, 8, 9];
const WHITE: Rgb = [255, 255, 255];

/// Set by the tray icon to see the current layer again.
static SHOW_LAYER: AtomicBool = AtomicBool::new(false);
/// When a button was last pressed, so an update never restarts MiniBoard mid-use.
static LAST_PRESS: Mutex<Option<Instant>> = Mutex::new(None);

/// How long since a button was last pressed; Duration::MAX if none has been.
pub fn idle_for() -> Duration {
    LAST_PRESS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .map_or(Duration::MAX, |last| last.elapsed())
}

/// Set when the program is closing, so nothing is sent after the goodbye.
pub static QUITTING: AtomicBool = AtomicBool::new(false);

/// A show the settings window wants tried on the board, or None to stop trying; taken by
/// the controller.
static TRY_REQUEST: Mutex<Option<Option<ShowBytes>>> = Mutex::new(None);

type ShowBytes = [u8; SHOW_SIZE];

/// What the LEDs should show: the program's colours, or a light show the board draws.
#[derive(Clone, Copy)]
struct Lights {
    colors: [Rgb; BUTTON_COUNT],
    effect: u8,
}

/// Work for the thread that writes to the board.
enum Command {
    Lights(Lights),
    /// Every show in the settings, to store in the board's slots.
    Shows(Vec<ShowBytes>),
    /// A show to try out.
    Try(ShowBytes),
}

struct State {
    config: Config,
    modified: Option<SystemTime>,
    layer: usize,
    /// In number mode: the button that started it, which leaves it when held.
    numbers: Option<usize>,
    pressed: [bool; BUTTON_COUNT],
    /// Buttons whose tap waits for release, since holding them does something else.
    waiting: [Option<Waiting>; BUTTON_COUNT],
    /// The show a button started.
    effect: Option<ShowId>,
    /// The show the settings window is trying out, which covers everything else.
    trying: Option<ShowBytes>,
}

#[derive(Clone, Copy)]
struct Waiting {
    since: Instant,
    /// The layer the button was pressed on, so switching layers meanwhile changes nothing.
    layer: usize,
    held: bool,
}

/// Shows the current layer's box, or why the board isn't connected. Callable from any thread.
pub fn request_layer_view() {
    SHOW_LAYER.store(true, Ordering::Relaxed);
}

/// Plays a show on the board until asked again with None. Callable from any thread.
pub fn request_try(show: Option<ShowBytes>) {
    *TRY_REQUEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(show);
}

/// Why the board couldn't be used.
struct Problem {
    message: String,
    /// The board is plugged in but needs MiniBoard's firmware put on it.
    needs_firmware: bool,
}

/// Runs forever on its own thread, reconnecting whenever the board goes away.
pub fn run() {
    let mut state = State::new();
    let mut missing_since: Option<Instant> = None;
    let mut reported_missing = false;
    // The Firmware page opens by itself once per run, not every time the board is seen.
    let mut offered_firmware = false;
    loop {
        state.reload_if_changed();
        match connect() {
            Ok(board) => {
                log::info("Board: connected.");
                missing_since = None;
                reported_missing = false;
                if let Err(e) = state.session(board) {
                    log::error(&format!("{e} Waiting for the board to come back."));
                }
                state.release_all();
            }
            Err(problem) => {
                let since = *missing_since.get_or_insert_with(Instant::now);
                let asked = SHOW_LAYER.swap(false, Ordering::Relaxed);
                if asked || (!reported_missing && since.elapsed() >= MISSING_GRACE) {
                    if !reported_missing {
                        log::error(&problem.message);
                    }
                    let title = if problem.needs_firmware {
                        "MiniBoard needs new firmware"
                    } else {
                        "MiniBoard not connected"
                    };
                    overlay::show(
                        View::Message {
                            title: title.into(),
                            body: problem.message,
                        },
                        MESSAGE_TIME,
                    );
                    if problem.needs_firmware && !offered_firmware {
                        offered_firmware = true;
                        tray::open_settings_window(Some("firmware"));
                    }
                    reported_missing = true;
                }
                thread::sleep(RECONNECT_DELAY);
            }
        }
    }
}

fn connect() -> Result<Board, Problem> {
    let missing = |message: String| {
        // A board running other firmware, or waiting in flashing mode, looks missing.
        let needs_firmware = matches!(flash::find(), Found::OtherFirmware | Found::Bootloader);
        Problem {
            message: if needs_firmware {
                "The board doesn't run MiniBoard's firmware. Put it on with the Firmware page \
                 in the settings window."
                    .into()
            } else {
                message
            },
            needs_firmware,
        }
    };
    let mut board = Board::open().map_err(missing)?;
    let version = board.hello().map_err(missing)?;
    if version != PROTOCOL_VERSION {
        return Err(Problem {
            message: format!(
                "Board: its firmware speaks protocol version {version}, this program needs \
                 {PROTOCOL_VERSION}. Flash the new firmware with the Firmware page in the \
                 settings window."
            ),
            needs_firmware: true,
        });
    }
    Ok(board)
}

impl State {
    fn new() -> State {
        let config = config::load().unwrap_or_else(|e| {
            report_settings_error(&e);
            Config::empty()
        });
        State {
            config,
            modified: config::modified(),
            layer: 0,
            numbers: None,
            pressed: [false; BUTTON_COUNT],
            waiting: [None; BUTTON_COUNT],
            effect: None,
            trying: None,
        }
    }

    /// Handles the board until it is unplugged or stops answering.
    fn session(&mut self, board: Board) -> Result<(), String> {
        let (mut reader, writer) = board.split();
        let (commands, commands_in) = mpsc::channel();
        let write_failed = Arc::new(AtomicBool::new(false));
        let failed = Arc::clone(&write_failed);
        thread::spawn(move || write_board(writer, commands_in, &failed));

        // The shows first, so the lights never name a slot that isn't written yet.
        let _ = commands.send(Command::Shows(self.show_bytes()));
        if let Some(show) = self.trying {
            let _ = commands.send(Command::Try(show));
        }
        let _ = commands.send(Command::Lights(self.lights()));
        self.show_current();
        let mut settings_checked = Instant::now();

        loop {
            if write_failed.load(Ordering::Relaxed) {
                return Err("USB: writing to MiniBoard failed.".into());
            }
            let mut changed = false;
            for event in reader.read(READ_TIMEOUT_MS)? {
                self.handle(event);
                changed = true;
            }
            changed |= self.check_hold();
            if SHOW_LAYER.swap(false, Ordering::Relaxed) {
                self.show_current();
            }
            let request = TRY_REQUEST.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(request) = request {
                self.trying = request;
                if let Some(show) = request {
                    let _ = commands.send(Command::Try(show));
                }
                changed = true;
            }
            if settings_checked.elapsed() >= SETTINGS_CHECK {
                settings_checked = Instant::now();
                // A show tried from a settings window that has closed stops with it.
                if self.trying.is_some() && !crate::editor::is_open() {
                    self.trying = None;
                    changed = true;
                }
                let shows = self.show_bytes();
                if self.reload_if_changed() {
                    if self.show_bytes() != shows {
                        let _ = commands.send(Command::Shows(self.show_bytes()));
                    }
                    self.show_current();
                    changed = true;
                }
            }
            if changed {
                let _ = commands.send(Command::Lights(self.lights()));
            }
        }
    }

    fn handle(&mut self, event: KeyEvent) {
        let button = event.button;
        self.pressed[button] = event.pressed;
        if event.pressed {
            *LAST_PRESS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
            if self.has_hold(button) {
                // A tap or a hold: decided by how long it stays down.
                self.waiting[button] = Some(Waiting {
                    since: Instant::now(),
                    layer: self.layer,
                    held: false,
                });
            } else {
                self.tap(button, self.layer);
            }
        } else if let Some(waiting) = self.waiting[button].take()
            && !waiting.held
        {
            self.tap(button, waiting.layer);
        }
    }

    /// Whether holding the button does something, so its tap must wait for release.
    fn has_hold(&self, button: usize) -> bool {
        match self.numbers {
            Some(exit) => button == exit,
            None => self.config.layers[self.layer].buttons[button]
                .as_ref()
                .is_some_and(|b| b.hold.is_some()),
        }
    }

    /// Runs hold actions for buttons held long enough; true when something changed.
    fn check_hold(&mut self) -> bool {
        let mut changed = false;
        for button in 0..BUTTON_COUNT {
            if let Some(waiting) = &mut self.waiting[button]
                && !waiting.held
                && waiting.since.elapsed() >= self.config.hold
            {
                waiting.held = true;
                let layer = waiting.layer;
                self.hold(button, layer);
                changed = true;
            }
        }
        changed
    }

    fn tap(&mut self, button: usize, layer: usize) {
        if self.numbers.is_some() {
            KeyCombo::digit(DIGITS[button]).press();
        } else {
            self.run(button, layer, false);
        }
    }

    fn hold(&mut self, button: usize, layer: usize) {
        match self.numbers {
            Some(exit) if button == exit => {
                self.numbers = None;
                self.show_current();
            }
            Some(_) => {}
            None => self.run(button, layer, true),
        }
    }

    fn run(&mut self, button: usize, layer: usize, held: bool) {
        // The settings may have been reloaded while the button was down.
        let Some(Some(found)) = self.config.layers.get(layer).map(|l| &l.buttons[button]) else {
            return;
        };
        let action = if held { &found.hold } else { &found.tap };
        let Some(action) = action else { return };
        match action.kind {
            // The same light show again stops it; another one replaces it.
            ActionKind::Show(show) => {
                self.effect = if self.effect == Some(show) {
                    None
                } else {
                    Some(show)
                }
            }
            ActionKind::Layer(target) => {
                let count = self.config.layers.len();
                self.layer = match target {
                    LayerTarget::Next => (self.layer + 1) % count,
                    LayerTarget::Previous => (self.layer + count - 1) % count,
                    LayerTarget::Go(to) => to.min(count - 1),
                };
                if !self.config.keep_shows_running {
                    self.effect = None;
                }
                self.show_current();
            }
            ActionKind::Numbers => {
                self.numbers = Some(button);
                self.show_current();
            }
            _ => actions::run(&action.kind),
        }
    }

    fn release_all(&mut self) {
        self.pressed = [false; BUTTON_COUNT];
        self.waiting = [None; BUTTON_COUNT];
    }

    /// Reloads the settings when the file has changed; true when new settings are in use.
    fn reload_if_changed(&mut self) -> bool {
        let modified = config::modified();
        if modified == self.modified {
            return false;
        }
        self.modified = modified;
        // Editors can save in two steps, so give a failed read one more try.
        let loaded = config::load().or_else(|_| {
            thread::sleep(Duration::from_millis(300));
            self.modified = config::modified();
            config::load()
        });
        match loaded {
            Ok(config) => {
                self.config = config;
                if self.layer >= self.config.layers.len() {
                    self.layer = 0;
                }
                // The shows may have moved; a button starts the right one again.
                if matches!(self.effect, Some(ShowId::Custom(_))) {
                    self.effect = None;
                }
                log::info("Settings: loaded.");
                true
            }
            Err(e) => {
                report_settings_error(&e);
                false
            }
        }
    }

    fn show_current(&self) {
        let view = if let Some(exit) = self.numbers {
            let mut cells: [String; BUTTON_COUNT] = DIGITS.map(|d| d.to_string());
            cells[exit] = format!("{}\nHold: back", DIGITS[exit]);
            View::Grid {
                title: "Numbers".into(),
                accent: self.config.numbers_color,
                cells,
            }
        } else {
            let layer = &self.config.layers[self.layer];
            let mut cells: [String; BUTTON_COUNT] = Default::default();
            for (cell, button) in cells.iter_mut().zip(&layer.buttons) {
                if let Some(button) = button {
                    *cell = button.overlay_label();
                }
            }
            let title = format!(
                "{}  ({}/{})",
                layer.name,
                self.layer + 1,
                self.config.layers.len()
            );
            View::Grid {
                title,
                accent: layer.color,
                cells,
            }
        };
        overlay::show(view, self.config.overlay);
    }

    /// The layer's lighting, white on pressed buttons; a light show a button started, or
    /// one being tried, covers it on the board. Number mode always shows its colours.
    fn lights(&self) -> Lights {
        let mut colors = [[0u8; 3]; BUTTON_COUNT];
        let mut show = self.effect;
        let lit = if let Some(exit) = self.numbers {
            colors = [dim(self.config.numbers_color); BUTTON_COUNT];
            colors[exit] = self.config.numbers_color;
            true
        } else {
            let layer = &self.config.layers[self.layer];
            match layer.lighting.unwrap_or(self.config.lighting) {
                Lighting::Off => false,
                Lighting::LayerColors => {
                    // Dim on buttons that do something; full on the way to other layers.
                    for (color, button) in colors.iter_mut().zip(&layer.buttons) {
                        if let Some(button) = button {
                            *color = if button.navigates() {
                                layer.color
                            } else {
                                dim(layer.color)
                            };
                        }
                    }
                    true
                }
                Lighting::Solid(color) => {
                    colors = [color; BUTTON_COUNT];
                    true
                }
                Lighting::Show(lighting) => {
                    show = show.or(Some(lighting));
                    false
                }
            }
        };
        if lit {
            for (color, &pressed) in colors.iter_mut().zip(&self.pressed) {
                if pressed {
                    *color = WHITE;
                }
            }
        }
        let effect = if self.trying.is_some() {
            EFFECT_TRY
        } else {
            ShowId::code(show)
        };
        Lights { colors, effect }
    }

    fn show_bytes(&self) -> Vec<ShowBytes> {
        self.config.shows.iter().map(|s| s.to_bytes()).collect()
    }
}

/// Writes to the board on its own thread, so writing never delays reading.
/// Traffic is kept small, since heavy writing can jam the board's USB channel: only the
/// newest lights, one light show message each heartbeat to keep the board online, every
/// LED again now and then to repair an update the board missed, and shows only where the
/// board's copy differs.
fn write_board(mut writer: Writer, commands: Receiver<Command>, failed: &AtomicBool) {
    let mut current: Option<Lights> = None;
    let mut result = Ok(());
    let mut last_beat = Instant::now();
    let mut last_full = Instant::now();
    while result.is_ok() {
        let next = commands.recv_timeout(HEARTBEAT.saturating_sub(last_beat.elapsed()));
        if QUITTING.load(Ordering::Relaxed) {
            return;
        }
        match next {
            Ok(first) => {
                // Shows are written in order; of the lights, only the newest are sent.
                let mut lights = None;
                for command in std::iter::once(first).chain(commands.try_iter()) {
                    if result.is_err() {
                        break;
                    }
                    match command {
                        Command::Lights(next) => lights = Some(next),
                        Command::Shows(shows) => result = sync_shows(&mut writer, &shows),
                        Command::Try(show) => result = writer.write_show(None, &show),
                    }
                }
                if let (Some(next), Ok(())) = (lights, &result) {
                    result = match current {
                        None => send_all(&mut writer, next),
                        Some(old) => writer.set_leds(&next.colors, false).and_then(|()| {
                            if next.effect != old.effect {
                                writer.set_effect(next.effect)
                            } else {
                                Ok(())
                            }
                        }),
                    };
                    current = Some(next);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some(current) = current {
                    if last_full.elapsed() >= FULL_RESEND {
                        result = send_all(&mut writer, current);
                        last_full = Instant::now();
                    } else {
                        result = writer.set_effect(current.effect);
                    }
                }
                last_beat = Instant::now();
            }
            // The session ended.
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
    if let Err(e) = result {
        log::error(&e);
    }
    failed.store(true, Ordering::Relaxed);
}

/// Stores each show in its slot, writing only those whose copy on the board differs.
fn sync_shows(writer: &mut Writer, shows: &[ShowBytes]) -> Result<(), String> {
    let on_board = writer.show_crcs(shows.len())?;
    let mut written = 0;
    for (slot, (show, crc)) in shows.iter().zip(on_board).enumerate() {
        if lightshow::crc(show) != crc {
            writer.write_show(Some(slot), show)?;
            written += 1;
        }
    }
    if written > 0 {
        log::info(&format!("Board: stored {written} light shows."));
    }
    Ok(())
}

fn send_all(writer: &mut Writer, lights: Lights) -> Result<(), String> {
    writer.set_leds(&lights.colors, true)?;
    writer.set_effect(lights.effect)
}

fn report_settings_error(error: &str) {
    log::error(error);
    let body = format!("{error}\n\nThe last working settings stay in use.");
    overlay::show(
        View::Message {
            title: "Settings error".into(),
            body,
        },
        MESSAGE_TIME,
    );
}

fn dim(color: Rgb) -> Rgb {
    color.map(|c| c / 6)
}
