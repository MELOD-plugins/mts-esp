//! Safe bindings to the master side of ODDSound's [`MTS-ESP`](https://github.com/ODDSound/MTS-ESP)
//! microtuning, for a plugin that sets the tuning of every MTS-ESP client in the session (the
//! client side is the [`mts-esp-client`](https://docs.rs/mts-esp-client) crate).
//!
//! Only one master may be registered in a session. [`Master::register`] registers one, or says
//! why it can't ([`RegisterError`]); the [`Master`] it returns sets the tuning and deregisters
//! when dropped. Clients that check note filtering also skip the notes it filters; give every
//! note a frequency anyway (upstream suggests the next lower mapped note's), as filtering is
//! optional for clients.
//!
//! The user's installed `libMTS` is loaded when the plugin binary loads. Without it,
//! registering succeeds and every call does nothing: no client can see us then either.
//!
//! # Notes and channels
//!
//! As in `mts-esp-client`: notes are MIDI note numbers 0..=127 (higher values wrap), and an
//! optional channel is `Some(0..=15)` or `None` for every channel (channels above 15 count as
//! `None`). The multi-channel calls take a channel 0..=15 and do nothing for higher ones.
//!
//! Frequencies and the period ratio must be finite and positive: they are passed on as given,
//! and clients compute with them (a zero frequency gives them an infinite retuning).
//!
//! # Threads and real time
//!
//! [`Master::register`], dropping a master and [`RegisterError::reinitialize`] talk to `libMTS`
//! about the session: do them off the audio thread. Everything else is real-time safe (no
//! allocation or locks on our side; [`Master::set_scale_name`] copies into a stack buffer).
//!
//! A master is `Send` and `Sync`. Calls that change the session's tuning take `&mut self`, as
//! `libMTS` doesn't lock its tables: to set the tuning from several threads, share the master
//! behind a lock. Clients read the tables while the master writes them; that is how MTS-ESP
//! works.
//!
//! Don't keep a [`Master`] in a `static` or a thread-local: `libMTS` is unloaded with the
//! plugin binary, and a master dropped after that would call into it.
//!
//! ```no_run
//! # // Not run: it would take over the MTS-ESP session of whoever runs the doc tests.
//! match mts_esp_master::Master::register() {
//!   Ok(mut master) => {
//!     // Keep `master` in the plugin instance: dropping it deregisters.
//!     // 12-TET with A4 = 432 Hz
//!     let a432: [f64; 128] = core::array::from_fn(|k| 432.0 * ((k as f64 - 69.0) / 12.0).exp2());
//!     master.set_note_tunings(&a432);
//!     master.set_scale_name("12-TET, A = 432 Hz");
//!   }
//!   // Another master is connected. With IPC, it may be one left behind by a crashed host:
//!   // the user may choose to take over
//!   Err(e) if e.can_reinitialize() => {}
//!   Err(_) => {}
//! }
//! ```

#![cfg_attr(not(test), no_std)]

use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};

use mts_esp_master_sys as sys;

/// The longest scale name passed on, in bytes (longer ones are cut at a character boundary).
pub const SCALE_NAME_CAPACITY: usize = 255;

/// Whether this plugin binary has a [`Master`]: `libMTS` only counts masters, so two instances
/// of a plugin, both checking before either registers, must be kept apart here. Each binary
/// that links this crate has its own flag, so it can't keep apart masters of different plugins
/// (or of other vendors) in one process; `libMTS` alone decides there.
static REGISTERED: AtomicBool = AtomicBool::new(false);

/// The registered MTS-ESP master of the session. Deregisters on drop.
///
/// Another plugin may take the session over with [`RegisterError::reinitialize`] while this
/// master is alive. `libMTS` has no way to tell us: this master's calls then change the new
/// master's tuning, and dropping it deregisters the new master. Only the user can sort that out
/// (by removing one of the two), so say in the plugin that it is the session's master.
///
/// ```no_run
/// # // Not run: it would take over the MTS-ESP session of whoever runs the doc tests.
/// /// A plugin instance that sets the session's tuning when it can.
/// struct Plugin {
///   master: Option<mts_esp_master::Master>,
/// }
///
/// impl Plugin {
///   fn new() -> Self {
///     Self { master: mts_esp_master::Master::register().ok() }
///   }
///
///   fn tuning_changed(&mut self, hz: &[f64; 128], name: &str) {
///     if let Some(master) = &mut self.master {
///       master.set_note_tunings(hz);
///       master.set_scale_name(name);
///     }
///   }
/// }
/// ```
pub struct Master {
  _private: (),
}

