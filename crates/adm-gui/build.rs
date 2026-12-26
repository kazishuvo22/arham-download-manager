use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../../assets/adm.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico_path = manifest_dir
        .join("..")
        .join("..")
        .join("assets")
        .join("adm.ico");
    let Ok(ico_abs) = ico_path.canonicalize() else {
        println!("cargo:warning=assets/adm.ico not found; skipping Windows icon embedding");
        return;
    };

    let Some(rc_exe) = find_rc_exe() else {
        println!("cargo:warning=rc.exe not found; skipping Windows icon embedding");
        return;
    };

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("app.rc");
    let res_path = out_dir.join("app.res");

    // Strip Windows extended-length prefix (\\?\) for rc.exe compatibility.
    let ico_str = ico_abs
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('\\', "\\\\");

    let ver = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let ver_major = env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "0".into());
    let ver_minor = env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "0".into());
    let ver_patch = env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".into());

    let rc_content = format!(
        r#"1 ICON "{ico_str}"
1 VERSIONINFO
FILEVERSION {ver_major},{ver_minor},{ver_patch},0
PRODUCTVERSION {ver_major},{ver_minor},{ver_patch},0
FILEFLAGSMASK 0x3fL
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Kamruzzman Shuvo\0"
      VALUE "FileDescription", "Arham Download Manager\0"
      VALUE "FileVersion", "{ver}\0"
      VALUE "InternalName", "adm-gui\0"
      VALUE "LegalCopyright", "Copyright (c) 2026 Kamruzzman Shuvo\0"
      VALUE "OriginalFilename", "adm-gui.exe\0"
      VALUE "ProductName", "Arham Download Manager\0"
      VALUE "ProductVersion", "{ver}\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );

    std::fs::write(&rc_path, rc_content).expect("failed to write app.rc");

    let status = Command::new(&rc_exe)
        .args([
            "/nologo",
            "/fo",
            &res_path.to_string_lossy(),
            &rc_path.to_string_lossy(),
        ])
        .status()
        .expect("failed to execute rc.exe");

    if status.success() && res_path.exists() {
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
    } else {
        println!("cargo:warning=rc.exe failed to compile app.rc");
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }

    let pf86 = env::var("ProgramFiles(x86)").ok()?;
    let kits_bin = Path::new(&pf86).join("Windows Kits").join("10").join("bin");
    let entries = std::fs::read_dir(kits_bin).ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("x64").join("rc.exe"))
        .filter(|p| p.is_file())
        .collect();
    candidates.sort();
    candidates.pop()
}
