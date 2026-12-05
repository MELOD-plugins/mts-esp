//! Safe bindings to the client side of ODDSound's [`MTS-ESP`](https://github.com/ODDSound/MTS-ESP)
//! microtuning, for synths that follow the tuning a master plugin sets for the whole session
//! (the master side is the [`mts-esp-master`](https://docs.rs/mts-esp-master) crate).
//!
//! Each plugin instance owns one [`Client`]. On every note-on, ask it whether to play the note
//! ([`Client::should_filter_note`]) and at which pitch ([`Client::note_to_frequency`] or
//! [`Client::retuning_in_semitones`]); keep asking while the note is held so it follows tuning
//! changes. Without a master the client returns 12-TET, or the tuning from MTS SysEx messages
//! given to [`Client::parse_midi`].
//!
//! The user's installed `libMTS` is loaded when the plugin binary loads. Without it every call
//! still works and simply never sees a master.
//!
//! # Notes and channels
//!
//! Notes are MIDI note numbers 0..=127 (higher values wrap). Channels are `Some(0..=15)`, or
//! `None` when the channel isn't known; pass the channel whenever possible, as masters may use
//! per-channel tables (for keyboards with more than 128 keys) and per-channel note filtering.
//! Upstream recommends not passing it while the plugin is in MPE mode. Channels above 15 count
//! as unknown.
//!
//! # Threads and real time
//!
//! [`Client::new`] and dropping a client allocate and talk to `libMTS`: do both off the audio
//! thread. Everything else is real-time safe (no allocation or locks on our side; `libMTS` is
//! built to be called from audio threads) except [`Client::scale_name`], which returns a
//! `String` ([`Client::scale_name_into`] doesn't). [`Client::frequency_to_note_and_channel`]
//! may call into `libMTS` about 2000 times: fine per note, not per sample.
//! Queries that update the client's caches take `&mut self`; the rest take `&self`. A client is
//! `Send` and `Sync`.
//!
//! Don't keep a [`Client`] in a `static` or a thread-local: `libMTS` is unloaded with the
//! plugin binary, and a client dropped after that would call into it.
//!
//! ```
//! let mut client = mts_esp_client::Client::new();
//! if !client.should_filter_note(69, Some(0)) {
//!   let hz = client.note_to_frequency(69, Some(0));
//!   assert!(hz > 0.0);
//! }
//! ```

use core::{ffi::CStr, fmt, ptr::NonNull};

use mts_esp_client_sys as sys;

/// A registered MTS-ESP client: one per plugin instance. Deregisters on drop.
pub struct Client {
  raw: NonNull<sys::MTSClient>,
}

// SAFETY: the C++ client has no thread affinity. Methods that write its state take `&mut self`;
// the `&self` ones only read it (written only under `&mut self`) or call into libMTS, which is
// built to be called from every plugin's threads.
unsafe impl Send for Client {}
unsafe impl Sync for Client {}

impl Client {
  /// Registers a client with MTS-ESP. Call it when the plugin instance is created (not on the
  /// audio thread).
  ///
  /// # Panics
  ///
  /// If `MTS_RegisterClient` returns null, which it doesn't: it allocates with C++ `new`.
  #[must_use]
  pub fn new() -> Self {
    // SAFETY: no preconditions; the result is checked for null.
    let raw = unsafe { sys::MTS_RegisterClient() };
    Self {
      raw: NonNull::new(raw).expect("MTS_RegisterClient returned null"),
    }
  }

  fn ptr(&self) -> *mut sys::MTSClient {
    self.raw.as_ptr()
  }

  /// Whether a master plugin is connected, so its tuning is in use.
  #[must_use]
  pub fn has_master(&self) -> bool {
    // SAFETY: `ptr` is a live client.
    unsafe { sys::MTS_HasMaster(self.ptr()) }
  }

  /// Whether the installed `libMTS` is older than this API and may lack some features. Worth
  /// telling the user, with a pointer to the installers at
  /// <https://github.com/ODDSound/MTS-ESP/tree/main/libMTS>.
  #[must_use]
  pub fn should_update_library(&self) -> bool {
    // SAFETY: `ptr` is a live client.
    unsafe { sys::MTS_Client_ShouldUpdateLibrary(self.ptr()) }
  }

