# mts-esp

Rust bindings to ODDSound's [MTS-ESP](https://github.com/ODDSound/MTS-ESP) microtuning
library, for MELOD's Plugins.

| Crate | Wraps | For |
|---|---|---|
| `mts-esp-client` | `mts-esp-client-sys`, safely | synths: `Client` (use this one) |
| `mts-esp-master` | `mts-esp-master-sys`, safely | tuning sources: `Master` (use this one) |
| `mts-esp-client-sys` | `MTS-ESP/Client/libMTSClient.{h,cpp}` | plugins that follow the session's tuning |
| `mts-esp-master-sys` | `MTS-ESP/Master/libMTSMaster.{h,cpp}` | a plugin that sets the session's tuning |

`mts-esp-client` is the client's safe layer: one `mts_esp_client::Client` per plugin instance,
notes as `u8`, channels as `Option<u8>` (`None` = unknown), `Send + Sync`, real-time safe apart
from creating/dropping a client and `scale_name()`.

`mts-esp-master` is the master's: `mts_esp_master::Master::register()` registers the session's one master, or returns why not (`RegisterError`): another master is
connected, or this process already has one. Only an error that `can_reinitialize()` (another
master with IPC in use, perhaps left by a crashed host) offers `reinitialize()`, upstream's rule
in the type. The `Master` sets tunings, filters, the scale name and mapping, multi-channel
tables included, real-time safe; it deregisters on drop. Its registering test is ignored by
default, as it takes over the session: `cargo test -p mts-esp-master -- --ignored` with no
host running.

Each `-sys` crate compiles its `.cpp` with `cc` into a static library. That code loads the user's
installed `libMTS` (`LIBMTS.dll` in `Common Files\MTS-ESP`, `libMTS.dylib`, `libMTS.so`) at
run time, so nothing needs to be installed to build, and without it the client returns 12-TET
tuning (or tuning from MTS SysEx) and the master does nothing. The headers document how to
use the API.

## Layout

- `MTS-ESP/` is the upstream repository as a git submodule: clone with
  `git clone --recurse-submodules`, or run `git submodule update --init`.
- `*/src/bindings.rs` are generated and committed, so building needs no libclang. After
  updating the submodule, run `./generate-bindings.sh` (needs `cargo install bindgen-cli`)
  and review the diff.

## Platform notes

- **windows-gnu** links libstdc++ statically, so plugins don't need `libstdc++-6.dll`.
- **Linux** links `libdl` for `dlopen` (part of libc since glibc 2.34).

## License

These crates are under the BSD Zero Clause License (`LICENSE`). MTS-ESP is © ODDSound Ltd
under a permissive license that needs no notice (`MTS-ESP/LICENSE`); list it in a plugin's
third-party licenses anyway, as it is compiled in.