/// Why [`Master::register`] didn't register.
///
/// Neither `Copy` nor `Clone`: an error describes the session when registering failed, so
/// [`RegisterError::reinitialize`] consumes it. Ask the user right away rather than keeping it.
#[derive(Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RegisterError {
  /// Another master is connected (in this session, or left behind by a host that crashed).
  /// Tell the user; offer [`RegisterError::reinitialize`] only if
  /// [`RegisterError::can_reinitialize`].
  #[non_exhaustive]
  Taken {
    /// The session shares tuning between processes (IPC), so the master may be a stale one from
    /// a crashed process.
    ipc: bool,
  },
  /// This plugin binary already has a [`Master`] (another instance of the plugin).
  AlreadyRegistered,
}

impl RegisterError {
  /// Whether the user may be offered to reinitialize MTS-ESP: only when another master is
  /// connected and IPC is in use (upstream's rule; without IPC, the master is surely alive).
  #[must_use]
  pub fn can_reinitialize(&self) -> bool {
    matches!(self, RegisterError::Taken { ipc: true })
  }

  /// Resets MTS-ESP (tuning, scale name, filters, the client count and the master connection)
  /// and registers us. Only for when the user chose it, right after being told another master
  /// seems connected: a live one loses the session, and `libMTS` can't tell a live master from
  /// one left by a crash. The master it displaces isn't told: when that one is dropped later, it
  /// deregisters ours (see [`Master`]). If no master is connected any more, this registers
  /// without resetting.
  /// `None` when [`RegisterError::can_reinitialize`] is false, or this plugin binary got a
  /// master meanwhile.
  ///
  /// ```no_run
  /// # // Not run: it would take over the MTS-ESP session of whoever runs the doc tests.
  /// # fn user_agrees_to_take_over() -> bool { true }
  /// let master = match mts_esp_master::Master::register() {
  ///   Ok(master) => Some(master),
  ///   Err(e) if e.can_reinitialize() && user_agrees_to_take_over() => e.reinitialize(),
  ///   Err(_) => None,
  /// };
  /// ```
  #[must_use]
  pub fn reinitialize(self) -> Option<Master> {
    if !self.can_reinitialize() {
      return None;
    }
    let guard = BinaryGuard::take()?;
    // SAFETY: no preconditions.
    if !unsafe { sys::MTS_CanRegisterMaster() } {
      // SAFETY: no preconditions; upstream allows it when registering failed and IPC is in use,
      // which `can_reinitialize` checked.
      unsafe { sys::MTS_Reinitialize() };
    }
    // SAFETY: no master is connected now, so upstream allows registering.
    unsafe { sys::MTS_RegisterMaster() };
    Some(guard.into_master())
  }
}

impl fmt::Display for RegisterError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      RegisterError::Taken { .. } => f.write_str("another MTS-ESP master is connected"),
      RegisterError::AlreadyRegistered => f.write_str("this plugin already has an MTS-ESP master instance"),
    }
  }
}

impl core::error::Error for RegisterError {}

/// The plugin binary's claim on [`REGISTERED`], given back if registering doesn't go through.
struct BinaryGuard;

impl BinaryGuard {
  fn take() -> Option<Self> {
    REGISTERED
      .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
      .is_ok()
      .then_some(BinaryGuard)
  }

  /// Registered: the master keeps the claim.
  fn into_master(self) -> Master {
    core::mem::forget(self);
    Master { _private: () }
  }
}

impl Drop for BinaryGuard {
  fn drop(&mut self) {
    REGISTERED.store(false, Ordering::Release);
  }
}

