/**
 * Public entry point for `@coding-adventures/filesystem-memory-implementation`.
 *
 * Exports ONLY the factory function (`VER37` D17) plus the sealed compositional
 * certificate string verified by `*-composition` packages (`VER39` §3).
 */

export { createMemoryFileSystemFactory } from "./memory_fs.js";
export {
  MEMORY_FILESYSTEM_CERTIFICATE,
  MEMORY_FILESYSTEM_EXPECTED_DIGESTS,
} from "./certificate.js";
