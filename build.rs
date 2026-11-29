fn main() {
    // Embed the app icon (resource id 1, also used by the tray icon) on Windows builds.
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Echopad");
        res.set("FileDescription", "Echopad soundboard");
        res.compile().expect("failed to embed Windows resources");
    }
}
