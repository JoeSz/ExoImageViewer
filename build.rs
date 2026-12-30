// Build script: runs before the Rust code is compiled.
// It turns the .slint UI files into Rust code and bundles the .po translations into the binary.

fn main() {
    // Linux: "qt" = drawn by the Qt style of the desktop (Breeze on KDE), at run time. Not "native": Slint 1.19 looks
    // for the answer of its Qt part in a folder that newer versions of cargo name differently, and then takes Fluent
    // without a word. Elsewhere Slint draws the look of the system itself: Aqua, or Windows 11 (Fluent).
    let style = match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") => "qt",
        Ok("macos") => "cupertino",
        _ => "fluent",
    };
    let folder = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let menu_folder = if style == "qt" {
        // For NativePalette in there: the usual Palette cannot be used by a part of the widgets themselves.
        // SAFETY: nothing else runs in this build script.
        unsafe { std::env::set_var("SLINT_ENABLE_EXPERIMENTAL_FEATURES", "internal-types") };
        vec![folder.join("ui/linux-menu")]
    } else {
        Vec::new()
    };
    let config = slint_build::CompilerConfiguration::new()
        .with_style(style.into())
        // Linux: ui/linux-menu/menu.slint takes the place of Slint's menu.slint.
        .with_include_paths(menu_folder)
        // "@exo/settings.slint": the settings window of all Exo programs.
        .with_library_paths(exocommon_build::library())
        // lang/<language>/LC_MESSAGES/exoimageviewer.po are compiled in; no files needed at run time.
        .with_bundled_translations("lang")
        // The .po files have no msgctxt: one English text has one translation everywhere.
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/main.slint", config).expect("Slint UI build failed");

    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => embed_windows_icon(),
        Ok("linux") => {
            // In an AppImage the libraries lie beside the program. (DT_RPATH, not DT_RUNPATH: it also counts for
            // the libraries that those libraries need.) A folder that is not there does no harm.
            println!("cargo:rustc-link-arg-cdylib=-Wl,--disable-new-dtags,-rpath,$ORIGIN");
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

/// The program icon into the Windows exe (Explorer, Total Commander, Start menu shortcut): the resource script is
/// compiled with MinGW's windres into an object file that is linked into the program.
fn embed_windows_icon() {
    println!("cargo:rerun-if-changed=ui/icons/own/exoimageviewer.rc");
    println!("cargo:rerun-if-changed=ui/icons/own/exoimageviewer.ico");
    let out =
        std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("exoimageviewer-icon.o");
    // Cross-compiling from Linux: x86_64-w64-mingw32-windres; on Windows with MinGW: windres. WINDRES overrides.
    let windres = std::env::var("WINDRES").unwrap_or_else(|_| {
        if cfg!(windows) {
            "windres".into()
        } else {
            "x86_64-w64-mingw32-windres".into()
        }
    });
    let status = std::process::Command::new(&windres)
        .args([
            "--input-format=rc",
            "--output-format=coff",
            "-I",
            "ui/icons/own",
            "ui/icons/own/exoimageviewer.rc",
            "-o",
        ])
        .arg(&out)
        .status();
    match status {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", out.display()),
        // No icon is no reason to fail the build.
        _ => println!("cargo:warning=windres ({windres}) not available: the exe gets no icon"),
    }
}
