// Build script: runs before the Rust code is compiled.
// It turns the .slint UI files into Rust code and bundles the .po translations into the binary.

include!("build_windows.rs");

fn main() {
    // Linux: "qt" = drawn by the Qt style of the desktop (Breeze on KDE), at run time. Not "native": Slint 1.19 looks
    // for the answer of its Qt part in a folder that newer versions of cargo name differently, and then takes Fluent
    // without a word. Elsewhere Slint draws the look of the system itself: Aqua, or Windows 11 (Fluent).
    let style = match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") => "qt",
        Ok("macos") => "cupertino",
        _ => "fluent",
    };
    let config = slint_build::CompilerConfiguration::new()
        .with_style(style.into())
        // The menus of all Exo programs take the place of Slint's.
        .with_include_paths(exocommon_build::menus())
        // "@exo/settings.slint": the settings window of all Exo programs.
        .with_library_paths(exocommon_build::library())
        // lang/<language>/LC_MESSAGES/exoimageviewer.po are compiled in; no files needed at run time.
        .with_bundled_translations("lang")
        // The .po files have no msgctxt: one English text has one translation everywhere.
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/main.slint", config).expect("Slint UI build failed");

    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => describe_the_program(),
        Ok("linux") => {
            // In an AppImage the libraries lie beside the program. (DT_RPATH, not DT_RUNPATH: it also counts for
            // the libraries that those libraries need.) A folder that is not there does no harm.
            println!("cargo:rustc-link-arg-cdylib=-Wl,--disable-new-dtags,-rpath,$ORIGIN");
            // What Qt itself loads (its part for X11 or Wayland) asks only the started program. Without this it takes the newer Qt of
            // the system to our older one, and there is no window.
            println!(
                "cargo:rustc-link-arg-bins=-Wl,--disable-new-dtags,-rpath,$ORIGIN/../lib/exoimageviewer"
            );
            build_qt_part();
        }
        _ => {}
    }
}

/// The C++ in src/theme.rs, with the Qt that Slint's backend uses (its place comes from the crate qttypes).
fn build_qt_part() {
    println!("cargo:rerun-if-changed=src/theme.rs");
    let mut config = cpp_build::Config::new();
    for flag in std::env::var("DEP_QT_COMPILE_FLAGS").unwrap_or_default().split_terminator(';') {
        config.flag(flag);
    }
    config.flag_if_supported("-std=c++17");
    config.define("QT_NO_OPENGL", None);
    if let Ok(path) = std::env::var("DEP_QT_INCLUDE_PATH") {
        config.include(path);
    }
    config.build("src/theme.rs");
}

/// The program icon (Explorer, Total Commander, Start menu, taskbar) and the description into the Windows exe.
fn describe_the_program() {
    println!("cargo:rerun-if-changed=build_windows.rs");
    println!("cargo:rerun-if-changed=ui/icons/own/exoimageviewer.ico");
    let icon = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("ui/icons/own/exoimageviewer.ico");
    // (A backslash would begin a special character there.)
    let icon = icon.display().to_string().replace('\\', "/");
    describe_for_windows("ExoImageViewer: fast image viewer", &format!("1 ICON \"{icon}\""));
}
