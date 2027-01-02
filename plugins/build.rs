//! For all plugins of this project: on Windows the exe says what it is. Elsewhere it does nothing.

include!("../build_windows.rs");

fn main() {
    println!("cargo:rerun-if-changed=../build.rs");
    println!("cargo:rerun-if-changed=../../build_windows.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        describe_for_windows(&std::env::var("CARGO_PKG_DESCRIPTION").unwrap_or_default(), "");
    }
}
