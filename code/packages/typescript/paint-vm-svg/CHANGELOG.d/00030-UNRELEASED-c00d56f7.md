## Unreleased

### Changed

- `renderToSvgString(scene, accessibility?)` and `assembleSvg(scene, ctx,
  accessibility?)` can emit XML-escaped native `<title>` and `<desc>` elements
  for standalone SVG accessibility. Empty or omitted metadata emits neither.

- Emit `viewBox="0 0 W H"` and explicit `preserveAspectRatio="xMidYMid meet"`
  alongside intrinsic scene dimensions, allowing consumer CSS to scale the
  complete scene without cropping coordinates. Both assembly entry points share
  this behavior. Negative dimensions now throw `RangeError`; zero dimensions
  remain valid empty viewports. Document mobile readability responsibilities and
  the native glyph-ID interoperability limitation separately from scaling.

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=90`).
- Added `BUILD_windows` aligned with `BUILD`.

- Emit optional exact `PaintClip.path` commands as SVG `<clipPath><path>`
  geometry while preserving rectangular clips as the default.

