fn main() {
    println!("cargo:rerun-if-changed=assets/lantoss.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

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
