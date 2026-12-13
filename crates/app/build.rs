//! Build script for multidrive.exe.
//!
//! WinFsp must be delay-loaded: link arguments emitted by the winfsp-sys
//! dependency do not reach the final binary, so the binary crate emits them
//! itself. Without this, Windows refuses to start the exe on PCs where WinFsp
//! is not installed yet ("winfsp-x64.dll was not found"), which also makes the
//! built-in WinFsp installer unreachable.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=res/multidrive.rc");
    println!("cargo:rerun-if-changed=res/multidrive.ico");

    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os != "windows" {
        return;
    }
    if env == "msvc" {
        println!("cargo:rustc-link-lib=dylib=delayimp");
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:winfsp-x64.dll");
    }
    embed_resource::compile("res/multidrive.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("failed to compile Windows resources");
}
