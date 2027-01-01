/**
 * Public entry point for `@coding-adventures/note-index-composition`.
 * Returns only contract-safe types (`VER37` R8: never exports an implementation value).
 */

export {
  NOTE_INDEX_COMPOSITION_CAPABILITIES_MANIFEST,
  REQUIRED_FILESYSTEM_CWES,
  REQUIRED_FILESYSTEM_PROOFS,
  type ComposeOptions,
  type SeedNote,
  composeAndBuildNoteIndex,
  verifyImplementationCertificate,
} from "./wiring.js";