/// Whether a master could be registered now (no other is connected). [`Master::register`]
/// checks it itself.
#[must_use]
pub fn can_register() -> bool {
  // SAFETY: no preconditions.
  !REGISTERED.load(Ordering::Acquire) && unsafe { sys::MTS_CanRegisterMaster() }
}

/// Whether this process shares MTS-ESP tuning with other processes (IPC), for hosts that run
/// plugins in processes of their own.
#[must_use]
pub fn has_ipc() -> bool {
  // SAFETY: no preconditions.
  unsafe { sys::MTS_HasIPC() }
}

impl Master {
  /// Registers as the session's master, unless another master is connected. Call it when the
  /// plugin instance is created (not on the audio thread).
  ///
  /// # Errors
  ///
  /// [`RegisterError::AlreadyRegistered`] when this plugin binary already has a master, and
  /// [`RegisterError::Taken`] when `libMTS` has another master connected.
  pub fn register() -> Result<Master, RegisterError> {
    let guard = BinaryGuard::take().ok_or(RegisterError::AlreadyRegistered)?;
    // SAFETY: no preconditions.
    if !unsafe { sys::MTS_CanRegisterMaster() } {
      return Err(RegisterError::Taken { ipc: has_ipc() });
    }
    // SAFETY: no master is connected, so upstream allows registering.
    unsafe { sys::MTS_RegisterMaster() };
    Ok(guard.into_master())
  }

  /// Whether the installed `libMTS` is older than this API and may lack some features. Worth
  /// telling the user, with a pointer to the installers at
  /// <https://github.com/ODDSound/MTS-ESP/tree/main/libMTS>.
  #[must_use]
  pub fn should_update_library(&self) -> bool {
    // SAFETY: no preconditions.
    unsafe { sys::MTS_Master_ShouldUpdateLibrary() }
  }

  /// How many clients are connected, to show the user.
  #[must_use]
  pub fn num_clients(&self) -> usize {
    // SAFETY: no preconditions.
    let n = unsafe { sys::MTS_GetNumClients() };
    n.max(0) as usize
  }

  /// Every note's frequency in Hz, by note number.
  pub fn set_note_tunings(&mut self, hz: &[f64; 128]) {
    // SAFETY: `hz` holds the 128 values the call reads.
    unsafe { sys::MTS_SetNoteTunings(hz.as_ptr()) }
  }

  /// One note's frequency in Hz.
  pub fn set_note_tuning(&mut self, note: u8, hz: f64) {
    // SAFETY: no preconditions.
    unsafe { sys::MTS_SetNoteTuning(hz, note_arg(note)) }
  }

  /// The scale's name, shown by clients (cut to [`SCALE_NAME_CAPACITY`] bytes, and at a NUL).
  pub fn set_scale_name(&mut self, name: &str) {
    let mut buf = [0u8; SCALE_NAME_CAPACITY + 1];
    let len = c_name(name, &mut buf);
    debug_assert_eq!(buf[len], 0);
    // SAFETY: `buf` is NUL-terminated; libMTS copies the name before returning (clients read it
    // from libMTS's own storage, across processes with IPC).
    unsafe { sys::MTS_SetScaleName(buf.as_ptr().cast()) }
  }

  /// The ratio of the scale's period (2.0 for an octave).
  pub fn set_period_ratio(&mut self, ratio: f64) {
    // SAFETY: no preconditions.
    unsafe { sys::MTS_SetPeriodRatio(ratio) }
  }

  /// The number of keys between repeats of the keyboard mapping (`None`: not given, or not
  /// relevant to the tuning; values above 127 count as `None`).
  pub fn set_map_size(&mut self, size: Option<u8>) {
    // SAFETY: no preconditions.
    unsafe { sys::MTS_SetMapSize(key_arg(size)) }
  }

  /// The key the keyboard mapping starts on (`None`: not given).
  pub fn set_map_start_key(&mut self, key: Option<u8>) {
    // SAFETY: no preconditions.
    unsafe { sys::MTS_SetMapStartKey(key_arg(key)) }
  }

