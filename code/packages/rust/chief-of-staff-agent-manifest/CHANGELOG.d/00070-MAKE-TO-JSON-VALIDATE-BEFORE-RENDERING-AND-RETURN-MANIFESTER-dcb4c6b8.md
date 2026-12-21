- Make `to_json` validate before rendering and return `ManifestError`. It
  emitted `allowed_tools` only at v3 and otherwise dropped the field silently,
  so a manifest whose `version` disagreed with its tool list rendered to a
  signed artifact authorizing something other than what its author declared,
  with no error raised anywhere.