  /// Whether the master unmapped this note, so a note-on for it should play nothing.
  #[must_use]
  pub fn should_filter_note(&mut self, note: u8, channel: Option<u8>) -> bool {
    // SAFETY: `ptr` is a live client, `&mut self` covers the state it updates.
    unsafe { sys::MTS_ShouldFilterNote(self.ptr(), note_arg(note), channel_arg(channel)) }
  }

  /// The note's frequency in Hz.
  #[must_use]
  pub fn note_to_frequency(&mut self, note: u8, channel: Option<u8>) -> f64 {
    // SAFETY: as in `should_filter_note`.
    unsafe { sys::MTS_NoteToFrequency(self.ptr(), note_arg(note), channel_arg(channel)) }
  }

  /// How far the note is retuned from 12-TET (A4 = 440 Hz), in semitones.
  #[must_use]
  pub fn retuning_in_semitones(&mut self, note: u8, channel: Option<u8>) -> f64 {
    // SAFETY: as in `should_filter_note`.
    unsafe { sys::MTS_RetuningInSemitones(self.ptr(), note_arg(note), channel_arg(channel)) }
  }

  /// The note's frequency divided by its 12-TET frequency (A4 = 440 Hz).
  #[must_use]
  pub fn retuning_as_ratio(&mut self, note: u8, channel: Option<u8>) -> f64 {
    // SAFETY: as in `should_filter_note`.
    unsafe { sys::MTS_RetuningAsRatio(self.ptr(), note_arg(note), channel_arg(channel)) }
  }

  /// The mapped note whose pitch is closest to `hz`. When the note will be sent on a known
  /// channel, pass it, so that channel's table is used.
  #[must_use]
  pub fn frequency_to_note(&self, hz: f64, channel: Option<u8>) -> u8 {
    // SAFETY: `ptr` is a live client; this only reads its state.
    let note = unsafe { sys::MTS_FrequencyToNote(self.ptr(), hz, channel_arg(channel)) };
    note as u8 & 127
  }

  /// The mapped note closest to `hz` and the channel (0..=15) to send it on, for senders free to
  /// pick any channel; multi-channel tables are searched too.
  ///
  /// ```
  /// // An arpeggiator sending a 300 Hz note to a tuned synth
  /// let client = mts_esp_client::Client::new();
  /// let (note, channel) = client.frequency_to_note_and_channel(300.0);
  /// let note_on = [0x90 | channel, note, 100];
  /// # assert!(note < 128 && channel < 16);
  /// ```
  #[must_use]
  pub fn frequency_to_note_and_channel(&self, hz: f64) -> (u8, u8) {
    let mut channel: core::ffi::c_schar = 0;
    // SAFETY: `ptr` is a live client and `channel` a valid place for the result.
    let note = unsafe { sys::MTS_FrequencyToNoteAndChannel(self.ptr(), hz, &raw mut channel) };
    (note as u8 & 127, channel as u8 & 15)
  }

  /// The current scale's name: the master's, or the one from MTS SysEx ("12-TET" before any).
  /// Allocates. While the master renames the scale, it may return a mix of the old and new
  /// names; the next call has the new one.
  #[must_use]
  pub fn scale_name(&self) -> String {
    // SAFETY: `ptr` is a live client.
    let name = unsafe { sys::MTS_GetScaleName(self.ptr()) };
    if name.is_null() {
      return String::new();
    }
    // SAFETY: a non-null result is a NUL-terminated string that stays valid: the client's own
    // buffer (only `parse_midi`, under `&mut self`, writes it) or, with a master, `libMTS`'s
    // fixed buffer. A master renaming the scale meanwhile may leave a mix of the old and new
    // names, never a missing NUL. It is copied right away.
    unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned()
  }

