//! Turns button events into layer changes, number mode, actions and LED colours.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex};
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
// Without a board, it's looked for this often for a while after a USB device comes or goes,
// and otherwise only now and then, since looking means asking every USB input device.
const EAGER_SEARCH: Duration = Duration::from_secs(10);
const IDLE_SEARCH: Duration = Duration::from_secs(30);
const STOP_WAIT: Duration = Duration::from_secs(1);
// Short, so a held button is noticed on time.
const READ_TIMEOUT_MS: i32 = 10;
/// Digits by button in number mode, laid out like a keyboard's number pad.
const DIGITS: [u8; BUTTON_COUNT] = [1, 2, 3, 4, 5, 6, 7, 8, 9];
const WHITE: Rgb = [255, 255, 255];

/// Set by the tray icon to see the current layer again.
static SHOW_LAYER: AtomicBool = AtomicBool::new(false);
/// Set when the program is closing, so nothing is sent after the goodbye.
static QUITTING: AtomicBool = AtomicBool::new(false);
/// Set once the controller has let go of every key, after QUITTING.
static STOPPED: AtomicBool = AtomicBool::new(false);
/// Set while Windows is locked.
static LOCKED: AtomicBool = AtomicBool::new(false);
/// Cuts short the wait between searches for the board.
static WAKE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// A show the settings window wants tried on the board, or None to stop trying; taken by
/// the controller.
static TRY_REQUEST: Mutex<Option<Option<ShowBytes>>> = Mutex::new(None);

type ShowBytes = [u8; SHOW_SIZE];

/// What the LEDs should show: the program's colours, or a light show the board draws.
#[derive(Clone, Copy)]
struct Lights {
    colors: [Rgb; BUTTON_COUNT],
    effect: u8,
    /// 0 is dark.
    brightness: u8,
}

/// Why the layer box is shown.
#[derive(Clone, Copy, PartialEq)]
enum Reason {
    /// The person asked to see it.
    Asked,
    /// The layer or the settings changed.
    Changed,
    /// The board connected; a message on screen is more useful.
    Connected,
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
    /// Keys that stay down until their button is let go.
    down: [Option<KeyCombo>; BUTTON_COUNT],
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
    wake();
}

/// Tells the controller Windows was locked or unlocked. Callable from any thread.
pub fn set_locked(locked: bool) {
    LOCKED.store(locked, Ordering::Relaxed);
}

/// Looks for the board right away, such as when a USB device was plugged in.
pub fn wake() {
    *WAKE.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
    WAKE.1.notify_all();
}

/// Waits up to `timeout`; true when woken.
fn wait_for_wake(timeout: Duration) -> bool {
    let woken = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
    let (mut woken, _) = WAKE
        .1
        .wait_timeout_while(woken, timeout, |woken| !*woken)
        .unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *woken)
}

/// Stops the controller, which lets go of every key it holds down, and waits until it has.
pub fn stop() {
    QUITTING.store(true, Ordering::Relaxed);
    wake();
    let deadline = Instant::now() + STOP_WAIT;
    while !STOPPED.load(Ordering::Acquire) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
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

/// Runs on its own thread until `stop`, reconnecting whenever the board goes away.
pub fn run() {
    let mut state = State::new();
    let mut missing_since: Option<Instant> = None;
    let mut reported_missing = false;
    let mut eager_until = Instant::now() + EAGER_SEARCH;
    let mut next_search = Instant::now();
    while !QUITTING.load(Ordering::Relaxed) {
        state.reload_if_changed();
        if flash::in_progress() {
            // The settings window has the board; it's missing on purpose.
            missing_since = None;
            eager_until = Instant::now() + EAGER_SEARCH;
            next_search = Instant::now();
        } else if Instant::now() >= next_search {
            match connect() {
                Ok(board) => {
                    log::info("Board: connected.");
                    tray::set_needs_firmware(false);
                    // A message about the missing board has had its day.
                    let reason = if reported_missing {
                        Reason::Changed
                    } else {
                        Reason::Connected
                    };
                    missing_since = None;
                    reported_missing = false;
                    if let Err(e) = state.session(board, reason) {
                        log::error(&format!("{e} Waiting for the board to come back."));
                    }
                    state.release_all();
                    eager_until = Instant::now() + EAGER_SEARCH;
                }
                Err(problem) => {
                    tray::set_needs_firmware(problem.needs_firmware);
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
                        overlay::show(View::problem(title, problem.message), MESSAGE_TIME);
                        reported_missing = true;
                    }
                }
            }
            let eager = Instant::now() < eager_until;
            next_search = Instant::now() + if eager { RECONNECT_DELAY } else { IDLE_SEARCH };
        }
        if QUITTING.load(Ordering::Relaxed) {
            break;
        }
        if wait_for_wake(RECONNECT_DELAY) {
            eager_until = Instant::now() + EAGER_SEARCH;
            next_search = Instant::now();
        }
    }
    STOPPED.store(true, Ordering::Release);
}

