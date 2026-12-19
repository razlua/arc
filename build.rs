fn main() {
    println!("cargo:rerun-if-changed=Arc.rc");
    println!("cargo:rerun-if-changed=assets/Arc.ico");
    let res = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("Arc.res");
    let status = std::process::Command::new("rc.exe")
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg("Arc.rc")
        .status()
        .expect("Install the Windows SDK and add rc.exe to PATH");
    assert!(status.success(), "Compiling Arc icon failed");
    println!("cargo:rustc-link-arg-bin=Arc={}", res.display());
    println!("cargo:rerun-if-changed=Arc.manifest");
    println!("cargo:rustc-link-arg-bin=Arc=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bin=Arc=/MANIFESTINPUT:{}",
        std::env::current_dir()
            .unwrap()
            .join("Arc.manifest")
            .display()
    );
}
