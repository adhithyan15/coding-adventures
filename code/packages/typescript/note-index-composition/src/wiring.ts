/**
 * Composition and `< 1 ms` compositional certificate cutoff boundary for
 * `@coding-adventures/note-index-composition` (`VER37` §2.3, §9.1 / `VER39` §3).
 *
 * Notice the strict separation of authority inside this composer:
 *   1. Before instantiating any implementation, `verifyImplementationCertificate`
 *      checks `MEMORY_FILESYSTEM_CERTIFICATE` (`warrant-cert v1`) against
 *      `NOTE_INDEX_COMPOSITION_CAPABILITIES_MANIFEST` and
 *      `NOTE_INDEX_CAPABILITIES_MANIFEST` in `< 1 ms`—verifying input SHA-256
 *      digests, `init_effects: none`, 95%+ coverage floors, all 5 required CWE
 *      closures, `drat-check`-verified `constraint-vm` UNSAT proofs, and exact
 *      consumer view delegation (`W3904`) without re-running implementation tests!
 *   2. Factory creation runs through `attenuateToSeedView` (`ops: create`),
 *      initial note seeding runs through `attenuateToWriteSeedView`
 *      (`ops: makeDir, writeFile` — no `removeFile` or `readFile`!), and the
 *      handle handed to `buildNoteIndex` is attenuated via `attenuateToReadView`
 *      (`ops: readDir, readFile` — `writeFile` does not exist!).
 */

import {
  type CompositionalCertificate,
  FILESYSTEM_CONTRACT_PORTS,
  type FileSystem,
  type FileSystemError,
  FileSystemErrorCode,
  type FileSystemFactory,
  type FileSystemWriteSeedView,
  type QuotaBytes,
  type RawLimits,
  type Result,
  type VerificationFailure,
  attenuateToReadView,
  attenuateToSeedView,
  attenuateToWriteSeedView,
  err,
  makeFileSystemError,
  parseCapabilitiesManifest,
  utf8ByteLength,
  utf8Encode,
  validateLimits,
  verifyCertificate,
} from "@coding-adventures/filesystem-contracts";
import {
  MEMORY_FILESYSTEM_CERTIFICATE,
  MEMORY_FILESYSTEM_EXPECTED_DIGESTS,
  createMemoryFileSystemFactory,
} from "@coding-adventures/filesystem-memory-implementation";
import {
  NOTE_INDEX_CAPABILITIES_MANIFEST,
  buildNoteIndex,
} from "@coding-adventures/note-index";

/** Canonical text of `note-index-composition/warrant.capabilities`. */
export const NOTE_INDEX_COMPOSITION_CAPABILITIES_MANIFEST = [
  "warrant note_index_composition v2 profile capabilities",
  "  package: typescript/note-index-composition",
  "  role: composition",
  "  host_grants: none",
  "  bind implementation typescript/filesystem-memory-implementation",
  "    implements: filesystem",
  "    issue: 23732",
  "    reason: In-memory storage backend for note-index composition and certificate verification",
  "  use contract filesystem",
  "    view FileSystemSeedView of port FileSystemFactory",
  "      ops: create",
  "    view FileSystemWriteSeedView of port FileSystem",
  "      ops: makeDir, writeFile",
  "    delegate view FileSystemReadView of port FileSystem to typescript/note-index",
  "      ops: readDir, readFile",
  "",
].join("\n");

/** Required CWE closures declared in `filesystem.warrant`. */
export const REQUIRED_FILESYSTEM_CWES: readonly string[] = Object.freeze([
  "CWE-22",
  "CWE-176",
  "CWE-209",
  "CWE-400",
  "CWE-1321",
]);

/** Required `drat-check`-verified `constraint-vm` proofs declared in `filesystem.warrant`. */
export const REQUIRED_FILESYSTEM_PROOFS: readonly string[] = Object.freeze([
  "qfbv_overwrite_quota_conservation",
  "qfbv_rollback_atomicity",
  "qfbool_error_code_exclusivity",
]);

/** Seed note entry `(fileName, markdownText)`. */
export interface SeedNote {
  readonly fileName: string;
  readonly markdown: string;
}

/** Optional overrides for testing composer wiring against doubles or tampered certificates (`VER37` R9). */
export interface ComposeOptions {
  readonly limits?: RawLimits;
  readonly certificateText?: string;
  readonly composerCapabilitiesText?: string;
  readonly consumerCapabilitiesText?: string;
  readonly injectedFactory?: FileSystemFactory;
  readonly wrapFileSystem?: (fs: FileSystem) => FileSystem;
}

