//! Compiles ODDSound's libMTSMaster.cpp (from the MTS-ESP submodule) into a static library.
//! It loads the user's installed libMTS at run time, so nothing else is linked.

use std::{env, path::PathBuf};

fn main() {
  let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../MTS-ESP/Master");
  let source = dir.join("libMTSMaster.cpp");
  assert!(
    source.exists(),
    "{} is missing: run `git submodule update --init`",
    source.display()
  );
  println!("cargo:rerun-if-changed={}", source.display());
  println!("cargo:rerun-if-changed={}", dir.join("libMTSMaster.h").display());

  let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
  let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

  let mut build = cc::Build::new();
  build
    .cpp(true)
    .file(&source)
    .include(&dir)
    .warnings(false)
    .flag_if_supported("-fno-exceptions")
    .flag_if_supported("-fno-rtti");
  let static_stdcpp = os == "windows" && target_env == "gnu";
  if static_stdcpp {
    // windows-gnu links libstdc++ dynamically by default, so the plugin would need
    // libstdc++-6.dll next to it, which Windows doesn't have. Link it statically instead,
    // after this library (static archives only resolve symbols needed by what comes before).
    build.cpp_link_stdlib(None);
  }
  build.compile("MTSMaster");
  if static_stdcpp {
    println!("cargo:rustc-link-lib=static:-bundle=stdc++");
  }

  if os == "linux" {
    // dlopen lives in libdl before glibc 2.34.
    println!("cargo:rustc-link-lib=dl");
  }
  println!("cargo:include={}", dir.display());
}
