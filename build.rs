fn main() {
    println!("cargo:rerun-if-changed=assets/horizon.rc");
    println!("cargo:rerun-if-changed=assets/horizon.manifest");
    println!("cargo:rerun-if-changed=assets/horizon.ico");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        // The icon, and the manifest that lets the window sit inside the desktop (layered children need Windows 8+).
        embed_resource::compile("assets/horizon.rc", embed_resource::NONE).manifest_required().unwrap();
    }
}
