# Licensing

This repository holds two kinds of work: code, and content written to be read.
They are licensed differently. **When a file or directory carries its own
licence notice, that notice wins over this summary.**

| What | Licence | Where it is recorded |
|---|---|---|
| All code: packages, programs, scripts, build files, tests, specs and package READMEs | **MIT** | [`LICENSE`](LICENSE), and each package manifest |
| Books, lessons and their authored prose (`code/learning/`) | **CC BY-SA 4.0** | [`code/learning/human-languages/_assets/LICENSE.md`](code/learning/human-languages/_assets/LICENSE.md) |
| Figures and diagrams generated from that authored data | **CC BY-SA 4.0** (with the book) | same file |
| Model-generated illustrations | **CC0-1.0**, no rights asserted | same file, plus each asset's provenance sidecar |
| Blog posts and site prose (`code/sites/*/data/`) | **CC BY-SA 4.0** | this file |
| Generated test images (`code/datasets/test-images/`) | **CC0-1.0** | [`code/datasets/test-images/LICENSE`](code/datasets/test-images/LICENSE) |
| Third-party data and fixtures (dictionary extracts, the CommonMark spec, Unicode data and similar) | **The upstream licence**, unchanged | the provenance record next to each source |

## Code: MIT

Every package is meant to be publishable on its own, so every package manifest
declares MIT. A few manifests declare a compatible combination instead:

- `MIT OR Apache-2.0`: three Rust crates, following the Rust ecosystem
  convention. MIT is one of the two options.
- `MIT AND Unicode-3.0`: packages that ship Unicode Character Database tables.
  The code is MIT; the bundled Unicode data stays under the Unicode licence.

## Content: Creative Commons Attribution-ShareAlike

Books, lessons, blog posts and site prose are released under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). You may share
and adapt them, including commercially, if you credit the source and release
your adaptation under the same licence.

## Third-party material

Third-party material keeps its own licence. Material whose licence does not
clearly permit redistribution is not committed. See
`code/specs/data/BENCHMARK-CONTENT-POLICY.md` for the rule on benchmark item
text.

This file records the owner's licensing decision of 2026-12-01. It is not legal
advice.
