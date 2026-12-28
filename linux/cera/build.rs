//! The window's link (ARCHITECTURE.md, "Linux", "SQLCipher's OpenSSL").
//!
//! The window has SQLCipher and OpenSSL built in, from static archives, and also loads the system's own SQLite and
//! OpenSSL through the system's libraries (WebKitGTK, libsoup and what they load). The GNU linker exports a symbol
//! the program defines whenever a shared library in the link uses one of that name, so the system's `libssl` would
//! call the window's OpenSSL, of another version, in place of its own `libcrypto`. `--exclude-libs,ALL` keeps every
//! archive's symbols inside the program, so each side keeps its own; the release tarball's script checks that none
//! of OpenSSL's is exported.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-bins=-Wl,--exclude-libs,ALL");
    }
}
