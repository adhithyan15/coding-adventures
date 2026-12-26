### Fixed — a TOML syntax error cannot forge lines of output

The TOML reader prints decoded keys in several messages, so a quoted key
holding `\n` wrote lines of its own into the error, and into the resolver's
error for a bad dependency. A `TomlSyntax` payload is now built from the
reader's reason and position: line, column, the reason (its newlines written
`; `) and the offending line, quoted and cut at 120 characters, with runs of
spaces collapsed. `Display` keeps no newlines for any variant.

`parse_path` now refuses anything but a regular file with
`ManifestError::NotARegularFile`, checked on the open handle. Known gap: a
named pipe with no writer still blocks in `open`.

A `backend` value echoed in a message has non-ASCII characters escaped, so a
look-alike of an accepted name is visible.
