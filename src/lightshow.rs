//! Light shows made of blocks, as the board stores and plays them.
//!
//! Previews run the firmware's own player (`lightshow.c`, built in by build.rs), so they
//! match the board frame for frame.

use std::ffi::c_void;

use serde::Deserialize;

use crate::board::{BUTTON_COUNT, Rgb};
use crate::config::{quote, rgb};

/// A show takes this many bytes on the board.
pub const SHOW_SIZE: usize = 36;
pub const MAX_BLOCKS: usize = 3;
/// The board draws a frame this often.
pub const FRAME_MS: u32 = 33;
const FORMAT: u8 = 1;
const BLOCK_SIZE: usize = 11;
// As the firmware does for every light show.
const MAX_LEVEL: u16 = 230;

/// One effect in a show; the numbers are the firmware's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlockKind {
    #[default]
    Solid = 1,
    Breathe,
    Wave,
    Rainbow,
    Chase,
    Sparkle,
    Ripple,
    Glow,
    Flicker,
}

impl BlockKind {
    pub const ALL: [BlockKind; 9] = [
        BlockKind::Solid,
        BlockKind::Breathe,
        BlockKind::Wave,
        BlockKind::Rainbow,
        BlockKind::Chase,
        BlockKind::Sparkle,
        BlockKind::Ripple,
        BlockKind::Glow,
        BlockKind::Flicker,
    ];

    /// The name in settings and show files.
    pub fn name(self) -> &'static str {
        match self {
            BlockKind::Solid => "solid",
            BlockKind::Breathe => "breathe",
            BlockKind::Wave => "wave",
            BlockKind::Rainbow => "rainbow",
            BlockKind::Chase => "chase",
            BlockKind::Sparkle => "sparkle",
            BlockKind::Ripple => "ripple",
            BlockKind::Glow => "glow",
            BlockKind::Flicker => "flicker",
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            BlockKind::Solid => "Colour A on every button.",
            BlockKind::Breathe => {
                "Fades between colour A and colour B. With B black, A fades in and out."
            }
            BlockKind::Wave => "Colours A and B roll across the board.",
            BlockKind::Rainbow => "Every colour rolls across the board.",
            BlockKind::Chase => "A light in colour A runs across, its tail turning to B.",
            BlockKind::Sparkle => "Random buttons flash in colour A or B.",
            BlockKind::Ripple => "A press lights its button in A and spreads out in B.",
            BlockKind::Glow => "A pressed button glows in A while held, then fades through B.",
            BlockKind::Flicker => "Every button flickers like a candle: bright in A, dim in B.",
        }
    }

    fn from_name(name: &str) -> Option<BlockKind> {
        BlockKind::ALL
            .into_iter()
            .find(|k| k.name().eq_ignore_ascii_case(name.trim()))
    }

    pub fn uses_colors(self) -> bool {
        self != BlockKind::Rainbow
    }

    /// Whether colour B means anything.
    pub fn uses_second_color(self) -> bool {
        !matches!(self, BlockKind::Solid | BlockKind::Rainbow)
    }

    /// What the speed setting is called, if the effect has one.
    pub fn speed_label(self) -> Option<&'static str> {
        match self {
            BlockKind::Solid | BlockKind::Glow => None,
            BlockKind::Sparkle => Some("How often"),
            BlockKind::Ripple => Some("Spread speed"),
            _ => Some("Speed"),
        }
    }

    /// What the size setting is called, if the effect has one.
    pub fn size_label(self) -> Option<&'static str> {
        match self {
            BlockKind::Solid | BlockKind::Breathe => None,
            BlockKind::Wave => Some("Waves"),
            BlockKind::Rainbow => Some("Spread"),
            BlockKind::Chase => Some("Tail"),
            BlockKind::Sparkle | BlockKind::Ripple | BlockKind::Glow => Some("Length"),
            BlockKind::Flicker => Some("Strength"),
        }
    }

    pub fn uses_direction(self) -> bool {
        matches!(
            self,
            BlockKind::Wave | BlockKind::Rainbow | BlockKind::Chase
        )
    }
}

/// The way an effect moves across the board; the numbers are the firmware's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    LeftToRight,
    RightToLeft,
    TopToBottom,
    BottomToTop,
    Diagonal,
    Clockwise,
    Anticlockwise,
    Outward,
    Inward,
}

