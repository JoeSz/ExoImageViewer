// Used by build.rs and plugins/build.rs: what Windows shows in the properties of an exe (name, version, licence), its icon, and that it
// needs no special rights. Compiled with the windres of MinGW into an object file that is linked into the program.

/// `about`: one line for the user; `icon`: the line of the resource script for the icon, or nothing.
fn describe_for_windows(about: &str, icon: &str) {
    println!("cargo:rerun-if-env-changed=WINDRES");
    let from_cargo = |name: &str| std::env::var(name).unwrap_or_default();
    let (name, version) = (from_cargo("CARGO_PKG_NAME"), from_cargo("CARGO_PKG_VERSION"));
    let licence = from_cargo("CARGO_PKG_LICENSE");
    let part = |name: &str| from_cargo(&format!("CARGO_PKG_VERSION_{name}"));
    let numbers = format!("{},{},{},0", part("MAJOR"), part("MINOR"), part("PATCH"));
    let out = std::path::PathBuf::from(from_cargo("OUT_DIR"));
    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
</assembly>
"#;
    let text = format!(
        r#"{icon}
1 24 "about.manifest"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "ExoImageViewer"
      VALUE "FileDescription", "{about}"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "{name}"
      VALUE "LegalCopyright", "Free software, {licence}"
      VALUE "OriginalFilename", "{name}.exe"
      VALUE "ProductName", "ExoImageViewer"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let (script, object) = (out.join("about.rc"), out.join("about.o"));
    std::fs::write(out.join("about.manifest"), manifest).expect("OUT_DIR");
    std::fs::write(&script, text).expect("OUT_DIR");
    // Cross-compiling from Linux: x86_64-w64-mingw32-windres; on Windows with MinGW: windres. WINDRES overrides.
    let usual = if cfg!(windows) { "windres" } else { "x86_64-w64-mingw32-windres" };
    let windres = std::env::var("WINDRES").unwrap_or_else(|_| usual.into());
    let mut command = std::process::Command::new(&windres);
    command.args(["-O", "coff", "-I"]).arg(&out).arg(&script).arg("-o").arg(&object);
    match command.status() {
        Ok(status) if status.success() => println!("cargo:rustc-link-arg-bins={}", object.display()),
        // That is no reason to fail the build.
        _ => println!("cargo:warning=no {windres}: the exe gets no description and no icon"),
    }
}
