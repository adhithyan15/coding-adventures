/**
 * Intentionally empty.  The command line moved to
 * `typescript/test-bootstrap-cli` (VER38 section 9.4).
 *
 * The file stays, for now, because the Kiln pilot's `dep:test-bootstrap` action
 * names every file this library's build writes, and its shadow job builds the
 * library from the base commit while reading lz77's declarations from the head.
 * One pull request therefore cannot remove a source file here and its outputs
 * there.  Delete it when that job can follow such a change.
 */
export {};
