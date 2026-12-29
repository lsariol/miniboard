//! The MiniBoard's Raw HID protocol: button state in, LED colours and light shows out.
//!
//! Each report is one 8-byte message, which is one USB packet on the board's software
//! USB. The board sends its whole button state (held buttons and a press count per
//! button), so a lost or merged message never loses a press or leaves a button stuck.
//! Light shows are stored on the board a few bytes at a time, each part answered before
//! the next is sent, since a stream of messages can jam its USB channel.
//!
//! Messages to the board go over the control endpoint as SET_REPORT requests. When the
//! board's software USB fumbles a packet there, Windows recovers the endpoint by itself;
//! the interrupt endpoint instead stays stuck until the board drops off USB. Only the
//! hello and flashing-mode messages use the interrupt endpoint, since every firmware
//! version understands them there.

use std::ffi::CStr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};
use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_SetOutputReport;
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileA, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};

use crate::lightshow::SHOW_SIZE;
use crate::log;

pub const VENDOR_ID: u16 = 0x20A0;
pub const PRODUCT_ID: u16 = 0x422D;
pub const RAW_USAGE_PAGE: u16 = 0xFF60;
const RAW_USAGE: u16 = 0x61;
const MESSAGE_SIZE: usize = 8;
/// The firmware version this program talks to; raised whenever the messages change.
pub const PROTOCOL_VERSION: u8 = 9;
pub const BUTTON_COUNT: usize = 9;
/// How many light shows made in the program the board stores.
pub const SHOW_SLOTS: usize = 24;
/// Effect codes for those shows: the one being tried out, then one per slot.
pub const EFFECT_TRY: u8 = 0x0F;
pub const EFFECT_SLOT_FIRST: u8 = 0x10;
const TRY_SLOT: u8 = 0xFF;
const SHOW_CHUNK: usize = 5;
const REPLY_TIMEOUT: Duration = Duration::from_millis(600);
/// The pauses before sending a failed message again. The board's software USB loses a
/// packet now and then; the retries end well before the board's 3-second wait for a
/// message, after which it drops off USB and comes back.
const RETRY_WAITS: [Duration; 3] = [
    Duration::from_millis(50),
    Duration::from_millis(200),
    Duration::from_millis(500),
];

const RETRY_LOG_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

const MSG_HELLO: u8 = 0x01;
const MSG_STATE: u8 = 0x03;
const MSG_SET_LEDS: u8 = 0x12;
const MSG_EFFECT: u8 = 0x13;
const MSG_GOODBYE: u8 = 0x14;
const MSG_SHOW_WRITE: u8 = 0x15;
const MSG_SHOW_CRC: u8 = 0x16;
const MSG_BOOTLOADER: u8 = 0x7F;

pub type Rgb = [u8; 3];
type Message = [u8; MESSAGE_SIZE];

/// A button going down or up; buttons are numbered 0-8 from top-left, row by row.
#[derive(Debug, PartialEq)]
pub struct KeyEvent {
    pub button: usize,
    pub pressed: bool,
}

/// Two handles on the board, so reading button presses never waits behind LED writes.
pub struct Board {
    reader: Reader,
    writer: Writer,
}

pub struct Reader {
    device: HidDevice,
    keys: KeyTracker,
}

pub struct Writer {
    device: HidDevice,
    output: OutputHandle,
    leds_sent: [Option<Rgb>; BUTTON_COUNT],
}

impl Board {
    /// Opens the board's Raw HID interface, not its keyboard interface.
    pub fn open() -> Result<Board, String> {
        let api =
            HidApi::new().map_err(|e| format!("USB: could not start the HID library ({e})."))?;
        let info = api
            .device_list()
            .find(|d| {
                d.vendor_id() == VENDOR_ID
                    && d.product_id() == PRODUCT_ID
                    && d.usage_page() == RAW_USAGE_PAGE
                    && d.usage() == RAW_USAGE
            })
            .ok_or(
                "USB: MiniBoard not found. Check it is plugged in and runs the Raw HID firmware.",
            )?;
        let open = || {
            info.open_device(&api).map_err(|e| {
                format!("USB: could not open MiniBoard ({e}). Replug it and try again.")
            })
        };
        Ok(Board {
            reader: Reader {
                device: open()?,
                keys: KeyTracker::default(),
            },
            writer: Writer {
                device: open()?,
                output: OutputHandle::open(info.path())?,
                leds_sent: [None; BUTTON_COUNT],
            },
        })
    }

