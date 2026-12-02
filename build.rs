//! Embeds `defi.manifest` in the Windows executable so the settings window and menus
//! use the current Windows control styles.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=defi.manifest");
    let target = env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") {
        return;
    }
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("defi.manifest");
    if target.ends_with("msvc") {
        println!("cargo:rustc-link-arg-bin=defi=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bin=defi=/MANIFESTINPUT:{}", manifest.display());
        return;
    }
    // MinGW: compile a resource script naming the manifest, and link the object.
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let script = out.join("manifest.rc");
    let object = out.join("manifest.o");
    let path = manifest.display().to_string().replace('\\', "/");
    std::fs::write(&script, format!("1 24 \"{path}\"\n")).unwrap();
    let windres = env::var("WINDRES").unwrap_or_else(|_| {
        if cfg!(windows) { "windres".into() } else { format!("{}-w64-mingw32-windres", target.split('-').next().unwrap_or("x86_64")) }
    });
    match Command::new(&windres).arg(&script).arg("-O").arg("coff").arg("-o").arg(&object).status() {
        Ok(status) if status.success() => println!("cargo:rustc-link-arg-bin=defi={}", object.display()),
        _ => println!("cargo:warning={windres} unavailable; the executable is built without its manifest"),
    }
}
