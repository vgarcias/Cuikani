// Embeds the app icon in the Windows executable (Explorer, taskbar, shortcuts).
fn main() {
    println!("cargo:rerun-if-changed=assets/cuikani.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/cuikani.ico");
        res.compile().expect("could not embed the Windows icon");
    }
}
