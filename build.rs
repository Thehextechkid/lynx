//! Embed a Windows version resource so Task Manager shows "Lynx" (instead of
//! falling back to the image name `lynx.exe`). The Details tab will still show
//! the actual file name, which must keep its `.exe` extension.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut res = winres::WindowsResource::new();
    res.set("FileDescription", "Lynx");
    res.set("ProductName", "Lynx");
    res.set("InternalName", "Lynx");
    res.set("OriginalFilename", "Lynx.exe");
    res.set("CompanyName", "Lynx");
    res.set_icon("assets/lynx.ico");

    if let Err(e) = res.compile() {
        panic!("failed to build the Windows version resource: {e}");
    }
}
