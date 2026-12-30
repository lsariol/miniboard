//! Puts firmware on the board through its bootloader, and tells what state the board is in.
//!
//! The board's bootloader (bootloadHID) is a USB HID device that takes firmware as feature
//! reports: report 1 tells the page and flash size, report 2 writes 128 bytes at an
//! address, and sending report 1 starts the new firmware.

use std::thread;
use std::time::{Duration, Instant};

use hidapi::{DeviceInfo, HidApi, HidDevice};

use crate::board::{Board, PRODUCT_ID, RAW_USAGE_PAGE, VENDOR_ID};
use crate::instance::NamedMutex;

const BOOT_VENDOR_ID: u16 = 0x16C0;
const BOOT_PRODUCT_ID: u16 = 0x05DF;
const BOOT_PRODUCT: &str = "HIDBoot";
/// Exists while a settings window is flashing, so the running copy leaves the board alone.
const FLASHING: &str = "Local\\MiniBoardFlashing";
const BLOCK: usize = 128;
// Every feature report is sent at the longest report's size (1 + 3 + 128), as Windows expects.
const REPORT_SIZE: usize = 1 + 3 + BLOCK;
// The bootloader lives in the top 4 KB of flash and is never written.
const BOOTLOADER_SPACE: usize = 4096;

/// What is plugged in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Found {
    #[default]
    Nothing,
    /// The board runs MiniBoard's firmware, so it can be sent to flashing mode by a message.
    MiniBoard,
    /// The board runs other firmware, such as what it came with.
    OtherFirmware,
    /// The board is in flashing mode.
    Bootloader,
}

/// Firmware ready to write, from address `start`, a whole number of blocks long.
pub struct Firmware {
    start: usize,
    data: Vec<u8>,
}

impl Firmware {
    /// Reads an Intel HEX file, as QMK and other AVR tools write them.
    pub fn from_hex(text: &str) -> Result<Firmware, String> {
        let mut bytes: Vec<(usize, u8)> = Vec::new();
        let mut base = 0usize;
        let mut ended = false;
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let at = |e: &str| format!("Firmware: line {} of the file {e}", n + 1);
            let record = line
                .strip_prefix(':')
                .filter(|r| r.is_ascii() && r.len() >= 10 && r.len() % 2 == 0)
                .and_then(|r| {
                    (0..r.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&r[i..i + 2], 16).ok())
                        .collect::<Option<Vec<u8>>>()
                })
                .ok_or_else(|| at("isn't Intel HEX. Choose a .hex firmware file."))?;
            let length = record[0] as usize;
            if record.len() != length + 5 {
                return Err(at("has the wrong length; the file may be damaged."));
            }
            if record.iter().fold(0u8, |sum, b| sum.wrapping_add(*b)) != 0 {
                return Err(at("fails its checksum; the file may be damaged."));
            }
            let address = u16::from_be_bytes([record[1], record[2]]) as usize;
            let data = &record[4..4 + length];
            match record[3] {
                0 => bytes.extend(
                    data.iter()
                        .enumerate()
                        .map(|(i, &b)| (base + address + i, b)),
                ),
                1 => {
                    ended = true;
                    break;
                }
                2 if length == 2 => base = (u16::from_be_bytes([data[0], data[1]]) as usize) << 4,
                4 if length == 2 => base = (u16::from_be_bytes([data[0], data[1]]) as usize) << 16,
                // Start addresses mean nothing to the bootloader.
                3 | 5 => {}
                _ => return Err(at("has a record type MiniBoard doesn't know.")),
            }
        }
        if !ended {
            return Err("Firmware: the file ends early; it may be incomplete.".into());
        }
        let (Some(low), Some(high)) = (
            bytes.iter().map(|b| b.0).min(),
            bytes.iter().map(|b| b.0).max(),
        ) else {
            return Err("Firmware: the file has no firmware in it.".into());
        };
        // Whole blocks, the gaps left as erased flash (0xFF).
        let start = low / BLOCK * BLOCK;
        let end = (high / BLOCK + 1) * BLOCK;
        let mut data = vec![0xFF; end - start];
        for (address, byte) in bytes {
            data[address - start] = byte;
        }
        Ok(Firmware { start, data })
    }

    pub fn size(&self) -> usize {
        self.data.len()
    }

    fn end(&self) -> usize {
        self.start + self.data.len()
    }
}

/// Says flashing is under way for as long as the value lives.
pub fn begin() -> Option<NamedMutex> {
    NamedMutex::create(FLASHING)
}

pub fn in_progress() -> bool {
    NamedMutex::exists(FLASHING)
}

/// Whether this is the board in flashing mode. Its USB ID is shared by many small USB
/// devices, so the name must match too.
fn is_bootloader(device: &DeviceInfo) -> bool {
    device.vendor_id() == BOOT_VENDOR_ID
        && device.product_id() == BOOT_PRODUCT_ID
        && device.product_string() == Some(BOOT_PRODUCT)
}

/// Looks at what is plugged in.
pub fn find() -> Found {
    let Ok(api) = HidApi::new() else {
        return Found::Nothing;
    };
    let devices: Vec<_> = api.device_list().collect();
    if devices.iter().any(|d| is_bootloader(d)) {
        return Found::Bootloader;
    }
    let board: Vec<_> = devices
        .iter()
        .filter(|d| d.vendor_id() == VENDOR_ID && d.product_id() == PRODUCT_ID)
        .collect();
    if board.iter().any(|d| d.usage_page() == RAW_USAGE_PAGE) {
        Found::MiniBoard
    } else if board.is_empty() {
        Found::Nothing
    } else {
        Found::OtherFirmware
    }
}

