// Embed the application icon, version information and the DPI/compat manifest.
// Resource compilation is best effort: a missing windres/rc must not fail the build.
fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");

    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/app.ico");
    res.set_manifest_file("assets/app.manifest");
    res.set("ProductName", "Wireless Battery Monitor");
    res.set("FileDescription", "Wireless Battery Monitor");
    res.set("CompanyName", "Sensei002");
    res.set("LegalCopyright", "MIT License");
    res.set("OriginalFilename", "wireless-battery-monitor.exe");
    res.set_language(0x0409);

    if let Err(err) = res.compile() {
        println!("cargo:warning=could not embed Windows resources: {err}");
    }
}
