fn main() {
    tauri_build::build();

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // The exe that dies on TaskDialogIndirect is the lib unit-test harness, which has
    // no manifest of its own, so every link target gets Common-Controls v6 here.
    // [[bin]] is the exception: tauri_build already embeds this manifest through
    // tauri-winres, and a second one is a duplicate-resource error. The path is left
    // uncanonicalized on purpose: mt/link rejects the \\?\ prefix.
    let manifest =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("app.manifest");

    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
}