  /// The key whose frequency the tuning is defined from (`None`: not given).
  pub fn set_ref_key(&mut self, key: Option<u8>) {
    // SAFETY: no preconditions.
    unsafe { sys::MTS_SetRefKey(key_arg(key)) }
  }

  /// Sets whether clients should play nothing for the note, on `channel` or (`None`) every
  /// channel.
  ///
  /// ```no_run
  /// # // Not run: it would take over the MTS-ESP session of whoever runs the doc tests.
  /// # fn main() -> Result<(), mts_esp_master::RegisterError> {
  /// let mut master = mts_esp_master::Master::register()?;
  /// // A 7-note scale on the white keys: filter the black ones.
  /// for note in (0..128).filter(|n| [1, 3, 6, 8, 10].contains(&(n % 12))) {
  ///   master.set_note_filtered(note, None, true);
  /// }
  /// # Ok(())
  /// # }
  /// ```
  pub fn set_note_filtered(&mut self, note: u8, channel: Option<u8>, filtered: bool) {
    // SAFETY: no preconditions.
    unsafe { sys::MTS_FilterNote(filtered, note_arg(note), channel_arg(channel)) }
  }

  /// No note filtered any more (the multi-channel filters stay).
  pub fn clear_note_filter(&mut self) {
    // SAFETY: no preconditions.
    unsafe { sys::MTS_ClearNoteFilter() }
  }

  /// Whether `channel` (0..=15) takes part in the multi-channel tuning (keyboards with more than
  /// 128 keys). Only clients that pass channels use it; keep the general tuning set too.
  ///
  /// ```no_run
  /// # // Not run: it would take over the MTS-ESP session of whoever runs the doc tests.
  /// # fn main() -> Result<(), Box<dyn std::error::Error>> {
  /// # let general = [440.0; 128];
  /// # let keys = [440.0; 256];
  /// let mut master = mts_esp_master::Master::register()?;
  /// // 256 keys over channels 0 and 1, plus a general tuning for clients without channels.
  /// master.set_note_tunings(&general);
  /// for (channel, hz) in keys.chunks_exact(128).enumerate() {
  ///   master.set_multi_channel(channel as u8, true);
  ///   master.set_channel_note_tunings(channel as u8, hz.try_into()?);
  /// }
  /// # Ok(())
  /// # }
  /// ```
  pub fn set_multi_channel(&mut self, channel: u8, on: bool) {
    if let Some(c) = multi_channel_arg(channel) {
      // SAFETY: `c` is a valid channel.
      unsafe { sys::MTS_SetMultiChannel(on, c) }
    }
  }

  /// Every note's frequency in Hz on `channel` (0..=15), by note number.
  pub fn set_channel_note_tunings(&mut self, channel: u8, hz: &[f64; 128]) {
    if let Some(c) = multi_channel_arg(channel) {
      // SAFETY: `hz` holds the 128 values the call reads, `c` is a valid channel.
      unsafe { sys::MTS_SetMultiChannelNoteTunings(hz.as_ptr(), c) }
    }
  }

  /// One note's frequency in Hz on `channel` (0..=15).
  pub fn set_channel_note_tuning(&mut self, channel: u8, note: u8, hz: f64) {
    if let Some(c) = multi_channel_arg(channel) {
      // SAFETY: `c` is a valid channel.
      unsafe { sys::MTS_SetMultiChannelNoteTuning(hz, note_arg(note), c) }
    }
  }

  /// Sets whether clients should play nothing for the note on `channel` (0..=15), in the
  /// multi-channel tuning.
  pub fn set_channel_note_filtered(&mut self, channel: u8, note: u8, filtered: bool) {
    if let Some(c) = multi_channel_arg(channel) {
      // SAFETY: `c` is a valid channel.
      unsafe { sys::MTS_FilterNoteMultiChannel(filtered, note_arg(note), c) }
    }
  }

  /// No note filtered on `channel` (0..=15) in the multi-channel tuning any more.
  pub fn clear_channel_note_filter(&mut self, channel: u8) {
    if let Some(c) = multi_channel_arg(channel) {
      // SAFETY: `c` is a valid channel.
      unsafe { sys::MTS_ClearNoteFilterMultiChannel(c) }
    }
  }
}

