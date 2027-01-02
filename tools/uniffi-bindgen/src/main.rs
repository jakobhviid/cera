//! UniFFI's bindings generator, at the UniFFI version of `cera-bridge` and `cera-client`; `mac/build-rust.sh` runs it on
//! each built library to write its Swift bindings.

fn main() {
    uniffi::uniffi_bindgen_main()
}