/// Restarts a board running MiniBoard's firmware into flashing mode and waits for it.
pub fn enter_bootloader() -> Result<(), String> {
    Board::open()?.enter_bootloader().map_err(|e| {
        format!("{e} Unplug the board, then plug it back in while holding the top-left button.")
    })?;
    wait_for(Found::Bootloader, Duration::from_secs(10))
        .then_some(())
        .ok_or_else(|| {
            "USB: the board didn't come back in flashing mode. Unplug it, then plug it back in \
         while holding the top-left button."
                .to_string()
        })
}

/// Waits until `wanted` is plugged in; false when it doesn't appear in time.
pub fn wait_for(wanted: Found, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if find() == wanted {
            return true;
        }
        thread::sleep(Duration::from_millis(250));
    }
    false
}

/// Writes the firmware and starts it. `progress` gets 0 to 1 as blocks are written.
pub fn write(firmware: &Firmware, mut progress: impl FnMut(f32)) -> Result<(), String> {
    let (device, flash_size) = open_bootloader()?;
    let room = flash_size.saturating_sub(BOOTLOADER_SPACE);
    if firmware.end() > room {
        return Err(format!(
            "Firmware: it is {} bytes, but the board has room for {room}. Choose the MiniBoard firmware.",
            firmware.end()
        ));
    }
    let blocks = firmware.data.len() / BLOCK;
    for (i, block) in firmware.data.chunks(BLOCK).enumerate() {
        let address = (firmware.start + i * BLOCK) as u32;
        let mut report = [0u8; REPORT_SIZE];
        report[0] = 2;
        report[1..4].copy_from_slice(&address.to_le_bytes()[..3]);
        report[4..].copy_from_slice(block);
        device.send_feature_report(&report).map_err(|e| {
            format!(
                "USB: writing to the board failed at byte {address} ({e}). Nothing is broken: \
                 unplug the board, plug it back in while holding the top-left button, and flash again."
            )
        })?;
        progress((i + 1) as f32 / blocks as f32);
    }
    let mut start = [0u8; REPORT_SIZE];
    start[0] = 1;
    // The board restarts at once, so this often reports an error even though it worked.
    let _ = device.send_feature_report(&start);
    Ok(())
}

/// Opens the bootloader and reads its flash size. It can refuse requests for a moment
/// after it appears, so this tries for a few seconds.
fn open_bootloader() -> Result<(HidDevice, usize), String> {
    let mut last_error = String::from("it isn't plugged in");
    for _ in 0..20 {
        match try_open_bootloader() {
            Ok(found) => return Ok(found),
            Err(e) => last_error = e,
        }
        thread::sleep(Duration::from_millis(500));
    }
    Err(format!(
        "USB: could not talk to the board in flashing mode ({last_error}). Unplug it, plug it \
         back in while holding the top-left button, and try again."
    ))
}

fn try_open_bootloader() -> Result<(HidDevice, usize), String> {
    let api = HidApi::new().map_err(|e| e.to_string())?;
    let device = api
        .device_list()
        .find(|d| is_bootloader(d))
        .ok_or("it isn't plugged in")?
        .open_device(&api)
        .map_err(|e| e.to_string())?;
    let mut info = [0u8; REPORT_SIZE];
    info[0] = 1;
    let n = device
        .get_feature_report(&mut info)
        .map_err(|e| e.to_string())?;
    if n < 7 {
        return Err("it sent too little about itself".into());
    }
    let flash_size = u32::from_le_bytes([info[3], info[4], info[5], info[6]]) as usize;
    Ok((device, flash_size))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One Intel HEX record with its checksum.
    fn record(kind: u8, address: u16, data: &[u8]) -> String {
        let mut bytes = vec![data.len() as u8];
        bytes.extend(address.to_be_bytes());
        bytes.push(kind);
        bytes.extend(data);
        let sum = bytes.iter().fold(0u8, |s, b| s.wrapping_add(*b));
        bytes.push(sum.wrapping_neg());
        format!(
            ":{}\n",
            bytes.iter().map(|b| format!("{b:02X}")).collect::<String>()
        )
    }

    #[test]
    fn reads_hex_into_whole_blocks() {
        let text = record(0, 0, &[1, 2, 3]) + &record(0, 130, &[9]) + &record(1, 0, &[]);
        let firmware = Firmware::from_hex(&text).unwrap();
        assert_eq!(firmware.start, 0);
        assert_eq!(firmware.size(), 256);
        assert_eq!(&firmware.data[..4], &[1, 2, 3, 0xFF]);
        assert_eq!(firmware.data[130], 9);
    }

    #[test]
    fn follows_extended_addresses() {
        let text = record(4, 0, &[0, 1]) + &record(0, 0, &[7]) + &record(1, 0, &[]);
        let firmware = Firmware::from_hex(&text).unwrap();
        assert_eq!(firmware.start, 0x10000);
    }

    #[test]
    fn rejects_damaged_files() {
        let good = record(0, 0, &[1, 2, 3]);
        for (from, to, problem) in [(":03", ":04", "length"), ("010203", "010204", "checksum")] {
            let bad = good.replace(from, to) + ":00000001FF\n";
            assert!(Firmware::from_hex(&bad).err().unwrap().contains(problem));
        }
        assert!(
            Firmware::from_hex(&good)
                .err()
                .unwrap()
                .contains("ends early")
        );
        assert!(Firmware::from_hex("hello").is_err());
        assert!(Firmware::from_hex(":0é0000000aa").is_err());
    }

    #[test]
    fn reads_the_built_firmware() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/firmware/build/miniboard_raw.hex"
        );
        let firmware = Firmware::from_hex(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(firmware.start, 0);
        assert!(firmware.end() <= 32768 - BOOTLOADER_SPACE);
    }
}
