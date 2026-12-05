//! Raw, unsafe bindings to ODDSound's [`MTS-ESP`](https://github.com/ODDSound/MTS-ESP) client
//! library (`libMTSClient`), for plugins that follow a microtuning master. Most plugins want the
//! safe [`mts-esp-client`](https://docs.rs/mts-esp-client) crate instead.
//!
//! `libMTSClient.cpp` is compiled into this crate. It loads the user's installed `libMTS`
//! dynamic library at run time; when that isn't installed, every function still works and
//! returns 12-TET tuning. See upstream's
//! [`libMTSClient.h`](https://github.com/ODDSound/MTS-ESP/blob/main/Client/libMTSClient.h)
//! (also in this crate's `upstream/`) for the integration steps.
//!
//! Register one client per plugin instance with [`MTS_RegisterClient`] and pass it to
//! [`MTS_DeregisterClient`] when the instance goes away. MIDI notes are 0..=127, channels
//! 0..=15, or -1 when unknown.
//!
//! # Safety
//!
//! - Every `client` argument is null (the functions then answer for 12-TET) or a client from
//!   [`MTS_RegisterClient`] that wasn't deregistered yet. Deregister each client once.
//! - A client isn't synchronized: calls that update its state ([`MTS_ParseMIDIDataU`] and the
//!   tuning queries, which write caches) must not overlap other calls on the same client.
//! - `buffer` is valid for `len` bytes, and `midichannel` in [`MTS_FrequencyToNoteAndChannel`]
//!   is null or valid for a write.
//! - The string from [`MTS_GetScaleName`] is only valid until the next call on the client.
//! - Don't use a client after the plugin binary is being unloaded (`libMTS` is unloaded then).
//!
//! ```
//! use mts_esp_client_sys::*;
//!
//! // SAFETY: the client is used only here, then deregistered once.
//! unsafe {
//!   let client = MTS_RegisterClient();
//!   let hz = MTS_NoteToFrequency(client, 69, -1);
//!   assert!(hz > 0.0);
//!   MTS_DeregisterClient(client);
//! }
//! ```

#![no_std]
#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]

include!("bindings.rs");

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn twelve_tet_without_a_client() {
    let freq = unsafe { MTS_NoteToFrequency(core::ptr::null_mut(), 69, -1) };
    assert!((freq - 440.0).abs() < 1e-9);
    assert_eq!(unsafe { MTS_FrequencyToNote(core::ptr::null_mut(), 440.0, -1) }, 69);
  }

  #[test]
  fn register_and_query() {
    unsafe {
      let client = MTS_RegisterClient();
      assert!(!client.is_null());
      assert!(MTS_NoteToFrequency(client, 60, 0) > 0.0);
      assert!(!MTS_GetScaleName(client).is_null());
      MTS_DeregisterClient(client);
    }
  }

  #[test]
  fn parses_mts_sysex() {
    // Single note tuning change (real time): note 69 to MIDI note 70 (466.16 Hz).
    let sysex: [u8; 12] = [0xF0, 0x7F, 0x7F, 0x08, 0x02, 0x00, 0x01, 69, 70, 0x00, 0x00, 0xF7];
    unsafe {
      let client = MTS_RegisterClient();
      MTS_ParseMIDIDataU(client, sysex.as_ptr(), sysex.len() as _);
      assert!(MTS_HasReceivedMTSSysEx(client));
      if !MTS_HasMaster(client) {
        assert!((MTS_RetuningInSemitones(client, 69, -1) - 1.0).abs() < 1e-6);
      }
      MTS_DeregisterClient(client);
    }
  }
}
