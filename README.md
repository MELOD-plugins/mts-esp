# mts-esp

Rust bindings to ODDSound's [MTS-ESP](https://github.com/ODDSound/MTS-ESP), the microtuning
system that lets one plugin (the master) set the tuning of every other plugin (the clients) in
a session.

## Crates

| Crate | Use it for |
|---|---|
| `mts-esp-client` | A synth that follows the session's tuning |
| `mts-esp-master` | A plugin that sets the session's tuning |
| `mts-esp-client-sys` | The raw, unsafe client API |
| `mts-esp-master-sys` | The raw, unsafe master API |

Most plugins only need one of the two safe crates.

## Usage

### Client

Create one `Client` per plugin instance, and ask it for each note's pitch:

```rust
let mut client = mts_esp_client::Client::new();
if !client.should_filter_note(69, Some(0)) {
  let hz = client.note_to_frequency(69, Some(0));
}
```

Without a master, the client plays 12-TET, or the tuning from any MTS SysEx you pass to
`parse_midi`.

### Master

Only one master can be registered in a session. `Master::register` tells you why when it
can't:

```rust
match mts_esp_master::Master::register() {
  Ok(master) => self.master = Some(master),
  Err(e) if e.can_reinitialize() => { /* offer to take over from a crashed master */ }
  Err(e) => { /* tell the user: {e} */ }
}
// Later, whenever the tuning changes:
if let Some(master) = &mut self.master {
  master.set_note_tunings(&frequencies);
}
```

Keep the master as long as the plugin instance is the session's master: it deregisters when
dropped.

### Threads

Both safe types are `Send` and `Sync`. Create and drop them off the audio thread; the other
calls are real-time safe, except `Client::scale_name`, which allocates. See each crate's
documentation for the details.

## How it works

Each `-sys` crate compiles ODDSound's C++ source into the plugin. At run time, that code loads
the `libMTS` library the user installed with MTS-ESP. Nothing needs to be installed to build,
and if the user doesn't have `libMTS`, clients simply use 12-TET and the master does nothing.

## Platforms

- **Windows**: tested, with both the MSVC and GNU toolchains. The windows-gnu targets link the
  C++ runtime statically, so plugins don't need any extra DLLs.
- **Linux**: tested.
- **macOS**: should work, but is untested.

## Updating upstream

The C++ sources each `-sys` crate builds from live in its `upstream/` directory, along with the
upstream commit in `VERSION`. The bindings in `src/bindings.rs` are generated from them and
committed, so building needs no extra tools.

`MTS-ESP/` is the upstream repository as a git submodule, used only for updating. To update:

1. `git submodule update --init --remote MTS-ESP`, or check out a tag inside it.
2. `./sync-upstream.sh` (needs `cargo install bindgen-cli` and libclang).
3. Review the diff.

## Testing

`cargo test --workspace` runs everything that is safe to run anywhere. The test that registers
a master is ignored by default, as it takes over the MTS-ESP session; run it with no host open:
`cargo test -p mts-esp-master -- --ignored`.

## Contributing

These crates aren't meant to grow: apart from following upstream updates, they won't get new
features, so there is little to contribute. Fixes to existing behavior are welcome.

All contributions must be licensed under the BSD Zero Clause License, like the rest of the crates.

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/).
Run `git config core.hooksPath .githooks` once after cloning, so a hook checks them.

## License

BSD Zero Clause License; see `LICENSE`.
