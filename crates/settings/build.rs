use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=settings.rc");
    println!("cargo:rerun-if-changed=../../resources/icons/suyan.ico");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("settings.res");
    let rc = env::var_os("SUYAN_RC")
        .map(PathBuf::from)
        .or_else(|| {
            let dir =
                PathBuf::from(env::var_os("ProgramFiles(x86)")?).join("Windows Kits/10/bin");
            std::fs::read_dir(dir)
                .ok()?
                .flatten()
                .map(|v| v.path().join("x64/rc.exe"))
                .filter(|p| p.is_file())
                .max()
        })
        .unwrap_or_else(|| "rc.exe".into());
    assert!(
        Command::new(rc)
            .args(["/nologo", "/fo"])
            .arg(&out)
            .arg("settings.rc")
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-arg-bin=suyan-settings={}", out.display());
}