const DEFAULT_COMPOSITION_LIMITS: RawLimits = Object.freeze({
  max_file_bytes: 16_384,
  max_total_bytes: 131_072,
  max_entries: 128,
});

/**
 * Perform the `< 1 ms` compositional certificate and capability-delegation check
 * (`VER39` §3.2) without executing any implementation tests or SMT solver steps.
 */
export function verifyImplementationCertificate(
  certificateText: string = MEMORY_FILESYSTEM_CERTIFICATE,
  composerCapabilitiesText: string = NOTE_INDEX_COMPOSITION_CAPABILITIES_MANIFEST,
  consumerCapabilitiesText: string = NOTE_INDEX_CAPABILITIES_MANIFEST,
): Result<CompositionalCertificate, VerificationFailure> {
  const ports = { filesystem: FILESYSTEM_CONTRACT_PORTS };
  const composerCap = parseCapabilitiesManifest(composerCapabilitiesText, ports);
  if (!composerCap.ok) return composerCap;
  const consumerCap = parseCapabilitiesManifest(consumerCapabilitiesText, ports);
  if (!consumerCap.ok) return consumerCap;

  return verifyCertificate(certificateText, {
    expectedContractId: "filesystem",
    expectedCertBodySha256: MEMORY_FILESYSTEM_EXPECTED_DIGESTS.certBodySha256,
    expectedDigests: MEMORY_FILESYSTEM_EXPECTED_DIGESTS,
    requiredCwes: REQUIRED_FILESYSTEM_CWES,
    requiredProofs: REQUIRED_FILESYSTEM_PROOFS,
    composerManifest: composerCap.value,
    consumerManifests: {
      [consumerCap.value.packageId]: consumerCap.value,
    },
  });
}

async function seedNotesIntoDirectory(
  writeView: FileSystemWriteSeedView,
  dirPath: string,
  notes: readonly SeedNote[],
  maxFileBytes: QuotaBytes,
): Promise<Result<undefined, FileSystemError>> {
  if (dirPath !== "/") {
    const mk = await writeView.makeDir(dirPath);
    if (!mk.ok) return mk;
  }
  for (const note of notes) {
    const markdown = note.markdown;
    if (typeof markdown !== "string") {
      return err(makeFileSystemError(FileSystemErrorCode.INVALID_PATH));
    }
    if (markdown.length > maxFileBytes || utf8ByteLength(markdown) > maxFileBytes) {
      return err(makeFileSystemError(FileSystemErrorCode.FILE_TOO_LARGE));
    }
    const encoded = utf8Encode(markdown);
    if (!encoded.ok) {
      return err(makeFileSystemError(FileSystemErrorCode.INVALID_PATH));
    }
    const fullPath = dirPath === "/" ? `/${note.fileName}` : `${dirPath}/${note.fileName}`;
    const wr = await writeView.writeFile(fullPath, encoded.value);
    if (!wr.ok) return wr;
  }
  return { ok: true, value: undefined };
}

/**
 * Verify the compositional certificate, construct and seed the storage backend
 * through narrowed write-seed views, and delegate an attenuated read-only
 * `FileSystemReadView` to `buildNoteIndex`.
 */
export async function composeAndBuildNoteIndex(
  dirPath: string,
  notes: readonly SeedNote[],
  options: ComposeOptions = {},
): Promise<Result<readonly string[], FileSystemError | VerificationFailure>> {
  const certVerdict = verifyImplementationCertificate(
    options.certificateText,
    options.composerCapabilitiesText,
    options.consumerCapabilitiesText,
  );
  if (!certVerdict.ok) return certVerdict;

  const limits = validateLimits(options.limits ?? DEFAULT_COMPOSITION_LIMITS);
  if (!limits.ok) return limits;
  const rawFactory = options.injectedFactory ?? createMemoryFileSystemFactory();
  const seedFactoryView = attenuateToSeedView(rawFactory);
  const created = seedFactoryView.create(limits.value);
  if (!created.ok) return created;

  const backingFs =
    options.wrapFileSystem !== undefined ? options.wrapFileSystem(created.value) : created.value;

  const writeSeedView = attenuateToWriteSeedView(backingFs, limits.value.max_file_bytes);
  const seeded = await seedNotesIntoDirectory(writeSeedView, dirPath, notes, limits.value.max_file_bytes);
  if (!seeded.ok) return seeded;

  const readOnlyConsumerView = attenuateToReadView(backingFs);
  return buildNoteIndex(readOnlyConsumerView, dirPath);
}
