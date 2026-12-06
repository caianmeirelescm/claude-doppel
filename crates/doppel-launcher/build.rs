//! Gives the Windows executable its icon, its version information and a manifest (current common controls).

fn main() {
    #[cfg(windows)]
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let icon = "../../app/src-tauri/icons/icon.ico";
        println!("cargo:rerun-if-changed={icon}");
        println!("cargo:rerun-if-changed=launcher.manifest");
        let mut resource = tauri_winres::WindowsResource::new();
        resource
            .set_icon(icon)
            .set_manifest_file("launcher.manifest")
            .set("FileDescription", "Claude instance (Doppel)")
            .set("ProductName", "Doppel for Claude");
        resource.compile().expect("the Windows resources compile");
    }
}
