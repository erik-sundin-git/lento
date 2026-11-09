// SPDX-License-Identifier: GPL-3.0-or-later
//! Generates FFI bindings for `rubberband/rubberband-c.h` and links it through pkg-config.

fn main() {
    let statik = std::env::var_os("CARGO_FEATURE_STATIC").is_some();
    let lib = pkg_config::Config::new()
        .statik(statik)
        .probe("rubberband")
        .expect("pkg-config could not find rubberband (run inside `nix develop`)");
    if statik {
        // The C API is a C++ library underneath.
        println!("cargo:rustc-link-lib=stdc++");
    }
    let mut builder = bindgen::Builder::default()
        .header_contents("wrapper.h", "#include <rubberband/rubberband-c.h>\n")
        .allowlist_function("rubberband_.*")
        .allowlist_type("RubberBand.*")
        .prepend_enum_name(false)
        .parse_callbacks(Box::new(bindgen::CargoCallbacks::new()));
    for p in &lib.include_paths {
        builder = builder.clang_arg(format!("-I{}", p.display()));
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    builder
        .generate()
        .expect("bindgen failed on rubberband-c.h")
        .write_to_file(out.join("bindings.rs"))
        .expect("could not write bindings.rs");
}
