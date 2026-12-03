fn main() {
    println!("cargo:rerun-if-changed=assets");
    winresource::WindowsResource::new()
        .set_icon("assets/rl-dualsense-haptics.ico")
        .set("FileDescription", "RL DualSense Haptics")
        .set("ProductName", "RL DualSense Haptics")
        .set("LegalCopyright", "© 2026 Crosbic")
        .compile()
        .expect("не удалось встроить ресурсы в exe");
}
