# image-oracle-process

IC19: reference decoders run as programs. Part of the Toy Gallery dogfood app for Venture's image
codecs.

`OracleReference` turns `djpeg`, `giftext`, `giftopnm` and `pngtopam` into a
`ReferenceDecoder`. It never starts a process: it describes what to run and an
injected `ProcessRunner` does it. Programs and arguments are a closed set of
constants; the image goes in on standard input.

`gif2rgb` is deliberately not used. It composites every frame, ignores
transparency and applies the last colour table to the whole screen.

A damaged-looking exit status is believed only if the same program, with the
same arguments, still reads a known-good file; otherwise the reference is
unavailable.

A `djpeg` picture written with warnings (exit 2) is returned as
`Reference::DamagedImage`.

One named workaround, `giftext-empty-comment`, gives `giftext` alone a GIF
without its empty comment extensions, which giflib 5.2.2 misreads (IC19 4.3).
A second, `png-sbit`, gives `pngtopam` alone a PNG without its `sBIT` chunk,
which would make it rescale the samples and warn.

Anything a successful tool writes to standard error makes the case
inconclusive, with one exception, for `pngtopam` only and only as the whole
output: `libpng warning: iCCP: known incorrect sRGB profile`.

## Usage

```rust,ignore
let reference = OracleReference::new(runner, ToolLimits::default());
let report = check_corpus(&manifest, &store, &codecs, &reference, &known, limits);
```

## Contracts

- Warrant: [`code/specs/image-oracle-process.warrant`](../../../specs/image-oracle-process.warrant) (parsed and
  type-checked; no evidence bindings).
- CWE declaration: [`code/specs/image-oracle-process.hardening.json`](../../../specs/image-oracle-process.hardening.json);
  each discharged row has a `cwe_<id>_` test in `tests/`.
- Specification: [IC19](../../../specs/IC19-toy-gallery-dogfood.md).
