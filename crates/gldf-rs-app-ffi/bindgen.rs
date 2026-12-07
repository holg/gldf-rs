//! The binding generator for the gldf-app library (Swift, Kotlin):
//! `cargo run -p gldf-rs-app-ffi --features bindgen --bin gldf-app-bindgen -- generate --library <dylib> --language swift --out-dir <dir>`.
fn main() {
    uniffi::uniffi_bindgen_main()
}