fn connect() -> Result<Board, Problem> {
    let missing = |message: String| {
        // A board running other firmware, or waiting in flashing mode, looks missing.
        let needs_firmware = matches!(flash::find(), Found::OtherFirmware | Found::Bootloader);
        Problem {
            message: if needs_firmware {
                "The board doesn't run MiniBoard's firmware. To put it on, right-click the \
                 MiniBoard icon and choose \"Update the board's firmware\"."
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
                 {PROTOCOL_VERSION}. To update it, right-click the MiniBoard icon and choose \
                 \"Update the board's firmware\"."
            ),
            needs_firmware: true,
        });
    }
    Ok(board)
}

impl State {
    fn new() -> State {
        let config = config::load().unwrap_or_else(|e| {
            report_settings_error(
                &e,
                "The buttons do nothing until it's fixed. Right-click the MiniBoard icon and \
                 choose Settings.",
            );
            Config::empty()
        });
        overlay::set_place(config.layer_box, config.layer_box_screen);
        State::with(config)
    }

    fn with(config: Config) -> State {
        State {
            config,
            modified: config::modified(),
            layer: 0,
            numbers: None,
            pressed: [false; BUTTON_COUNT],
            down: Default::default(),
            waiting: [None; BUTTON_COUNT],
            effect: None,
            trying: None,
        }
    }

    /// Handles the board until it is unplugged, stops answering, or the program closes.
    fn session(&mut self, board: Board, reason: Reason) -> Result<(), String> {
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
        self.show_current(reason);
        let mut settings_checked = Instant::now();
        let mut locked = LOCKED.load(Ordering::Relaxed);

        while !QUITTING.load(Ordering::Relaxed) {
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
                self.show_current(Reason::Asked);
            }
            if LOCKED.load(Ordering::Relaxed) != locked {
                locked = !locked;
                changed = true;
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
                    self.show_current(Reason::Changed);
                    changed = true;
                }
            }
            if changed {
                let _ = commands.send(Command::Lights(self.lights()));
            }
        }
        Ok(())
    }

    fn handle(&mut self, event: KeyEvent) {
        let button = event.button;
        self.pressed[button] = event.pressed;
        if event.pressed {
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
            return;
        }
        if let Some(keys) = self.down[button].take() {
            keys.let_go();
        }
        if let Some(waiting) = self.waiting[button].take()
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
                self.pressed[button] = false;
                self.numbers = None;
                self.show_current(Reason::Changed);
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
        match &action.kind {
            ActionKind::Keys {
                combo,
                keep_down: true,
            } => {
                combo.hold_down();
                self.down[button] = Some(combo.clone());
            }
            // The same light show again stops it; another one replaces it.
            &ActionKind::Show(show) => {
                self.effect = if self.effect == Some(show) {
                    None
                } else {
                    Some(show)
                }
            }
            &ActionKind::Layer(target) => {
                let count = self.config.layers.len();
                // Still held, it would flash white on the new layer.
                self.pressed[button] = false;
                self.layer = match target {
                    LayerTarget::Next => (self.layer + 1) % count,
                    LayerTarget::Previous => (self.layer + count - 1) % count,
                    LayerTarget::Go(to) => to.min(count - 1),
                };
                if !self.config.keep_shows_running {
                    self.effect = None;
                }
                self.show_current(Reason::Changed);
            }
            ActionKind::Numbers => {
                self.pressed[button] = false;
                self.numbers = Some(button);
                self.show_current(Reason::Changed);
            }
            kind => actions::run(kind),
        }
    }

    fn release_all(&mut self) {
        self.pressed = [false; BUTTON_COUNT];
        self.waiting = [None; BUTTON_COUNT];
        for keys in self.down.iter_mut().filter_map(Option::take) {
            keys.let_go();
        }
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
                overlay::set_place(self.config.layer_box, self.config.layer_box_screen);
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
                report_settings_error(&e, "The last working settings stay in use.");
                false
            }
        }
    }

    fn show_current(&self, reason: Reason) {
        if self.config.layer_box.is_none() && reason != Reason::Asked {
            return;
        }
        let view = if let Some(exit) = self.numbers {
            let mut cells: [String; BUTTON_COUNT] = DIGITS.map(|d| d.to_string());
            cells[exit] = format!("{}\nHold: back", DIGITS[exit]);
            View::Grid {
                title: "Numbers".into(),
                accent: self.config.numbers_color,
                cells: Box::new(cells),
                bright: std::array::from_fn(|i| i == exit),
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
                cells: Box::new(cells),
                bright: std::array::from_fn(|i| {
                    layer.buttons[i].as_ref().is_some_and(|b| b.navigates())
                }),
            }
        };
        if reason == Reason::Connected {
            overlay::show_unless_message(view, self.config.overlay);
        } else {
            overlay::show(view, self.config.overlay);
        }
    }

    /// Whether the button switches layer or starts number mode. Its press already shows in
    /// what the board changes to.
    fn leads_away(&self, button: usize) -> bool {
        self.numbers.is_none()
            && self.config.layers[self.layer].buttons[button]
                .as_ref()
                .is_some_and(|b| b.navigates())
    }

    /// The layer's lighting, white on other pressed buttons; a light show a button started, or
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
            for (button, color) in colors.iter_mut().enumerate() {
                if self.pressed[button] && !self.leads_away(button) {
                    *color = WHITE;
                }
            }
        }
        let effect = if self.trying.is_some() {
            EFFECT_TRY
        } else {
            ShowId::code(show)
        };
        let dark = self.config.lights_off_when_locked && LOCKED.load(Ordering::Relaxed);
        Lights {
            colors,
            effect,
            brightness: if dark { 0 } else { self.config.brightness },
        }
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
                            if (next.effect, next.brightness) != (old.effect, old.brightness) {
                                writer.set_effect(next.effect, next.brightness)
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
                        result = writer.set_effect(current.effect, current.brightness);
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
    writer.set_effect(lights.effect, lights.brightness)
}

