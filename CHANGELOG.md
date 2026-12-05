# Changelog

Each crate release is tagged `<crate>-v<version>` (e.g. `mts-esp-client-v0.1.0`). Crates
released together get their tags on the same commit.

## 0.1.0 (unreleased)

First release.

- `mts-esp-client-sys` and `mts-esp-master-sys`: raw bindings to ODDSound's MTS-ESP client and
  master, built from upstream `libMTS-v1.03-8-gf214739`.
- `mts-esp-client`: safe `Client` for synths that follow the session's tuning, including
  MTS SysEx parsing without a master.
- `mts-esp-master`: safe `Master` for a plugin that sets the session's tuning, with
  `RegisterError` explaining why registering failed and offering reinitialization.
