//! Embeds the icon and version information, so Windows (task bar, media controls, file
//! properties) shows "Duetport" instead of the exe's file name, and the manifest that tells Windows
//! which versions the app is made for.

use std::{env, fs, path::PathBuf};

fn main() {
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let mut parts: Vec<u16> = version.split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    parts.resize(3, 0);
    let (a, b, c) = (parts[0], parts[1], parts[2]);
    let icon = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../assets/icon.ico");
    let icon = icon.to_string_lossy().replace('\\', "/");
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("duetport.manifest").to_string_lossy().replace('\\', "/");
    let rc = format!(
        r#"#include <winver.h>
1 ICON "{icon}"
1 24 "{manifest}"
VS_VERSION_INFO VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Crisp Tech"
      VALUE "FileDescription", "Duetport"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "duetport"
      VALUE "LegalCopyright", "Copyright (c) 2026 Crisp Tech. MIT License."
      VALUE "OriginalFilename", "duetport.exe"
      VALUE "ProductName", "Duetport"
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
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("duetport.rc");
    fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_optional().unwrap();
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    println!("cargo:rerun-if-changed=duetport.manifest");
    println!("cargo:rerun-if-changed=build.rs");
}
