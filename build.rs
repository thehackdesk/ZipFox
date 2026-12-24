fn main() {
    println!("cargo:rerun-if-changed=assets/zipfox.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/zipfox.ico");
        res.set("ProductName", "ZipFox");
        res.set("FileDescription", "ZipFox - safe archives, no surprises");
        res.set("CompanyName", "thehackdesk");
        if let Err(e) = res.compile() {
            panic!("failed to embed Windows icon: {e}");
        }
    }
}
