//! On Windows, give PaperCow.exe its icon and file details.

fn main() {
    println!("cargo:rerun-if-changed=assets/papercow.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/papercow.ico").set("ProductName", "PaperCow").set("FileDescription", "PaperCow research-paper reader");
        // Needs the Windows SDK's resource compiler. Without it the program still builds, just without an icon.
        if let Err(e) = r.compile() { println!("cargo:warning=PaperCow.exe will have no icon: {e}") }
    }
}