impl Direction {
    pub const ALL: [Direction; 9] = [
        Direction::LeftToRight,
        Direction::RightToLeft,
        Direction::TopToBottom,
        Direction::BottomToTop,
        Direction::Diagonal,
        Direction::Clockwise,
        Direction::Anticlockwise,
        Direction::Outward,
        Direction::Inward,
    ];

    /// The name in settings and show files.
    pub fn name(self) -> &'static str {
        match self {
            Direction::LeftToRight => "left to right",
            Direction::RightToLeft => "right to left",
            Direction::TopToBottom => "top to bottom",
            Direction::BottomToTop => "bottom to top",
            Direction::Diagonal => "diagonal",
            Direction::Clockwise => "clockwise",
            Direction::Anticlockwise => "anticlockwise",
            Direction::Outward => "outward",
            Direction::Inward => "inward",
        }
    }

    fn from_name(name: &str) -> Option<Direction> {
        Direction::ALL
            .into_iter()
            .find(|d| d.name().eq_ignore_ascii_case(name.trim()))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    pub a: Rgb,
    pub b: Rgb,
    pub speed: u8,
    pub size: u8,
    pub direction: Direction,
    pub brightness: u8,
}

impl Default for Block {
    fn default() -> Block {
        Block {
            kind: BlockKind::Solid,
            a: [0, 90, 255],
            b: [0, 0, 0],
            speed: 128,
            size: 128,
            direction: Direction::LeftToRight,
            brightness: 255,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Show {
    pub name: String,
    /// One to three blocks; their light adds up.
    pub blocks: Vec<Block>,
}

impl Show {
    /// The show as the board stores it.
    pub fn to_bytes(&self) -> [u8; SHOW_SIZE] {
        let mut bytes = [0u8; SHOW_SIZE];
        bytes[0] = FORMAT;
        for (i, block) in self.blocks.iter().take(MAX_BLOCKS).enumerate() {
            let at = 1 + i * BLOCK_SIZE;
            bytes[at] = block.kind as u8;
            bytes[at + 1..at + 4].copy_from_slice(&block.a);
            bytes[at + 4..at + 7].copy_from_slice(&block.b);
            bytes[at + 7] = block.speed;
            bytes[at + 8] = block.size;
            bytes[at + 9] = block.direction as u8;
            bytes[at + 10] = block.brightness;
        }
        bytes
    }

    /// Reads one show, as in a .mbshow file.
    pub fn from_text(text: &str) -> Result<Show, String> {
        let file: FileShow = toml::from_str(text)
            .map_err(|e| format!("Show file: {}", e.message().trim_end_matches('.')))?;
        file.into_show()
    }

    /// One show as a .mbshow file.
    pub fn to_text(&self) -> String {
        format!(
            "# A MiniBoard light show. Import it on the Light shows page of MiniBoard's settings.\n\
             name = {}\n{}",
            quote(&self.name),
            self.blocks_toml()
        )
    }

    /// The `blocks = [...]` line, as used in show files and the settings file.
    pub fn blocks_toml(&self) -> String {
        let mut out = String::from("blocks = [\n");
        for block in &self.blocks {
            out.push_str(&format!(
                "    {{ effect = \"{}\", a = {}, b = {}, speed = {}, size = {}, direction = \"{}\", brightness = {} }},\n",
                block.kind.name(),
                rgb(block.a),
                rgb(block.b),
                block.speed,
                block.size,
                block.direction.name(),
                block.brightness
            ));
        }
        out.push_str("]\n");
        out
    }
}

/// A show as written in a file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileShow {
    pub name: String,
    pub blocks: Vec<FileBlock>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileBlock {
    effect: String,
    #[serde(default)]
    a: Option<Rgb>,
    #[serde(default)]
    b: Option<Rgb>,
    #[serde(default)]
    speed: Option<u8>,
    #[serde(default)]
    size: Option<u8>,
    #[serde(default)]
    direction: Option<String>,
    #[serde(default)]
    brightness: Option<u8>,
}

impl FileShow {
    pub fn into_show(self) -> Result<Show, String> {
        let name = self.name.trim().to_string();
        let at = |e: String| {
            if name.is_empty() {
                format!("Light show: {e}")
            } else {
                format!("Light show \"{name}\": {e}")
            }
        };
        if name.is_empty() {
            return Err(at("it has no name. Give it one.".into()));
        }
        if self.blocks.is_empty() || self.blocks.len() > MAX_BLOCKS {
            return Err(at(format!(
                "it has {} effects; a show has 1 to {MAX_BLOCKS}.",
                self.blocks.len()
            )));
        }
        let defaults = Block::default();
        let mut blocks = Vec::new();
        for block in self.blocks {
            let kind = BlockKind::from_name(&block.effect).ok_or_else(|| {
                at(format!(
                    "\"{}\" isn't an effect. Use one of: {}.",
                    block.effect,
                    BlockKind::ALL.map(|k| k.name()).join(", ")
                ))
            })?;
            let direction = match &block.direction {
                None => Direction::default(),
                Some(name) => Direction::from_name(name).ok_or_else(|| {
                    at(format!(
                        "\"{name}\" isn't a direction. Use one of: {}.",
                        Direction::ALL.map(|d| d.name()).join(", ")
                    ))
                })?,
            };
            blocks.push(Block {
                kind,
                a: block.a.unwrap_or(defaults.a),
                b: block.b.unwrap_or(defaults.b),
                speed: block.speed.unwrap_or(defaults.speed),
                size: block.size.unwrap_or(defaults.size),
                direction,
                brightness: block.brightness.unwrap_or(defaults.brightness),
            });
        }
        Ok(Show { name, blocks })
    }
}

/// CRC-16/CCITT-FALSE of a stored show, as the board reports it.
pub fn crc(bytes: &[u8; SHOW_SIZE]) -> u16 {
    unsafe { ls_crc(bytes.as_ptr(), SHOW_SIZE as u8) }
}

/// Plays a show as the board does, for previews.
pub struct Player {
    // The C player's memory; u64 so its fields are aligned.
    state: Vec<u64>,
    show: Vec<u64>,
    reacts: bool,
    /// The time of the next frame, in ms since the show started.
    time: u32,
    frame: [Rgb; BUTTON_COUNT],
}

impl Player {
    pub fn new(show: &Show) -> Player {
        let words = |bytes: usize| vec![0u64; bytes.div_ceil(8)];
        let mut player = Player {
            state: words(unsafe { ls_state_size() }),
            show: words(unsafe { ls_show_size() }),
            reacts: false,
            time: 0,
            frame: [[0; 3]; BUTTON_COUNT],
        };
        player.set_show(show);
        player.restart();
        player
    }

    /// Changes the show without restarting it, as the board does when a running show changes.
    pub fn set_show(&mut self, show: &Show) {
        let bytes = show.to_bytes();
        unsafe {
            ls_load(self.show.as_mut_ptr().cast(), bytes.as_ptr());
            self.reacts = ls_reacts_to_presses(self.show.as_ptr().cast());
        }
    }

    pub fn restart(&mut self) {
        unsafe { ls_start(self.state.as_mut_ptr().cast()) };
        self.time = 0;
    }

    pub fn press(&mut self, button: usize) {
        unsafe {
            ls_press(
                self.state.as_mut_ptr().cast(),
                self.show.as_ptr().cast(),
                button as u8,
                self.time,
            )
        };
    }

    /// Plays the frames due in `elapsed_ms` and returns the LEDs' colours. `held` has a
    /// bit per button held down.
    pub fn advance(&mut self, elapsed_ms: u32, held: u16) -> [Rgb; BUTTON_COUNT] {
        // A slow screen shouldn't make the show race to catch up.
        let frames = (elapsed_ms / FRAME_MS).clamp(1, 30);
        for _ in 0..frames {
            self.frame = self.draw(held);
            self.time = self.time.wrapping_add(FRAME_MS);
        }
        self.frame
    }

    fn draw(&mut self, held: u16) -> [Rgb; BUTTON_COUNT] {
        let mut lights = [[0u16; 3]; BUTTON_COUNT];
        unsafe {
            ls_draw(
                self.state.as_mut_ptr().cast(),
                self.show.as_ptr().cast(),
                self.time,
                held,
                lights.as_mut_ptr(),
            )
        };
        let mut colors = [[0u8; 3]; BUTTON_COUNT];
        for (i, (color, light)) in colors.iter_mut().zip(lights).enumerate() {
            *color = if !self.reacts && held & (1 << i) != 0 {
                [255, 255, 255]
            } else {
                light.map(|v| (v * 9 / 10).min(MAX_LEVEL) as u8)
            };
        }
        colors
    }
}

unsafe extern "C" {
    fn ls_load(show: *mut c_void, bytes: *const u8) -> bool;
    fn ls_start(state: *mut c_void);
    fn ls_press(state: *mut c_void, show: *const c_void, button: u8, t: u32);
    fn ls_draw(state: *mut c_void, show: *const c_void, t: u32, held: u16, lights: *mut [u16; 3]);
    fn ls_reacts_to_presses(show: *const c_void) -> bool;
    fn ls_crc(bytes: *const u8, length: u8) -> u16;
    fn ls_state_size() -> usize;
    fn ls_show_size() -> usize;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ocean() -> Show {
        Show {
            name: "Ocean".into(),
            blocks: vec![
                Block {
                    kind: BlockKind::Wave,
                    a: [0, 60, 255],
                    b: [0, 255, 180],
                    speed: 90,
                    size: 160,
                    direction: Direction::Diagonal,
                    brightness: 220,
                },
                Block {
                    kind: BlockKind::Sparkle,
                    a: [255, 255, 255],
                    speed: 200,
                    size: 40,
                    ..Block::default()
                },
            ],
        }
    }

    #[test]
    fn show_files_round_trip() {
        let show = ocean();
        assert_eq!(Show::from_text(&show.to_text()).unwrap(), show);
    }

    #[test]
    fn show_files_are_checked() {
        let no_name = "name = \"\"\nblocks = [{ effect = \"solid\" }]\n";
        assert!(Show::from_text(no_name).unwrap_err().contains("no name"));
        let bad = "name = \"X\"\nblocks = [{ effect = \"lava\" }]\n";
        assert!(
            Show::from_text(bad)
                .unwrap_err()
                .contains("\"lava\" isn't an effect")
        );
        let too_many = format!(
            "name = \"X\"\nblocks = [{}]\n",
            ["{ effect = \"solid\" }"; 4].join(", ")
        );
        assert!(Show::from_text(&too_many).unwrap_err().contains("1 to 3"));
    }

    #[test]
    fn encodes_as_the_board_reads_it() {
        let bytes = ocean().to_bytes();
        assert_eq!(bytes[0], FORMAT);
        assert_eq!(
            &bytes[1..12],
            &[3, 0, 60, 255, 0, 255, 180, 90, 160, 4, 220]
        );
        assert_eq!(bytes[12], BlockKind::Sparkle as u8);
        // The unused third block is off.
        assert_eq!(bytes[23], 0);
    }

    #[test]
    fn crc_matches_the_standard() {
        // CRC-16/CCITT-FALSE of "123456789" is 0x29B1.
        let check = unsafe { ls_crc(b"123456789".as_ptr(), 9) };
        assert_eq!(check, 0x29B1);
    }

    #[test]
    fn plays_shows() {
        let solid = Show {
            name: "Red".into(),
            blocks: vec![Block {
                kind: BlockKind::Solid,
                a: [255, 0, 0],
                ..Block::default()
            }],
        };
        let mut player = Player::new(&solid);
        let frame = player.advance(FRAME_MS, 0);
        // Full red, scaled by 9/10 as every show on the board is.
        assert!(frame.iter().all(|c| *c == [229, 0, 0]));
        // A show that doesn't answer presses flashes them white.
        assert_eq!(player.advance(FRAME_MS, 1 << 4)[4], [255, 255, 255]);

        // A wave moves: the same button changes over time.
        let mut player = Player::new(&ocean());
        let first = player.advance(FRAME_MS, 0);
        let later = player.advance(1000, 0);
        assert_ne!(first, later);
    }

    #[test]
    fn presses_start_ripples() {
        let ripple = Show {
            name: "Drops".into(),
            blocks: vec![Block {
                kind: BlockKind::Ripple,
                a: [0, 0, 255],
                b: [0, 255, 0],
                ..Block::default()
            }],
        };
        let mut player = Player::new(&ripple);
        assert!(player.advance(FRAME_MS, 0).iter().all(|c| *c == [0, 0, 0]));
        player.press(4);
        let frame = player.advance(FRAME_MS, 1 << 4);
        // The pressed button is blue, not flashed white, since the show answers presses.
        assert!(frame[4][2] > 0 && frame[4][0] == 0);
    }
}
