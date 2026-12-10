// The Windows resource script of Athena's exes (CP9.5), included by `crates/native/build.rs` and
// `crates/acp/build.rs` (`include!`, so both write the same thing): the app icon
// (`crates/native/assets/athena/athena.ico`) as resource 1 and a VERSIONINFO block with the
// product name "Athena", a file description, and the version of the crate being built
// (`CARGO_PKG_VERSION`, so the number is never typed twice). The script goes into `OUT_DIR`.
// Numbers are written out (no `windows.h`): FILEOS 0x40004 is VOS_NT_WINDOWS32, FILETYPE 1 is
// VFT_APP, 0x0409/1200 is US English in UTF-16.

/// Writes the resource script for the exe `file` and returns its path.
fn write_resource_script(description: &str, file: &str) -> std::path::PathBuf {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let icon = std::path::Path::new(&manifest)
        .join("../native/assets/athena/athena.ico")
        .canonicalize()
        .expect("the app icon crates/native/assets/athena/athena.ico");
    let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    let mut numbers = version
        .split(['.', '-', '+'])
        .map(|part| part.parse::<u16>().unwrap_or(0));
    let major = numbers.next().unwrap_or(0);
    let minor = numbers.next().unwrap_or(0);
    let patch = numbers.next().unwrap_or(0);
    // `canonicalize` gives a `\\?\` path, which rc.exe does not read.
    let icon = icon.display().to_string();
    let icon = icon.strip_prefix(r"\\?\").unwrap_or(&icon).replace('\\', "\\\\");
    let script = format!(
        r#"1 ICON "{icon}"

1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK 0x3F
FILEFLAGS 0x0
FILEOS 0x40004
FILETYPE 0x1
FILESUBTYPE 0x0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Athena"
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "{file}"
      VALUE "LegalCopyright", "GPL-3.0-or-later"
      VALUE "OriginalFilename", "{file}"
      VALUE "ProductName", "Athena"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    );
    let out = std::path::Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("athena.rc");
    std::fs::write(&out, script).expect("writing the resource script");
    out
}
