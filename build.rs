fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/md.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/app.ico")
        .set_icon_with_id("assets/md.ico", "101")
        .set("ProductName", "GlassReader")
        .set("FileDescription", "GlassReader 阅读器")
        .compile()
        .unwrap();
}
