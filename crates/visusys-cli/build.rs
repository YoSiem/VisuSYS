//! Records build facts shown by `visusys-cli info`.

fn main() {
    let target = std::env::var("TARGET").unwrap_or_else(|_| "unknown".into());
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "unknown".into());
    println!("cargo:rustc-env=VISUSYS_BUILD_TARGET={target}");
    println!("cargo:rustc-env=VISUSYS_BUILD_PROFILE={profile}");
    println!("cargo:rerun-if-changed=build.rs");
}
