## Unreleased - generated embedded registry

- `lib/build_tool/source_registry_data.lua` is now generated, not hand-edited.
  `tools/generate_source_registry_data.py` (and `sync-boundary`, which owns the
  file) renders it from the checked registry fixture with
  `render_lua_registry` in `code/scripts/build_tool_boundary_sync.py`. The
  rendering reproduces the previously committed file byte for byte. A hand edit
  had once pasted a new registry entry inside its neighbour, under a correct
  digest; `sync-boundary --check` now catches that and `sync-boundary` repairs it.

