fn main() {
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    winresource::WindowsResource::new()
        .set_icon("../assets/icon.ico")
        .set("FileDescription", "安装 GlassImage")
        .compile()
        .unwrap();
}
