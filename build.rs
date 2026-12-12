// Use themed controls on the Windows release target. Let the MSVC linker
// merge this dependency into Rust's existing application manifest.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        for name in ["mzk", "mzk-tray"] {
            println!("cargo:rustc-link-arg-bin={name}=/MANIFEST:EMBED");
            println!(
                "cargo:rustc-link-arg-bin={name}=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
            );
        }
    }
}
