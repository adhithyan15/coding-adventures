/** Resolve the expected member of a VER31f artifact without reading the disk. */

import { posix } from "node:path";

const root = "/package/";
const runtimeFile = /\.(?:js|mjs|json)$/u;
const declarationFile = /\.d\.(?:ts|mts)$/u;
const unsafeCharacter = /[%?#\\:\u0000-\u001f\u007f-\u009f]/u;

function canonicalMember(name) {
  return !unsafeCharacter.test(name) && name.split("/").every((segment) =>
    segment.length > 0 &&
    !segment.endsWith(".") &&
    segment.trim() === segment &&
    segment.normalize("NFC").toUpperCase() !== "NODE_MODULES"
  );
}

/**
 * Compute the archive-side expectation for one decoded specifier. The protected
 * caller supplies exact-case paths relative to package/ from the admitted
 * regular-file view, and a pinned set of node: names. The separate Node and
 * TypeScript resolvers must still confirm this expectation.
 *
 * For TypeScript module resolution, the built declaration may be the only
 * shipped file. A triple-slash path names a file directly, without substitution.
 */
export function expectedNpmModuleTarget({
  regularFiles, builtins, source, specifier, resolution,
}) {
  if (!canonicalMember(source) || !regularFiles.has(source)) {
    throw new Error("F8e: module source is not an admitted regular member");
  }
  if (resolution !== "runtime" && resolution !== "declaration" && resolution !== "reference-path") {
    throw new Error("F8e: unsupported resolution mode");
  }
  if (specifier.startsWith("node:")) {
    if (resolution === "reference-path" || !builtins.has(specifier)) {
      throw new Error("F8e: builtin is outside the pinned profile");
    }
    return { kind: "builtin", specifier };
  }
  if (
    (!specifier.startsWith("./") && !specifier.startsWith("../")) ||
    unsafeCharacter.test(specifier)
  ) {
    throw new Error("F8e: expected a canonical relative specifier");
  }

  const directory = posix.dirname(root + source);
  const resolved = posix.resolve(directory, specifier);
  if (!resolved.startsWith(root)) {
    throw new Error("F8e: relative specifier escapes the package");
  }
  const relative = posix.relative(directory, resolved);
  const canonical = relative.startsWith("../") ? relative : "./" + relative;
  const member = resolved.slice(root.length);
  if (specifier !== canonical || !canonicalMember(member)) {
    throw new Error("F8e: relative specifier has a noncanonical spelling");
  }
  if (!runtimeFile.test(member) && !(resolution !== "runtime" && declarationFile.test(member))) {
    throw new Error("F8e: unsupported module target extension");
  }

  if (resolution === "declaration") {
    const declaration = member.replace(/\.js$/u, ".d.ts").replace(/\.mjs$/u, ".d.mts");
    if (regularFiles.has(declaration)) return { kind: "member", member: declaration };
  }
  if (!regularFiles.has(member)) {
    throw new Error("F8e: target is missing from the exact-case regular-file view");
  }
  return { kind: "member", member };
}
