### Fixed — `--package-search-path` keeps Windows drive paths whole (#16931)

- The list was split on `:` on every OS, so `C:\repo\code\packages` became
  `C` and `\repo\code\packages`. MosaicBook passes absolute package
  directories this way, and the repo's build scripts pass `:`-joined lists,
  which Git Bash turns into `;` lists for a native Windows program.
- `split_package_search_path` keeps Unix exactly as it was: `:` separates.
- On Windows, `;` and `:` both separate, except a `:` right after a lone
  letter at the start of an entry, which is the drive's.
- Empty entries are kept, as `split(':')` kept them, so Unix is
  byte-identical to before.
- The flag's description in `mosaic-compile.json` says so, and a unit test
  pins both platforms.


