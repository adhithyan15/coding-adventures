# vite-plugin-lattice

Vite plugin that transpiles [Lattice](../../specs/17-lattice-transpiler.md) CSS superset files (`.lattice`) to plain CSS at build time.

## Features

- **Transform**: `.lattice` → CSS via the Lattice transpiler
- **HMR**: Instant style updates during development
- **Real stylesheets**: `vite build` writes `.css` files and links them from
  `index.html`, which satisfies `style-src 'self'`

## Usage

```typescript
// vite.config.ts
import { latticePlugin } from "@coding-adventures/vite-plugin-lattice";

export default defineConfig({
  plugins: [latticePlugin()],
});
```

Then import `.lattice` files in your source:

```typescript
import "./styles/app.lattice";
```

## How the CSS reaches the page

| Command | What a `.lattice` import becomes |
| --- | --- |
| `vite build` | an empty module, plus `dist/assets/<name>-<hash>.css` linked from `index.html` |
| `vite` (dev), vitest | a module that appends a `<style>` element, so edits swap in without a reload; its default export is the CSS |

In a build:

- The file holds the compiler's output exactly. It is not passed through Vite's
  CSS pipeline, so it is not minified there (use `minified: true`), and relative
  `url()` and `@import` targets are not rewritten. They resolve against the
  asset directory. Use same-origin absolute URLs.
- The links go at the end of `<head>`, after Vite's own stylesheets, one per
  `.lattice` file in import order. A stylesheet imported only by a lazily loaded
  chunk is linked up front too.
- `style-src 'self'` is all the emitted file settles. A remote `@import` or
  `url()` (for example a web font service), or a `data:` font, needs its own
  policy entry. The plugin warns about remote and relative targets, not about
  `data:` ones.
- A stylesheet's file name may only use `A-Z a-z 0-9 . _ -`; the build fails
  otherwise. It also fails if one emitted name would hold two different
  stylesheets.
- There is no default export, so `import css from "./a.lattice"` fails the build.
  Declare the module as `declare module "*.lattice" {}`.
- Without an HTML entry (library or SSR builds) the files are emitted but
  nothing links them.

## Options

```typescript
latticePlugin({
  minified: false,  // Emit minified CSS (default: false)
  indent: "  ",     // Indentation string (default: 2 spaces)
});
```

## Checking a built app

`check-dist-cli.mjs` fails if the Lattice compiler reached an app's bundle, if
a built page has an inline `<style>`, or if the dev-mode style injector was
shipped. Run it from the app directory after `vite build`; the app `BUILD` files
do:

```bash
node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist
```

For injected styles it looks only for this plugin's own marker
(`data-lattice`). A hand-written injector that creates a `<style>` some other
way passes; only a Content-Security-Policy in a browser would catch that.

The list of markers it looks for is in `check-dist.mjs`. The
directory argument is required and must be below the working directory, with no
`..` or symlink. The CLI is a
hand-written filesystem bridge, to be generated from capability contracts.

## Dependencies

- @coding-adventures/lattice-transpiler (browser-compatible transpiler)

## Development

```bash
npm install
npm test
```
