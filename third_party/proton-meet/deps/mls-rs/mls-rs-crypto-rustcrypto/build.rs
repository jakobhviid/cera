// Cera: Proton's workspaces build mls-rs async with `--cfg mls_build_async` in their `.cargo/config.toml`, which Cargo
// does not read for a dependency, so each crate of mls-rs that reads the flag sets it for itself.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(mls_build_async)");
    println!("cargo::rustc-cfg=mls_build_async");
}
