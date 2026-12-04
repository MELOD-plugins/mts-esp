# mts-esp

Raw, unsafe Rust bindings to ODDSound's [MTS-ESP](https://github.com/ODDSound/MTS-ESP)
microtuning library, for MELOD's Plugins.

| Crate | Wraps | For |
|---|---|---|
| `mts-esp-client-sys` | `MTS-ESP/Client/libMTSClient.{h,cpp}` | plugins that follow the session's tuning |
| `mts-esp-master-sys` | `MTS-ESP/Master/libMTSMaster.{h,cpp}` | a plugin that sets the session's tuning |

Each crate compiles its `.cpp` with `cc` into a static library. That code loads the user's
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

MTS-ESP is © ODDSound Ltd under a permissive license that needs no notice
(`MTS-ESP/LICENSE`); list it in a plugin's third-party licenses anyway, as it is compiled in.
