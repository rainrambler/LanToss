fn main() {
    println!("cargo:rerun-if-changed=assets/lantoss.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // The tray icon needs a separate HICON (Shell_NotifyIcon does not copy the
    // one embedded in the executable). Extract the 32x32/32bpp image from the
    // same .ico so the tray, window and taskbar icons stay in sync without
    // checking in a second binary asset.
    extract_tray_icon();

    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/lantoss.ico")
        .set(
            "FileDescription",
            "LanToss - fast, private, cross-platform LAN file transfer",
        )
        .set("ProductName", "LanToss")
        .set("OriginalFilename", "lantoss.exe")
        .set("LegalCopyright", "MIT License");

    if let Err(err) = resource.compile() {
        panic!("failed to embed Windows resources: {err}");
    }
}

fn extract_tray_icon() {
    use std::path::PathBuf;

    let ico = std::fs::read("assets/lantoss.ico").expect("assets/lantoss.ico is missing");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    for index in 0..count {
        let entry = 6 + 16 * index;
        let width = ico[entry];
        let height = ico[entry + 1];
        let bits = u16::from_le_bytes([ico[entry + 6], ico[entry + 7]]);
        let size = u32::from_le_bytes(ico[entry + 8..entry + 12].try_into().unwrap()) as usize;
        let start = u32::from_le_bytes(ico[entry + 12..entry + 16].try_into().unwrap()) as usize;
        // A zero height in an ICO directory means 256 pixels; skip it.
        if width == 32 && height == 32 && bits == 32 {
            let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR not set"))
                .join("lantoss_tray.bin");
            std::fs::write(out, &ico[start..start + size]).expect("failed to write tray icon");
            return;
        }
    }
    panic!("assets/lantoss.ico has no 32x32/32bpp image for the tray icon");
}
