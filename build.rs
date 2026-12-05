//! Builds the icon and file details into the program, the board's firmware with them, and
//! the firmware's light show player, so previews run the board's own code.

use std::path::Path;

const FIRMWARE: &str = "firmware/build/miniboard_raw.hex";
const LIGHTSHOW: &str = "firmware/keyboards/miniboard/keymaps/raw/lightshow.c";

fn main() {
    println!("cargo:rerun-if-changed=assets/miniboard.ico");
    println!("cargo:rerun-if-changed={FIRMWARE}");
    println!("cargo:rerun-if-changed={LIGHTSHOW}");
    println!("cargo:rerun-if-changed={}", LIGHTSHOW.replace(".c", ".h"));
    cc::Build::new()
        .file(LIGHTSHOW)
        .warnings(true)
        .compile("lightshow");

    // Without a firmware build the program still builds; its Firmware page asks for a file.
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("firmware.hex");
    let firmware = std::fs::read_to_string(FIRMWARE).unwrap_or_default();
    std::fs::write(out, firmware).expect("build: could not write the firmware copy");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resources = winresource::WindowsResource::new();
    // The tray loads it by this ID.
    resources.set_icon_with_id("assets/miniboard.ico", "1");
    resources.set("FileDescription", "MiniBoard");
    resources.set("ProductName", "MiniBoard");
    if let Err(e) = resources.compile() {
        panic!(
            "resources: could not build the icon into MiniBoard ({e}). Install the Windows SDK."
        );
    }
}
