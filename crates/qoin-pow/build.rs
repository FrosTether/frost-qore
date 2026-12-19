use std::{env, path::PathBuf, process::Command};
fn main() {
    let src = PathBuf::from("../../vendor/RandomX-2.0.1")
        .canonicalize()
        .unwrap();
    let dest = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("rx");
    println!("cargo:rerun-if-changed={}", src.display());
    let android = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android");
    let mut configure = Command::new("cmake");
    configure
        .arg("-S")
        .arg(src)
        .arg("-B")
        .arg(&dest)
        .arg("-DCMAKE_BUILD_TYPE=Release");
    if android {
        // Cross-compile RandomX with the NDK for the Android miner app.
        println!("cargo:rerun-if-env-changed=ANDROID_NDK_ROOT");
        let ndk = ["ANDROID_NDK_ROOT", "ANDROID_NDK_HOME", "ANDROID_NDK_LATEST_HOME"]
            .iter()
            .find_map(|v| env::var(v).ok().filter(|s| !s.is_empty()))
            .expect("set ANDROID_NDK_ROOT to build RandomX for Android");
        let abi = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
            "aarch64" => "arm64-v8a",
            "x86_64" => "x86_64",
            other => panic!("unsupported Android architecture {other}"),
        };
        configure
            .arg(format!("-DCMAKE_TOOLCHAIN_FILE={ndk}/build/cmake/android.toolchain.cmake"))
            .arg(format!("-DANDROID_ABI={abi}"))
            .arg("-DANDROID_PLATFORM=android-33");
    }
    assert!(configure.status().unwrap().success());
    assert!(Command::new("cmake")
        .arg("--build")
        .arg(&dest)
        .args(["--target", "randomx", "-j", "2"])
        .status()
        .unwrap()
        .success());
    println!("cargo:rustc-link-search=native={}", dest.display());
    println!("cargo:rustc-link-lib=static=randomx");
    if android {
        // The NDK's C++ runtime lives in the sysroot that the NDK clang linker
        // already searches; let the final link pull it in.
        println!("cargo:rustc-link-lib=c++_static");
        println!("cargo:rustc-link-lib=c++abi");
        // RandomX's JIT calls __clear_cache, which lives in compiler-rt.
        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
        let ndk = ["ANDROID_NDK_ROOT", "ANDROID_NDK_HOME", "ANDROID_NDK_LATEST_HOME"]
            .iter()
            .find_map(|v| env::var(v).ok().filter(|s| !s.is_empty()))
            .unwrap();
        let clang = PathBuf::from(ndk).join("toolchains/llvm/prebuilt/linux-x86_64/lib/clang");
        let name = format!("libclang_rt.builtins-{arch}-android.a");
        let dir = std::fs::read_dir(&clang)
            .expect("NDK clang runtime folder")
            .flatten()
            .map(|v| v.path().join("lib/linux"))
            .find(|d| d.join(&name).is_file())
            .expect("NDK compiler-rt builtins");
        println!("cargo:rustc-link-search=native={}", dir.display());
        println!("cargo:rustc-link-lib=static=clang_rt.builtins-{arch}-android");
    } else {
        println!("cargo:rustc-link-lib=stdc++");
    }
}