    /// Asks the board for its protocol version.
    pub fn hello(&mut self) -> Result<u8, String> {
        self.writer
            .send_interrupt(&[MSG_HELLO, 0, 0, 0, 0, 0, 0, 0])?;
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if let Some(message) = self.reader.read_message(200)?
                && message[0] == MSG_HELLO
            {
                return Ok(message[1]);
            }
        }
        Err("USB: MiniBoard did not answer. Replug it and try again.".into())
    }

    pub fn enter_bootloader(&mut self) -> Result<(), String> {
        self.writer
            .send_interrupt(&[MSG_BOOTLOADER, b'B', b'O', b'O', b'T', 0, 0, 0])
    }

    /// Tells the board the program is closing, so it shows itself offline right away.
    pub fn goodbye(&mut self) -> Result<(), String> {
        self.writer.send(&[MSG_GOODBYE, 0, 0, 0, 0, 0, 0, 0])
    }

    pub fn split(self) -> (Reader, Writer) {
        (self.reader, self.writer)
    }
}

impl Reader {
    /// Waits up to `timeout_ms` for button changes.
    pub fn read(&mut self, timeout_ms: i32) -> Result<Vec<KeyEvent>, String> {
        Ok(match self.read_message(timeout_ms)? {
            Some(message) => self.keys.feed(&message),
            None => Vec::new(),
        })
    }

    fn read_message(&self, timeout_ms: i32) -> Result<Option<Message>, String> {
        read_message(&self.device, timeout_ms)
    }
}

fn read_message(device: &HidDevice, timeout_ms: i32) -> Result<Option<Message>, String> {
    let mut buf = [0u8; MESSAGE_SIZE + 1];
    let n = device
        .read_timeout(&mut buf, timeout_ms)
        .map_err(|e| format!("USB: reading from MiniBoard failed ({e})."))?;
    // Windows may put the report ID (0) first.
    let data = if n == MESSAGE_SIZE + 1 {
        &buf[1..]
    } else {
        &buf[..n]
    };
    Ok(data.try_into().ok())
}

impl Writer {
    /// Sends the LEDs that differ from what was last sent, or all of them when `all` is set.
    /// Each message carries two neighbouring LEDs.
    pub fn set_leds(&mut self, colors: &[Rgb; BUTTON_COUNT], all: bool) -> Result<(), String> {
        let changed = |i: usize| i < BUTTON_COUNT && self.leds_sent[i] != Some(colors[i]);
        let messages: Vec<Message> = (0..BUTTON_COUNT)
            .step_by(2)
            .filter(|&first| all || changed(first) || changed(first + 1))
            .map(|first| {
                let a = colors[first];
                let b = colors.get(first + 1).copied().unwrap_or_default();
                [
                    MSG_SET_LEDS,
                    first as u8,
                    a[0],
                    a[1],
                    a[2],
                    b[0],
                    b[1],
                    b[2],
                ]
            })
            .collect();
        for message in &messages {
            self.send(message)?;
        }
        self.leds_sent = colors.map(Some);
        Ok(())
    }

    /// Starts a light show on the board, or stops it with 0, and sets the brightness of
    /// everything it shows. One message, so it doubles as the heartbeat that keeps the
    /// board online.
    pub fn set_effect(&mut self, code: u8, brightness: u8) -> Result<(), String> {
        self.send(&[MSG_EFFECT, code, brightness, 0, 0, 0, 0, 0])
    }

    /// Stores a light show in a slot, or in the board's memory for trying out when
    /// `slot` is None. A running show that changes keeps going with the change.
    pub fn write_show(
        &mut self,
        slot: Option<usize>,
        bytes: &[u8; SHOW_SIZE],
    ) -> Result<(), String> {
        let slot = match slot {
            Some(slot) if slot < SHOW_SLOTS => slot as u8,
            Some(slot) => return Err(format!("Board: there is no light show slot {slot}.")),
            None => TRY_SLOT,
        };
        for offset in (0..SHOW_SIZE).step_by(SHOW_CHUNK) {
            let mut message = [MSG_SHOW_WRITE, slot, offset as u8, 0, 0, 0, 0, 0];
            let end = (offset + SHOW_CHUNK).min(SHOW_SIZE);
            message[3..3 + end - offset].copy_from_slice(&bytes[offset..end]);
            let reply = self.request(&message, |r| {
                r[0] == MSG_SHOW_WRITE && r[1] == slot && r[2] == offset as u8
            })?;
            if reply[3] != 1 {
                return Err(
                    "Board: it refused the light show. Flash the matching firmware.".into(),
                );
            }
        }
        Ok(())
    }

    /// The CRC of each of the first `count` slots, to tell which need writing.
    pub fn show_crcs(&mut self, count: usize) -> Result<Vec<u16>, String> {
        let count = count.min(SHOW_SLOTS);
        let mut crcs = Vec::with_capacity(count);
        for first in (0..count).step_by(3) {
            let message = [MSG_SHOW_CRC, first as u8, 0, 0, 0, 0, 0, 0];
            let reply = self.request(&message, |r| r[0] == MSG_SHOW_CRC && r[1] == first as u8)?;
            for i in 0..3.min(count - first) {
                crcs.push(u16::from_le_bytes([reply[2 + i * 2], reply[3 + i * 2]]));
            }
        }
        Ok(crcs)
    }

