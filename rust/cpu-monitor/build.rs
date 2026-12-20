use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn find_windres() -> Option<PathBuf> {
    if let Some(path) = env::var_os("WINDRES").map(PathBuf::from) {
        if path.is_file() {
            return Some(path);
        }
    }
    for name in ["x86_64-w64-mingw32-windres", "windres"] {
        if Command::new(name).arg("--version").output().is_ok() {
            return Some(PathBuf::from(name));
        }
    }
    let candidates = [
        r"C:\msys64\ucrt64\bin\windres.exe",
        r"C:\msys64\mingw64\bin\windres.exe",
        r"C:\mingw64\bin\windres.exe",
    ];
    for candidate in candidates {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon_src = manifest.join("..").join("..").join("cpu_monitor.ico");
    println!("cargo:rerun-if-changed={}", icon_src.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    if fs::copy(&icon_src, out_dir.join("app_icon.ico")).is_err() {
        println!(
            "cargo:warning=icon source not found, skipping exe icon: {}",
            icon_src.display()
        );
        return;
    }
    fs::write(out_dir.join("app_icon.rc"), "1 ICON \"app_icon.ico\"\n").unwrap();

    let Some(windres) = find_windres() else {
        println!("cargo:warning=windres not found, skipping exe icon");
        return;
    };

    match Command::new(&windres)
        .current_dir(&out_dir)
        .args([
            "-i",
            "app_icon.rc",
            "-o",
            "app_icon.o",
            "-O",
            "coff",
            "--target=pe-x86-64",
        ])
        .output()
    {
        Ok(out) if out.status.success() => {
            println!(
                "cargo:rustc-link-arg={}",
                out_dir.join("app_icon.o").display()
            );
        }
        Ok(out) => {
            println!(
                "cargo:warning=windres failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        Err(err) => {
            println!("cargo:warning=windres launch failed: {err}");
        }
    }
}