impl Drop for Master {
  fn drop(&mut self) {
    // SAFETY: we registered, and deregister once.
    unsafe { sys::MTS_DeregisterMaster() };
    REGISTERED.store(false, Ordering::Release);
  }
}

impl fmt::Debug for Master {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_struct("Master")
      .field("num_clients", &self.num_clients())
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

fn multi_channel_arg(channel: u8) -> Option<core::ffi::c_schar> {
  (channel < 16).then_some(channel as _)
}

fn key_arg(key: Option<u8>) -> core::ffi::c_schar {
  match key {
    Some(k) if k < 128 => k as _,
    _ => -1,
  }
}

/// `name` into `buf` as a C string: cut at a NUL, and to fit (at a character boundary).
/// Returns the length before the terminating NUL.
fn c_name(name: &str, buf: &mut [u8; SCALE_NAME_CAPACITY + 1]) -> usize {
  let name = name.split('\0').next().unwrap_or("");
  let mut len = name.len().min(SCALE_NAME_CAPACITY);
  while !name.is_char_boundary(len) {
    len -= 1;
  }
  buf[..len].copy_from_slice(&name.as_bytes()[..len]);
  buf[len] = 0;
  len
}

#[cfg(test)]
mod tests {
  use super::*;

  fn assert_send_sync<T: Send + Sync>() {}

  #[test]
  fn is_send_and_sync() {
    assert_send_sync::<Master>();
  }

  #[test]
  fn arguments() {
    assert_eq!(note_arg(200), 72);
    assert_eq!(channel_arg(None), -1);
    assert_eq!(channel_arg(Some(16)), -1);
    assert_eq!(key_arg(None), -1);
    assert_eq!(key_arg(Some(127)), 127);
    assert_eq!(key_arg(Some(128)), -1);
    assert_eq!(multi_channel_arg(15), Some(15));
    assert_eq!(multi_channel_arg(16), None);
  }

  #[test]
  fn scale_names_become_c_strings() {
    let mut buf = [0xFF; SCALE_NAME_CAPACITY + 1];
    assert_eq!(c_name("31-EDO", &mut buf), 6);
    assert_eq!(&buf[..7], b"31-EDO\0");
    assert_eq!(c_name("a\0b", &mut buf), 1);
    assert_eq!(&buf[..2], b"a\0");
    // Cut to fit, not inside a character
    let long = "é".repeat(200);
    let len = c_name(&long, &mut buf);
    assert_eq!(len, SCALE_NAME_CAPACITY - 1);
    assert!(core::str::from_utf8(&buf[..len]).is_ok());
    assert_eq!(buf[len], 0);
  }

  #[test]
  fn only_taken_with_ipc_may_reinitialize() {
    assert!(RegisterError::Taken { ipc: true }.can_reinitialize());
    assert!(!RegisterError::Taken { ipc: false }.can_reinitialize());
    assert!(!RegisterError::AlreadyRegistered.can_reinitialize());
    assert!(RegisterError::Taken { ipc: false }.reinitialize().is_none());
    assert!(RegisterError::AlreadyRegistered.reinitialize().is_none());
  }

  /// Registers a master in the session (with a real libMTS and IPC, every process's), so not run
  /// by default: `cargo test -p mts-esp-master -- --ignored`, with no host running.
  #[test]
  #[ignore = "registers a master, taking over the MTS-ESP session"]
  fn one_master_per_binary() {
    let mut master = Master::register().expect("no other master connected");
    assert!(!can_register());
    assert_eq!(Master::register().err(), Some(RegisterError::AlreadyRegistered));
    master.set_scale_name("Test");
    master.set_note_tuning(69, 432.0);
    master.set_map_size(Some(12));
    master.set_note_filtered(61, None, true);
    master.clear_note_filter();
    master.set_multi_channel(3, true);
    master.set_multi_channel(3, false);
    drop(master);
    assert!(can_register());
    drop(Master::register().expect("registers again"));
  }
}
