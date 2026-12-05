//! Raw, unsafe bindings to ODDSound's [`MTS-ESP`](https://github.com/ODDSound/MTS-ESP) master
//! library (`libMTSMaster`), for a plugin that sets the tuning of every MTS-ESP client in the
//! session. Most plugins want the safe [`mts-esp-master`](https://docs.rs/mts-esp-master) crate
//! instead.
//!
//! `libMTSMaster.cpp` is compiled into this crate. It loads the user's installed `libMTS`
//! dynamic library at run time; when that isn't installed, every function is a no-op.
//! Only one master may be registered at a time: check [`MTS_CanRegisterMaster`] before
//! [`MTS_RegisterMaster`]. See upstream's
//! [`libMTSMaster.h`](https://github.com/ODDSound/MTS-ESP/blob/main/Master/libMTSMaster.h)
//! (also in this crate's `upstream/`) for the full protocol, including the IPC/reinitialize
//! case.
//!
//! # Safety
//!
//! - Call [`MTS_RegisterMaster`] only when [`MTS_CanRegisterMaster`] returned true, or right
//!   after [`MTS_Reinitialize`] (which only when it returned false and [`MTS_HasIPC`] true, with
//!   the user's consent). Deregister once, and only a master you registered.
//! - `libMTS` doesn't lock its tables: calls that set the tuning must not overlap each other.
//! - `freqs` points to 128 values, `name` to a NUL-terminated string.
//! - Don't call these while the plugin binary is being unloaded (`libMTS` is unloaded then).
//!
//! ```no_run
//! # // Not run: it would take over the MTS-ESP session of whoever runs the doc tests.
//! use mts_esp_master_sys::*;
//!
//! let a432: [f64; 128] = core::array::from_fn(|k| 432.0 * ((k as f64 - 69.0) / 12.0).exp2());
//! // SAFETY: registers only when no master is connected, sets the tuning from this thread
//! // alone, and deregisters once.
//! unsafe {
//!   if MTS_CanRegisterMaster() {
//!     MTS_RegisterMaster();
//!     MTS_SetNoteTunings(a432.as_ptr());
//!     MTS_SetScaleName(c"12-TET, A = 432 Hz".as_ptr());
//!     MTS_DeregisterMaster();
//!   }
//! }
//! ```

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
