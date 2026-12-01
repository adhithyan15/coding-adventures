// check-dist-relocatable.mjs
//
// GitHub Pages serves this app from a subdirectory
// (https://<owner>.github.io/coding-adventures/unix-history/), so a build whose
// HTML or CSS names assets with a root-absolute URL ("/assets/x.js") loads
// from the wrong place and the page renders blank. Vite's `base: "./"` makes
// every asset URL relative; this script proves the BUILT artifact kept that
// promise, so a future config change cannot silently break the deployment.
//
// Usage: node scripts/check-dist-relocatable.mjs [dist-dir]
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

const dist = resolve(process.argv[2] ?? "dist");
const problems = [];

function walk(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? walk(join(dir, e.name)) : [join(dir, e.name)],
  );
}

function check(file, url, tag = "") {
  if (url.startsWith("data:") || url.startsWith("#")) return;
  // An <a href="https://..."> is a hyperlink to somewhere else, not an asset.
  if (tag === "a" && /^https?:\/\//i.test(url)) return;
  if (url.startsWith("/") || /^[a-z][a-z0-9+.-]*:/i.test(url)) {
    problems.push(`${file}: non-relative URL "${url}"`);
    return;
  }
  const target = resolve(dirname(file), url.split(/[?#]/)[0]);
  if (!existsSync(target)) problems.push(`${file}: "${url}" does not exist in dist`);
}

if (!existsSync(join(dist, "index.html"))) {
  console.error(`no index.html in ${dist}`);
  process.exit(1);
}

for (const file of walk(dist)) {
  if (file.endsWith(".html")) {
    const html = readFileSync(file, "utf8");
    for (const tag of html.matchAll(/<([a-z][a-z0-9-]*)\b[^>]*>/gi)) {
      for (const m of tag[0].matchAll(/\b(?:src|href)\s*=\s*["']([^"']+)["']/gi)) {
        check(file, m[1], tag[1].toLowerCase());
      }
    }
  } else if (file.endsWith(".css")) {
    const css = readFileSync(file, "utf8");
    for (const m of css.matchAll(/url\(\s*["']?([^"')]+)["']?\s*\)/gi)) check(file, m[1]);
  }
}

if (problems.length > 0) {
  console.error("dist is not relocatable:\n" + problems.map((p) => "  " + p).join("\n"));
  process.exit(1);
}
console.log(`dist is relocatable: ${dist}`);
