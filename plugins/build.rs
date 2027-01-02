//! What Windows shows in the properties of a plugin (name, version, licence), and that it needs no special rights. Elsewhere it does nothing.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=../build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        describe();
    }
}

fn describe() {
    let from_cargo = |name: &str| std::env::var(name).unwrap_or_default();
    let (name, version) = (from_cargo("CARGO_PKG_NAME"), from_cargo("CARGO_PKG_VERSION"));
    let (about, licence) = (from_cargo("CARGO_PKG_DESCRIPTION"), from_cargo("CARGO_PKG_LICENSE"));
    let part = |name: &str| from_cargo(&format!("CARGO_PKG_VERSION_{name}"));
    let numbers = format!("{},{},{},0", part("MAJOR"), part("MINOR"), part("PATCH"));
    let out = PathBuf::from(from_cargo("OUT_DIR"));
    let manifest = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
</assembly>
"#;
    let text = format!(
        r#"1 24 "plugin.manifest"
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
    let (script, object) = (out.join("plugin.rc"), out.join("plugin.o"));
    std::fs::write(out.join("plugin.manifest"), manifest).expect("OUT_DIR");
    std::fs::write(&script, text).expect("OUT_DIR");
    let windres = if cfg!(windows) { "windres" } else { "x86_64-w64-mingw32-windres" };
    let mut command = std::process::Command::new(windres);
    command.args(["-O", "coff", "-I"]).arg(&out).arg(&script).arg("-o").arg(&object);
    match command.status() {
        Ok(status) if status.success() => println!("cargo:rustc-link-arg-bins={}", object.display()),
        // That is no reason to fail the build.
        _ => println!("cargo:warning=no {windres}: the exe gets no description"),
    }
}
