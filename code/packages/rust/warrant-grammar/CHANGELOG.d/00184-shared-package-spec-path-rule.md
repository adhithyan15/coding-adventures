# Share the package spec path rule (#22593)

## Added

- `binding::package_spec_paths` and `binding::is_package_spec_path`: the two Warrant documents a
  package may name. `EvidenceBindingFile::validate_paths` uses them (no behaviour change), and the
  assurance reporter uses the same function instead of its own looser copy.