  /// Copies as much of the scale's name as fits into `out` and returns how many bytes it copied.
  /// Real-time safe, unlike [`Client::scale_name`]. Like it, it may read a mix of two names while
  /// the master renames the scale.
  ///
  /// The bytes are usually UTF-8 but not always (a master may set any bytes), and the cut may
  /// fall inside a character: decode them lossily, e.g. with [`String::from_utf8_lossy`].
  ///
  /// ```
  /// let client = mts_esp_client::Client::new();
  /// let mut buf = [0; 64];
  /// let len = client.scale_name_into(&mut buf);
  /// let name = String::from_utf8_lossy(&buf[..len]); // later, off the audio thread
  /// # assert!(!name.is_empty());
  /// ```
  pub fn scale_name_into(&self, out: &mut [u8]) -> usize {
    // SAFETY: `ptr` is a live client.
    let name = unsafe { sys::MTS_GetScaleName(self.ptr()) };
    if name.is_null() {
      return 0;
    }
    // SAFETY: as in `scale_name`; `to_bytes` only scans to the NUL.
    let bytes = unsafe { CStr::from_ptr(name) }.to_bytes();
    let n = bytes.len().min(out.len());
    out[..n].copy_from_slice(&bytes[..n]);
    n
  }

  /// The ratio of the scale's period (2.0 for an octave, the default without a master).
  #[must_use]
  pub fn period_ratio(&self) -> f64 {
    // SAFETY: `ptr` is a live client.
    unsafe { sys::MTS_GetPeriodRatio(self.ptr()) }
  }

  /// The scale's period in semitones (12.0 without a master).
  #[must_use]
  pub fn period_semitones(&mut self) -> f64 {
    // SAFETY: `ptr` is a live client, `&mut self` covers the cache it updates.
    unsafe { sys::MTS_GetPeriodSemitones(self.ptr()) }
  }

  /// The number of keys between repeats of the keyboard mapping, if the master gave one.
  /// Without a master, 12 after a scale/octave MTS SysEx message, until an MTS message of
  /// another format.
  #[must_use]
  pub fn map_size(&self) -> Option<u8> {
    // SAFETY: `ptr` is a live client.
    valid_key(unsafe { sys::MTS_GetMapSize(self.ptr()) })
  }

  /// The key the keyboard mapping starts on, if the master gave one. Without a master, 60 after
  /// a scale/octave MTS SysEx message, until an MTS message of another format.
  #[must_use]
  pub fn map_start_key(&self) -> Option<u8> {
    // SAFETY: `ptr` is a live client.
    valid_key(unsafe { sys::MTS_GetMapStartKey(self.ptr()) })
  }

  /// The key whose frequency the tuning is defined from, if the master gave one.
  #[must_use]
  pub fn ref_key(&self) -> Option<u8> {
    // SAFETY: `ptr` is a live client.
    valid_key(unsafe { sys::MTS_GetRefKey(self.ptr()) })
  }

  /// Reads the MIDI Tuning Standard SysEx messages (every format) in `data`, retuning the client
  /// while no master is connected. `data` may hold any number of messages, and other MIDI, which
  /// is skipped. Messages must be whole: the parser keeps no state between calls.
  ///
  /// Each MTS message of a format other than scale/octave resets [`Client::map_size`] and
  /// [`Client::map_start_key`] (upstream's parser does). The tuning itself stays.
  ///
  /// ```
  /// let mut client = mts_esp_client::Client::new();
  /// // Single note tuning change (real time): note 69 sounds as note 70
  /// client.parse_midi(&[0xF0, 0x7F, 0x7F, 0x08, 0x02, 0x00, 0x01, 69, 70, 0x00, 0x00, 0xF7]);
  /// assert!(client.has_received_mts_sysex());
  /// if !client.has_master() {
  ///   assert!((client.retuning_in_semitones(69, None) - 1.0).abs() < 1e-6);
  /// }
  /// ```
  pub fn parse_midi(&mut self, data: &[u8]) {
    // Upstream's parser doesn't reset its note counter between messages, so a second message in
    // the same call is misread: pass it one message at a time. Only MTS ones, as it resets the
    // map size and start key for anything else.
    for message in mts_messages(data) {
      // Slices longer than i32::MAX can't be passed at once; MTS messages are far shorter.
      let len = message.len().min(i32::MAX as usize);
      // SAFETY: `ptr` is a live client, `&mut self` covers the tables it updates, and `message`
      // is valid for `len` bytes.
      unsafe { sys::MTS_ParseMIDIDataU(self.ptr(), message.as_ptr(), len as _) }
    }
  }

