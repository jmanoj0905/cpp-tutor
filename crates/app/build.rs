//! Gives the Windows program its icon and version.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/logo.ico");
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icon/logo.ico");
        resource.set("ProductName", "cpp-tutor");
        resource.set("FileDescription", "cpp-tutor");
        resource.compile().expect("the program's icon and version");
    }
}
