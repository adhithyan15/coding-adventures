import { defineConfig } from "vite";

// The app is served from a subdirectory on GitHub Pages
// (/coding-adventures/unix-history/), so asset URLs must be relative.
// `npm run check:dist` verifies the built output stays relocatable.
export default defineConfig({
  base: "./",
});
