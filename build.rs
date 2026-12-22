fn main() {
    println!("cargo:rerun-if-changed=assets");
    winresource::WindowsResource::new()
        .set_icon("assets/rl-dualsense-haptics.ico")
        .set_manifest_file("assets/sense-league.manifest")
        .set("FileDescription", "Sense League")
        .set("ProductName", "Sense League")
        .set("LegalCopyright", "© 2026 Crosbic")
        .compile()
        .expect("не удалось встроить ресурсы в exe");
}
