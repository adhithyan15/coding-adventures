# text-native-cairo

TXT03e's first Linux native-text stage for Venture. It resolves the requested
family through Cairo, measures using Cairo font extents, and returns the actual
Cairo glyph IDs and positions for printable ASCII in left-to-right runs. The
paired `paint-vm-cairo` backend selects the same family, weight, and slant when
it draws those IDs.

This stage intentionally rejects non-ASCII, RTL and vertical runs, unsupported
script/feature overrides, and non-normal stretch. It is not a Unicode shaper,
does not perform kerning or ligature shaping, and does not promise the same
physical system font on different Linux installations. The requested family
and style are carried in the `cairo:` paint binding so measurement, shaping,
and painting use one font-selection recipe. Fontconfig supplies the actual
physical face and remains platform-dependent. Cairo and Fontconfig may consult
host font files and configuration outside the package; this package's
capability manifest records its direct Cairo FFI, not that transitive host
filesystem access, and the lookup is not confined or attested to one file.

Linux builds need Cairo development files (`libcairo2-dev` on Debian-family
systems) as well as the Cairo, FreeType, and Fontconfig runtime libraries.
Fonts are resolved by Cairo/Fontconfig at runtime; the backend does not open
font files itself.

The crate exposes its backend API only on Linux. On other targets, use the
platform-neutral `text-native` facade for the target-specific implementation.
The Windows build front checks Linux/Windows dependency selection and package
compilation only; it does not run or qualify the Cairo backend.

Run from this package directory:

```sh
cargo test --locked
```

See [TXT03e](../../../specs/TXT03e-cairo-ascii-baseline.md) for the shaping
contract and exact limits.
