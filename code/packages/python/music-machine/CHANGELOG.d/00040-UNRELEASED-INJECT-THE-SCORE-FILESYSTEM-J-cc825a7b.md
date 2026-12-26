## [Unreleased] - Inject the score filesystem, JSON decoder and module loader

- `parse_score_file` and `parse_portable_score_file` take a keyword-only `fs` port (`ScoreFileSystem`; `HostScoreFileSystem` is the default).
- `PortableScore.from_json` takes `decode` (default `json.loads`).
- The `play_*` functions take `load_module` (default `importlib.import_module`), used only when no sink is given.
- Tests inject fakes and no longer patch `os`, `json`, `sys.modules` or module functions (CI-S16, #22857).

