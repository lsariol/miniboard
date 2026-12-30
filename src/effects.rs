//! Light shows by name: the board's built-in ones, and those made in the program and
//! stored on the board. The board draws them itself; the program only names one.

use crate::board::{EFFECT_SLOT_FIRST, SHOW_SLOTS};
use crate::lightshow::Show;

/// The shows built into the firmware.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rainbow,
    Raindrops,
    Comet,
    Fire,
    Aurora,
    Fireworks,
    Tree,
    CandyCane,
}

impl Kind {
    pub const ALL: [Kind; 8] = [
        Kind::Rainbow,
        Kind::Raindrops,
        Kind::Comet,
        Kind::Fire,
        Kind::Aurora,
        Kind::Fireworks,
        Kind::Tree,
        Kind::CandyCane,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Rainbow => "rainbow",
            Kind::Raindrops => "raindrops",
            Kind::Comet => "comet",
            Kind::Fire => "fire",
            Kind::Aurora => "aurora",
            Kind::Fireworks => "fireworks",
            Kind::Tree => "tree",
            Kind::CandyCane => "candy cane",
        }
    }

    fn parse(name: &str) -> Option<Kind> {
        Kind::ALL
            .into_iter()
            .find(|k| k.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The number the board knows this show by.
    fn code(self) -> u8 {
        self as u8 + 1
    }
}

/// Names a show can't have, since the settings file uses them for other things.
pub const RESERVED_NAMES: [&str; 4] = ["off", "default", "layer colours", "layer colors"];

/// A light show the board can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowId {
    BuiltIn(Kind),
    /// A show from the settings file, by its place in the list, which is its slot on the board.
    Custom(usize),
}

impl ShowId {
    /// Finds a show by name among the built-in ones and `custom`, ignoring case.
    pub fn find(name: &str, custom: &[Show]) -> Result<ShowId, String> {
        if let Some(kind) = Kind::parse(name) {
            return Ok(ShowId::BuiltIn(kind));
        }
        custom
            .iter()
            .position(|show| show.name.trim().eq_ignore_ascii_case(name.trim()))
            .map(ShowId::Custom)
            .ok_or_else(|| {
                let mut names: Vec<&str> = Kind::ALL.iter().map(|k| k.name()).collect();
                names.extend(custom.iter().map(|s| s.name.as_str()));
                format!(
                    "there is no light show called \"{name}\". Use one of: {}.",
                    names.join(", ")
                )
            })
    }

    /// The number the board knows a show by; 0 means none.
    pub fn code(show: Option<ShowId>) -> u8 {
        match show {
            None => 0,
            Some(ShowId::BuiltIn(kind)) => kind.code(),
            Some(ShowId::Custom(slot)) if slot < SHOW_SLOTS => EFFECT_SLOT_FIRST + slot as u8,
            Some(ShowId::Custom(_)) => 0,
        }
    }
}

/// Every show name, built-in first, for choosing one.
pub fn all_names(custom: &[Show]) -> Vec<String> {
    Kind::ALL
        .iter()
        .map(|k| k.name().to_string())
        .chain(custom.iter().map(|s| s.name.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_shows_by_name() {
        let custom = vec![Show {
            name: "Ocean".into(),
            blocks: Vec::new(),
        }];
        assert_eq!(
            ShowId::find("Rainbow", &custom).unwrap(),
            ShowId::BuiltIn(Kind::Rainbow)
        );
        assert_eq!(ShowId::find("ocean", &custom).unwrap(), ShowId::Custom(0));
        let error = ShowId::find("disco", &custom).unwrap_err();
        assert!(error.contains("rainbow") && error.contains("Ocean"));
    }

    #[test]
    fn codes_match_the_firmware() {
        let firmware = include_str!("../firmware/keyboards/miniboard/keymaps/raw/keymap.c");
        let names = Kind::ALL.map(|k| k.name().to_uppercase().replace(' ', "_"));
        let effects = names.map(|n| format!("EFFECT_{n}")).join(", ");
        assert!(firmware.contains(&format!("{{ EFFECT_NONE, {effects}, EFFECT_COUNT }}")));
        for (i, kind) in Kind::ALL.into_iter().enumerate() {
            assert_eq!(ShowId::code(Some(ShowId::BuiltIn(kind))), i as u8 + 1);
        }
        assert_eq!(ShowId::code(None), 0);
        assert!(firmware.contains("#define EFFECT_SLOT_FIRST 0x10"));
        assert_eq!(ShowId::code(Some(ShowId::Custom(0))), 0x10);
        assert_eq!(ShowId::code(Some(ShowId::Custom(23))), 0x27);
    }
}
