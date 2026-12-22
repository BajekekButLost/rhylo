fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=assets/logo/rhylo.ico");
    println!("cargo:rerun-if-changed=packaging/windows/rhylo.manifest");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/logo/rhylo.ico")
        .set_manifest_file("packaging/windows/rhylo.manifest")
        .set("ProductName", "Rhylo")
        .set("FileDescription", "Rhylo")
        .set("CompanyName", "Bajekek")
        .set("OriginalFilename", "rhylo.exe")
        .set("LegalCopyright", "Copyright (c) 2026 Bajekek, MIT license");
    if let Err(e) = resource.compile() {
        panic!("could not compile the Windows resources: {e}");
    }
}
