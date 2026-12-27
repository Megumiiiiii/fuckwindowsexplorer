fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("ProductName", "fuckwindowsexplorer")
            .set("FileDescription", "Fast file manager for Windows")
            .set("CompanyName", "Megumiiiiii")
            .set("LegalCopyright", "MIT License")
            .set("OriginalFilename", "fuckwindowsexplorer.exe");
        if let Err(e) = res.compile() {
            panic!("could not embed the Windows resources: {e}");
        }
    }
}