    /// Sends a message and waits for the board's answer to it. The answer is read from
    /// this handle, which gets its own copy of everything the board sends, so the reader
    /// never sees a gap.
    fn request(
        &mut self,
        message: &Message,
        is_answer: impl Fn(&Message) -> bool,
    ) -> Result<Message, String> {
        self.send(message)?;
        let deadline = Instant::now() + REPLY_TIMEOUT;
        while Instant::now() < deadline {
            if let Some(reply) = read_message(&self.device, 50)?
                && is_answer(&reply)
            {
                return Ok(reply);
            }
        }
        Err("USB: MiniBoard didn't answer while storing light shows.".into())
    }

    /// Sends a message over the control endpoint, trying again if it fails.
    fn send(&self, message: &Message) -> Result<(), String> {
        let buf = report(message);
        let Err(first) = self.output.send(&buf) else {
            return Ok(());
        };
        let mut last = first.to_string();
        for wait in RETRY_WAITS {
            std::thread::sleep(wait);
            match self.output.send(&buf) {
                Ok(()) => {
                    count_retry();
                    return Ok(());
                }
                Err(e) => last = e.to_string(),
            }
        }
        Err(format!(
            "USB: writing to MiniBoard failed ({first}), and {} retries failed too ({last}).",
            RETRY_WAITS.len()
        ))
    }

    /// Sends a message over the interrupt endpoint, which older firmware also reads.
    fn send_interrupt(&self, message: &Message) -> Result<(), String> {
        self.device
            .write(&report(message))
            .map(|_| ())
            .map_err(|e| format!("USB: writing to MiniBoard failed ({e})."))
    }
}

/// Messages that only arrived on a later try, and when the first of them did.
static RETRIES: Mutex<Option<(u32, Instant)>> = Mutex::new(None);

/// A few a day are normal, so they are logged as one number a day.
fn count_retry() {
    let mut retries = RETRIES.lock().unwrap_or_else(|e| e.into_inner());
    let (count, since) = retries.get_or_insert((0, Instant::now()));
    *count += 1;
    let due = since.elapsed() >= RETRY_LOG_EVERY;
    drop(retries);
    if due {
        log_retries();
    }
}

/// Logs how many messages needed another try since this was last logged, if any did.
pub fn log_retries() {
    let retries = RETRIES.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((count, since)) = retries {
        let hours = since.elapsed().as_secs() / 3600;
        log::info(&format!(
            "USB: {count} messages to the board needed another try in the last {hours} hours. All arrived."
        ));
    }
}

/// A Windows handle on the board for output reports. hidapi's own call sizes the report
/// by the board's feature reports, which it has none of, so Windows refuses it.
struct OutputHandle(HANDLE);

// The handle is only used from the thread that owns the Writer.
unsafe impl Send for OutputHandle {}

