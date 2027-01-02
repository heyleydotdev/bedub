fn main() {
    println!("cargo:rerun-if-changed=assets/icon.rc");
    println!("cargo:rerun-if-changed=assets/logo.ico");
    // The resource script's `logo.ico` include resolves relative to assets/.
    embed_resource::compile(
        "assets/icon.rc",
        embed_resource::ParamsIncludeDirs(["assets"]),
    )
    .manifest_optional()
    .unwrap();
}