fn report_settings_error(error: &str, meanwhile: &str) {
    log::error(error);
    let body = format!("{error}\n\n{meanwhile}");
    overlay::show(View::problem("Settings error", body), MESSAGE_TIME);
}

fn dim(color: Rgb) -> Rgb {
    color.map(|c| c / 6)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    // Only layers and shows, since keys would really be pressed.
    const SETTINGS: &str = r#"
        hold_ms = 150
        lighting = "off"
        [[layers]]
        name = "A"
        color = [60, 0, 0]
        tl = { label = "Next", layer = "next", hold = { label = "123", numbers = true } }
        tm = { label = "Fire", effect = "fire" }
        tr = { label = "B", layer = "B" }
        [[layers]]
        name = "B"
        color = [0, 60, 0]
        lighting = "layer colours"
    "#;

    fn state() -> State {
        State::with(Settings::from_text(SETTINGS).unwrap().to_config().unwrap())
    }

    fn event(state: &mut State, button: usize, pressed: bool) {
        state.handle(KeyEvent { button, pressed });
    }

    fn hold(state: &mut State, button: usize) {
        event(state, button, true);
        thread::sleep(state.config.hold + Duration::from_millis(20));
        assert!(state.check_hold());
        event(state, button, false);
    }

    #[test]
    fn a_button_with_a_hold_action_taps_when_let_go() {
        let mut state = state();
        event(&mut state, 0, true);
        assert_eq!(state.layer, 0);
        event(&mut state, 0, false);
        assert_eq!(state.layer, 1);
        // Without one, it taps at once.
        state.layer = 0;
        event(&mut state, 2, true);
        assert_eq!(state.layer, 1);
    }

    #[test]
    fn holding_starts_number_mode_and_holding_again_leaves_it() {
        let mut state = state();
        hold(&mut state, 0);
        assert_eq!((state.numbers, state.layer), (Some(0), 0));
        hold(&mut state, 0);
        assert_eq!((state.numbers, state.layer), (None, 0));
    }

    #[test]
    fn a_show_starts_and_stops_with_the_same_button() {
        let mut state = state();
        event(&mut state, 1, true);
        assert_ne!(state.lights().effect, 0);
        event(&mut state, 1, false);
        event(&mut state, 1, true);
        assert_eq!(state.lights().effect, 0);
    }

    #[test]
    fn only_buttons_that_stay_on_the_layer_flash_white() {
        let mut state = state();
        state.layer = 1;
        event(&mut state, 4, true);
        assert_eq!(state.lights().colors[4], WHITE);
        event(&mut state, 4, false);
        event(&mut state, 0, true);
        assert_eq!(state.lights().colors[0], [0, 60, 0]);
        event(&mut state, 0, false);
        // Layer B does nothing with the button that led there, which is still held.
        assert_eq!(state.layer, 0);
        event(&mut state, 2, true);
        assert_eq!(state.layer, 1);
        assert_eq!(state.lights().colors[2], [0, 0, 0]);
    }

    #[test]
    fn layer_colours_are_bright_on_buttons_that_switch() {
        let mut state = state();
        assert_eq!(state.lights().colors, [[0; 3]; BUTTON_COUNT]);
        state.layer = 1;
        let lights = state.lights();
        assert_eq!(lights.colors[0], [0, 60, 0]);
        assert_eq!(lights.colors[4], [0, 0, 0]);
    }

    #[test]
    fn the_lights_go_out_while_windows_is_locked() {
        let mut state = state();
        let bright = state.lights().brightness;
        assert_eq!(bright, 255);
        set_locked(true);
        let locked = state.lights().brightness;
        state.config.lights_off_when_locked = false;
        let kept_on = state.lights().brightness;
        set_locked(false);
        assert_eq!((locked, kept_on), (0, bright));
    }
}
