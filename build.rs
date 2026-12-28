fn main() {
    println!("cargo:rerun-if-changed=panji.ico");
    winresource::WindowsResource::new()
        .set_icon("panji.ico")
        .set("ProductName", "盘迹")
        .set("FileDescription", "盘迹 · 工程空间分析")
        .set("OriginalFilename", "panji.exe")
        .compile()
        .expect("生成 Windows 程序图标失败");
}
