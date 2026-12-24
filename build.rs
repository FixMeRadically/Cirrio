fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=ui/icon.ico");
        winresource::WindowsResource::new()
            .set_icon("ui/icon.ico")
            .set("ProductName", "Cirrio")
            .set("FileDescription", "Cirrio")
            .compile()
            .unwrap();
    }
}
