fn main() {
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    winresource::WindowsResource::new()
        .set_icon("../assets/icon.ico")
        .set("FileDescription", "安装 GlassImage")
        .append_rc_content(
            r#"
100 DIALOGEX 0,0,322,144
STYLE 0x80C808C8
CAPTION "安装 GlassImage"
FONT 10, "Microsoft YaHei UI", 400, 0, 1
BEGIN
    LTEXT "选择安装位置", -1, 14,12,292,13
    EDITTEXT 101, 14,30,241,17, 0x0080
    PUSHBUTTON "浏览…", 102,260,29,48,19
    LTEXT "将添加开始菜单快捷方式、右键菜单和缩略图支持。", -1,14,59,294,13
    LTEXT "默认看图应用可在 Windows 设置中选择。", -1,14,75,294,13
    DEFPUSHBUTTON "安装并打开", 1,166,109,80,22
    PUSHBUTTON "取消", 2,252,109,56,22
END

200 DIALOGEX 0,0,310,233
STYLE 0x80C808C8
CAPTION "选择安装文件夹"
FONT 10, "Microsoft YaHei UI", 400, 0, 1
BEGIN
    EDITTEXT 201, 10,10,290,17, 0x0880
    PUSHBUTTON "此电脑", 202,10,33,56,18
    PUSHBUTTON "上一级", 203,72,33,56,18
    LTEXT "双击打开，单击选中", -1,149,36,151,14
    LISTBOX 204,10,57,290,134,0x50A10101
    DEFPUSHBUTTON "选择文件夹", 1,157,201,80,21
    PUSHBUTTON "取消", 2,243,201,57,21
END
"#,
        )
        .compile()
        .unwrap();
}