  /// Whether a valid MTS SysEx message was received, so its tuning is used without a master.
  #[must_use]
  pub fn has_received_mts_sysex(&self) -> bool {
    // SAFETY: `ptr` is a live client.
    unsafe { sys::MTS_HasReceivedMTSSysEx(self.ptr()) }
  }
}

impl Default for Client {
  fn default() -> Self {
    Self::new()
  }
}

impl Drop for Client {
  fn drop(&mut self) {
    // SAFETY: `ptr` came from MTS_RegisterClient and is deregistered once.
    unsafe { sys::MTS_DeregisterClient(self.ptr()) }
  }
}

impl fmt::Debug for Client {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_struct("Client")
      .field("has_master", &self.has_master())
      .finish_non_exhaustive()
  }
}

fn note_arg(note: u8) -> core::ffi::c_char {
  (note & 127) as _
}

fn channel_arg(channel: Option<u8>) -> core::ffi::c_schar {
  match channel {
    Some(c) if c < 16 => c as _,
    _ => -1,
  }
}

fn valid_key(value: core::ffi::c_schar) -> Option<u8> {
  (value >= 0).then_some(value as u8)
}

/// The MTS SysEx messages in `data`: each from its `0xF0` to its `0xF7`, or to the next `0xF0`
/// or the end when unterminated. A message is MTS when its first data bytes (skipping status
/// bytes, as upstream does) are a universal SysEx ID (`0x7E`/`0x7F`), any device ID and `0x08`.
fn mts_messages(mut data: &[u8]) -> impl Iterator<Item = &[u8]> {
  core::iter::from_fn(move || {
    loop {
      let start = data.iter().position(|&b| b == 0xF0)?;
      let body = &data[start + 1..];
      let len = match body.iter().position(|&b| b == 0xF0 || b == 0xF7) {
        Some(i) if body[i] == 0xF7 => i + 1,
        Some(i) => i,
        None => body.len(),
      };
      let message = &data[start..=start + len];
      data = &body[len..];
      let mut header = message[1..].iter().copied().filter(|&b| b < 0x80);
      if matches!(header.next(), Some(0x7E | 0x7F)) && header.next().is_some() && header.next() == Some(0x08) {
        return Some(message);
      }
    }
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  fn assert_send_sync<T: Send + Sync>() {}

  #[test]
  fn is_send_and_sync() {
    assert_send_sync::<Client>();
  }

  #[test]
  fn arguments() {
    assert_eq!(note_arg(200), 72);
    assert_eq!(channel_arg(None), -1);
    assert_eq!(channel_arg(Some(15)), 15);
    assert_eq!(channel_arg(Some(16)), -1);
    assert_eq!(valid_key(-1), None);
    assert_eq!(valid_key(60), Some(60));
  }

  #[test]
  fn twelve_tet_without_master() {
    let mut client = Client::new();
    if client.has_master() {
      return;
    }
    assert!((client.note_to_frequency(69, None) - 440.0).abs() < 1e-9);
    assert!((client.note_to_frequency(81, Some(3)) - 880.0).abs() < 1e-9);
    assert_eq!(client.retuning_in_semitones(60, Some(0)), 0.0);
    assert_eq!(client.retuning_as_ratio(60, Some(0)), 1.0);
    assert!(!client.should_filter_note(60, Some(0)));
    assert_eq!(client.frequency_to_note(445.0, None), 69);
    assert_eq!(client.frequency_to_note_and_channel(261.0), (60, 0));
    assert_eq!(client.scale_name(), "12-TET");
    let mut buf = [0; 4];
    assert_eq!(client.scale_name_into(&mut buf), 4);
    assert_eq!(&buf, b"12-T");
    assert_eq!(client.period_ratio(), 2.0);
    assert!((client.period_semitones() - 12.0).abs() < 1e-9);
    assert_eq!(
      (client.map_size(), client.map_start_key(), client.ref_key()),
      (None, None, None)
    );
    assert!(!client.has_received_mts_sysex());
  }

  #[test]
  fn sysex_retunes_without_master() {
    let mut client = Client::new();
    if client.has_master() {
      return;
    }
    // Single note tuning change (real time): note 69 to MIDI note 70 + 0x2000 / 16383 semitone
    // (libMTS divides the 14-bit fraction by 16383).
    client.parse_midi(&[0xF0, 0x7F, 0x7F, 0x08, 0x02, 0x00, 0x01, 69, 70, 0x40, 0x00, 0xF7]);
    assert!(client.has_received_mts_sysex());
    let semitones = 1.0 + 8192.0 / 16383.0;
    assert!((client.retuning_in_semitones(69, None) - semitones).abs() < 1e-9);
    assert!((client.retuning_as_ratio(69, None) - (semitones / 12.0).exp2()).abs() < 1e-9);
    assert!(client.retuning_in_semitones(68, None).abs() < 1e-9);
  }

  #[test]
  fn finds_mts_messages() {
    let data = [
      0x90, 60, 100, // note-on
      0xF0, 0x7F, 0x7F, 0x08, 0x02, 0xF7, // MTS
      0xF0, 0x43, 0x10, 0xF7, // other SysEx
      0xF0, 0x7E, 0xF8, 0x00, 0x08, 0x09, // MTS with a clock byte, unterminated
      0xF0, 0x7E, 0x00, // too short
      0xF0, 0x7E, 0x00, 0x08, // MTS, cut at the end
    ];
    let found: Vec<&[u8]> = mts_messages(&data).collect();
    assert_eq!(
      found,
      [
        &[0xF0, 0x7F, 0x7F, 0x08, 0x02, 0xF7][..],
        &[0xF0, 0x7E, 0xF8, 0x00, 0x08, 0x09],
        &[0xF0, 0x7E, 0x00, 0x08],
      ]
    );
    assert_eq!(mts_messages(&[]).count(), 0);
  }

  /// A single note tuning change (real time) retuning each `(note, to)` to MIDI note `to`.
  fn single_note_message(tunings: &[(u8, u8)]) -> Vec<u8> {
    let mut m = vec![0xF0, 0x7F, 0x7F, 0x08, 0x02, 0x00, tunings.len() as u8];
    for &(note, to) in tunings {
      m.extend([note, to, 0, 0]);
    }
    m.push(0xF7);
    m
  }

  /// A scale/octave tuning (2-byte, non-real time, every channel) detuning C by `c_detune`/8192
  /// semitone; the other pitch classes stay.
  fn octave_message(c_detune: u16) -> Vec<u8> {
    let mut m = vec![0xF0, 0x7E, 0x7F, 0x08, 0x09, 0x03, 0x7F, 0x7F];
    let c = 0x2000 + c_detune;
    m.extend([(c >> 7) as u8, (c & 127) as u8]);
    for _ in 1..12 {
      m.extend([0x40, 0x00]);
    }
    m.push(0xF7);
    m
  }

  #[test]
  fn several_messages_in_one_call() {
    let mut client = Client::new();
    if client.has_master() {
      return;
    }
    let mut data = octave_message(0);
    data.extend(octave_message(2048));
    data.extend(single_note_message(&[(60, 62)]));
    data.extend(single_note_message(&[(64, 66), (67, 69)]));
    client.parse_midi(&data);
    // The last octave message detunes every C, then the single note messages retune their notes.
    for (note, semitones) in [(0, 0.25), (12, 0.25), (120, 0.25), (60, 2.0), (64, 2.0), (67, 2.0)] {
      let retuning = client.retuning_in_semitones(note, None);
      assert!((retuning - semitones).abs() < 1e-3, "note {note}: {retuning}");
    }
    // The last message isn't octave-format.
    assert_eq!((client.map_size(), client.map_start_key()), (None, None));
  }

  #[test]
  fn other_midi_keeps_the_map() {
    let mut client = Client::new();
    if client.has_master() {
      return;
    }
    client.parse_midi(&octave_message(0));
    client.parse_midi(&[0x90, 60, 100, 0xF0, 0x43, 0x10, 0xF7]);
    assert_eq!((client.map_size(), client.map_start_key()), (Some(12), Some(60)));
    client.parse_midi(&single_note_message(&[(60, 61)]));
    assert_eq!((client.map_size(), client.map_start_key()), (None, None));
  }

  #[test]
  fn ignores_other_midi() {
    let mut client = Client::new();
    client.parse_midi(&[0x90, 60, 100, 0x80, 60, 0]);
    client.parse_midi(&[]);
    assert!(!client.has_received_mts_sysex());
  }
}
