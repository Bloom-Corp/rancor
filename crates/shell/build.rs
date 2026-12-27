//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    println!("cargo:rerun-if-changed=res");
    // Pieces of code that came out the same are kept once, in every round and not only the first.
    if std::env::var("PROFILE").is_ok_and(|p| p == "release") && std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
        println!("cargo:rustc-link-arg-bins=/OPT:ICF=4");
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/rancor.ico")
        .set_icon_with_id("res/files.ico", "2")
        // The small programs, in the order of `Which::ALL`.
        .set_icon_with_id("res/store.ico", "3")
        .set_icon_with_id("res/photos.ico", "4")
        .set_icon_with_id("res/calendar.ico", "5")
        .set_icon_with_id("res/clock.ico", "6")
        .set_icon_with_id("res/calculator.ico", "7")
        .set_icon_with_id("res/text.ico", "8")
        .set_icon_with_id("res/terminal.ico", "9")
        .set_icon_with_id("res/player.ico", "10")
        .set_icon_with_id("res/voice.ico", "11")
        .set_icon_with_id("res/camera.ico", "12")
        .set_icon_with_id("res/assistant.ico", "13")
        .set_manifest_file("res/rancor.manifest")
        .set("ProductName", "Rancor")
        .set("FileDescription", "Rancor")
        .set("LegalCopyright", "Rancor and Smooth contributors, GPL-3.0");
    if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
