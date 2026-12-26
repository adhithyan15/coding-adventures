# vite-plugin-lattice

Vite plugin that transpiles [Lattice](../../specs/17-lattice-transpiler.md) CSS superset files (`.lattice`) to plain CSS at build time.

## Features

- **Transform**: `.lattice` → CSS via the Lattice transpiler
- **HMR**: Instant style updates during development
- **Style injection**: in dev and in production, the compiled CSS lives in a
  JavaScript module that appends a `<style>` element; no `.css` file is emitted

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

## Options

```typescript
latticePlugin({
  minified: false,  // Emit minified CSS (default: false)
  indent: "  ",     // Indentation string (default: 2 spaces)
});
```

## Checking a built app

`check-dist-cli.mjs` fails if the Lattice compiler reached an app's bundle. Run
it from the app directory after `vite build`; the app `BUILD` files do:

```bash
node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist
```

The list of Lattice-only markers it looks for is in `check-dist.mjs`. The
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
