use std::{env, path::PathBuf, process::Command};
fn main() {
    let src = PathBuf::from("../../vendor/RandomX-2.0.1")
        .canonicalize()
        .unwrap();
    let dest = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("rx");
    println!("cargo:rerun-if-changed={}", src.display());
    assert!(Command::new("cmake")
        .arg("-S")
        .arg(src)
        .arg("-B")
        .arg(&dest)
        .arg("-DCMAKE_BUILD_TYPE=Release")
        .status()
        .unwrap()
        .success());
    assert!(Command::new("cmake")
        .arg("--build")
        .arg(&dest)
        .args(["--target", "randomx", "-j", "2"])
        .status()
        .unwrap()
        .success());
    println!("cargo:rustc-link-search=native={}", dest.display());
    println!("cargo:rustc-link-lib=static=randomx");
    println!("cargo:rustc-link-lib=stdc++");
}
