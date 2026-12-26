## Unreleased — strict UTF-8 and property tests

### Fixed

- `nodeDocShardFiles.readText` decodes strictly. `readFileSync(path, "utf8")`
  turned every invalid byte into U+FFFD, so a document or shard holding a
  stray Windows-1252 byte was sharded or rendered with that byte changed, and
  `--check` passed on the changed text. A file that is not valid UTF-8 is now
  refused with a message naming it. A leading byte order mark is still kept.
  The first run found two such shards in `mosaic-emit-xaml`'s changelog
  (byte 0x97, the Windows-1252 em dash); they are repaired in the same change.

### Changed

- `tsconfig.json` names each source file under `"files"` instead of the
  `src/**/*` glob, so `check_source_list.py` passes: a build's inputs are
  written down, not discovered.

### Added

- `tests/properties.test.ts` and `tests/generators.ts` (REPO01 1b): seeded
  property and fuzz tests. Each failure names its seed.
  - 20,000 hostile and arbitrary headings always give a safe file name: no path
    separator, `..`, NUL, reserved character, Windows device stem, trailing
    dot or space, or non-ASCII, and at most 78 bytes.
  - 10,000 generated documents across every split shape and both orders
    round-trip byte for byte, with one entry per shard and no
    case-insensitive name collisions. The documents include fences, indented
    code, front matter, CRLF and mixed endings, BOM, trailing whitespace,
    combining marks, right-to-left text, wide characters and empty sections.
  - 15,000 arbitrary strings never crash the splitter. The only refusal is a
    document with no entries.
  - Generated documents go through the real file port and stay in its granted
    scope.
  - Negative controls cover the name check and invalid UTF-8.
