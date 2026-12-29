## Unreleased: a refused call leaks nothing

### Security

- A refused call no longer leaks the copies it had made of the caller's
  Strings and Arrays: bodies return why they stop, and `net.rs` raises after
  everything is dropped. It is the only place the extension raises.
- `classify_devices`, `pico_uf2_mounts` and `bluetooth_endpoint_candidates`
  refuse what is no Array, instead of reading it as one (a crash).
