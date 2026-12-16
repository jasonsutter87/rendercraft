fn main() {
    println!("cargo:rerun-if-changed=packaging/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new().set_icon("packaging/icon.ico").set("ProductName", "RenderCraft").set("FileDescription", "RenderCraft").compile().expect("the icon");
}
