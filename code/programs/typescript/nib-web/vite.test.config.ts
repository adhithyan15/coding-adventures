import { fileURLToPath, URL } from "node:url";
import { defineConfig, mergeConfig } from "vite";
import app from "./vite.config.ts";

/*
 * The tests are built by the same tool and aliases as the app, then run by
 * `node --test` on dom-env. Bundling is needed because workspace sources
 * import types without saying `type`, which Node's own type stripping refuses.
 * React, Testing Library and the harness stay outside the bundle, so the DOM
 * preload and the tests share one instance of each.
 */
export default mergeConfig(
  app,
  defineConfig({
    build: {
      ssr: true,
      outDir: "dist-test",
      sourcemap: true,
      minify: false,
      rollupOptions: { input: { suite: fileURLToPath(new URL("./src/App.test.tsx", import.meta.url)) } },
    },
    ssr: { noExternal: [/^@coding-adventures\/(?!test-bootstrap|dom-env)/] },
  }),
);
