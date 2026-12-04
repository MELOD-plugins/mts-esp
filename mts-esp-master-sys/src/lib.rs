//! Raw, unsafe bindings to ODDSound's [MTS-ESP](https://github.com/ODDSound/MTS-ESP) master
//! library (`libMTSMaster`), for a plugin that sets the tuning of every MTS-ESP client in the
//! session.
//!
//! `libMTSMaster.cpp` is compiled into this crate. It loads the user's installed `libMTS`
//! dynamic library at run time; when that isn't installed, every function is a no-op.
//! Only one master may be registered at a time: check [`MTS_CanRegisterMaster`] before
//! [`MTS_RegisterMaster`]. See `MTS-ESP/Master/libMTSMaster.h` for the full protocol,
//! including the IPC/reinitialize case.

#![no_std]
#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]

include!("bindings.rs");

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn links_and_queries() {
    // Read-only calls: registering would take over a running MTS-ESP session.
    unsafe {
      let _ = MTS_CanRegisterMaster();
      let _ = MTS_HasIPC();
      assert!(MTS_GetNumClients() >= 0);
    }
  }
}
