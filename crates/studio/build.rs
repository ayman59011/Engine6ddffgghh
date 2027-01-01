//! Gives the Windows program its icon and version.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../assets/icon.ico")
        .set("ProductName", "Motion Studio")
        .set("FileDescription", "Motion Studio")
        .compile()
        .expect("the icon goes into the program");
}