impl OutputHandle {
    fn open(path: &CStr) -> Result<OutputHandle, String> {
        // SAFETY: the path is a valid C string and the other arguments are plain values.
        let handle = unsafe {
            CreateFileA(
                path.as_ptr().cast(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(format!(
                "USB: could not open MiniBoard ({}). Replug it and try again.",
                std::io::Error::last_os_error()
            ));
        }
        Ok(OutputHandle(handle))
    }

    /// Sends one report, report ID first, as a SET_REPORT request.
    fn send(&self, report: &[u8]) -> std::io::Result<()> {
        // SAFETY: the handle is open and the buffer outlives the call.
        let sent =
            unsafe { HidD_SetOutputReport(self.0, report.as_ptr().cast(), report.len() as u32) };
        if sent {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
}

impl Drop for OutputHandle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by CreateFileA and is closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

/// A message as Windows sends it: the report ID first, which is 0 since Raw HID has none.
fn report(message: &Message) -> [u8; MESSAGE_SIZE + 1] {
    let mut buf = [0u8; MESSAGE_SIZE + 1];
    buf[1..].copy_from_slice(message);
    buf
}

/// Turns state messages into press and release events by comparing them with the last one.
#[derive(Default)]
struct KeyTracker {
    last: Option<(u16, [u8; BUTTON_COUNT])>,
}

impl KeyTracker {
    fn feed(&mut self, message: &Message) -> Vec<KeyEvent> {
        if message[0] != MSG_STATE {
            return Vec::new();
        }
        let held = u16::from_le_bytes([message[1], message[2]]);
        let counts: [u8; BUTTON_COUNT] =
            std::array::from_fn(|i| (message[3 + i / 2] >> ((i % 2) * 4)) & 0x0F);
        // The first message after connecting is only the starting point.
        let Some((old_held, old_counts)) = self.last.replace((held, counts)) else {
            return Vec::new();
        };

        let mut events = Vec::new();
        for button in 0..BUTTON_COUNT {
            let was_held = old_held & (1 << button) != 0;
            let now_held = held & (1 << button) != 0;
            let presses = counts[button].wrapping_sub(old_counts[button]) & 0x0F;
            let event = |pressed| KeyEvent { button, pressed };
            if presses == 0 {
                if was_held != now_held {
                    events.push(event(now_held));
                }
                continue;
            }
            // Several presses can arrive in one message: replay each one in order.
            if was_held {
                events.push(event(false));
            }
            for n in 0..presses {
                events.push(event(true));
                if n + 1 < presses || !now_held {
                    events.push(event(false));
                }
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a board with MiniBoard's firmware plugged in: cargo test -- --ignored
    /// Uses the last slot, and leaves it empty.
    #[test]
    #[ignore]
    fn stores_shows_on_the_board() {
        use crate::lightshow::{Block, BlockKind, Show, crc};
        let mut board = Board::open().unwrap();
        assert_eq!(board.hello().unwrap(), PROTOCOL_VERSION);
        let (_reader, mut writer) = board.split();
        let slot = SHOW_SLOTS - 1;
        let show = Show {
            name: "Test".into(),
            blocks: vec![Block {
                kind: BlockKind::Breathe,
                ..Block::default()
            }],
        }
        .to_bytes();
        writer.write_show(Some(slot), &show).unwrap();
        assert_eq!(writer.show_crcs(SHOW_SLOTS).unwrap()[slot], crc(&show));
        let empty = [0xFF; SHOW_SIZE];
        writer.write_show(Some(slot), &empty).unwrap();
        assert_eq!(writer.show_crcs(SHOW_SLOTS).unwrap()[slot], crc(&empty));
        assert!(writer.write_show(Some(SHOW_SLOTS), &show).is_err());
    }

    fn state(held: u16, counts: [u8; BUTTON_COUNT]) -> Message {
        let mut m = [MSG_STATE, 0, 0, 0, 0, 0, 0, 0];
        m[1..3].copy_from_slice(&held.to_le_bytes());
        for (i, c) in counts.iter().enumerate() {
            m[3 + i / 2] |= (c & 0x0F) << ((i % 2) * 4);
        }
        m
    }

    fn ev(button: usize, pressed: bool) -> KeyEvent {
        KeyEvent { button, pressed }
    }

    #[test]
    fn first_message_is_only_a_baseline() {
        let mut keys = KeyTracker::default();
        assert!(keys.feed(&state(1 << 3, [0; 9])).is_empty());
    }

    #[test]
    fn press_and_release() {
        let mut keys = KeyTracker::default();
        keys.feed(&state(0, [0; 9]));
        let mut counts = [0; 9];
        counts[4] = 1;
        assert_eq!(keys.feed(&state(1 << 4, counts)), vec![ev(4, true)]);
        assert_eq!(keys.feed(&state(0, counts)), vec![ev(4, false)]);
    }

    #[test]
    fn repeated_state_changes_nothing() {
        let mut keys = KeyTracker::default();
        keys.feed(&state(0, [0; 9]));
        let mut counts = [0; 9];
        counts[2] = 1;
        keys.feed(&state(1 << 2, counts));
        assert!(keys.feed(&state(1 << 2, counts)).is_empty());
    }

    #[test]
    fn merged_taps_are_all_replayed() {
        let mut keys = KeyTracker::default();
        keys.feed(&state(0, [0; 9]));
        let mut counts = [0; 9];
        counts[1] = 3;
        let expected = vec![
            ev(1, true),
            ev(1, false),
            ev(1, true),
            ev(1, false),
            ev(1, true),
            ev(1, false),
        ];
        assert_eq!(keys.feed(&state(0, counts)), expected);
    }

    #[test]
    fn a_held_button_pressed_again_is_released_first() {
        let mut keys = KeyTracker::default();
        let mut counts = [0; 9];
        counts[5] = 1;
        keys.feed(&state(1 << 5, counts));
        // Released and pressed again between two messages.
        counts[5] = 2;
        assert_eq!(
            keys.feed(&state(1 << 5, counts)),
            vec![ev(5, false), ev(5, true)]
        );
    }

    #[test]
    fn counts_wrap_around() {
        let mut keys = KeyTracker::default();
        let mut counts = [0; 9];
        counts[0] = 15;
        keys.feed(&state(0, counts));
        counts[0] = 1;
        // Two presses (15 -> 0 -> 1), each a press and a release.
        assert_eq!(keys.feed(&state(0, counts)).len(), 4);
    }
}
