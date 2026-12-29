fn main() {
    // Dependencies link macOS libraries that agtalk never calls. Dropping them also keeps
    // a Nix build from needing its own store at run time.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos") {
        println!("cargo::rustc-link-arg-bins=-Wl,-dead_strip_dylibs");
    }
    println!("cargo::rerun-if-changed=build.rs");
}
