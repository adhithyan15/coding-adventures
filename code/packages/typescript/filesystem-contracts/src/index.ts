/**
 * Public entry point for `@coding-adventures/filesystem-contracts`.
 * Explicit named re-exports only (VER37 §4.1: no `export *`).
 */

export {
  FileSystemErrorCode,
  type FileSystemError,
  type FileSystemErrorCodeValue,
  type FileSystemErrorName,
  type Result,
  err,
  isFileSystemError,
  makeFileSystemError,
  ok,
} from "./errors.js";

export {
  MAX_ENTRY_NAME_BYTES,
  MAX_PORTABLE_PATH_BYTES,
  MAX_QUOTA_BYTES,
  MAX_QUOTA_ENTRIES,
  type EntryName,
  type Limits,
  type PortablePath,
  type QuotaBytes,
  type QuotaEntries,
  type RawLimits,
  isEntryName,
  isPortablePath,
  isQuotaBytes,
  isQuotaEntries,
  parseEntryName,
  parsePortablePath,
  validateLimits,
} from "./refinements.js";

export {
  FILESYSTEM_CONTRACT_PORTS,
  type EntryKind,
  type EntryStat,
  type FileSystem,
  type FileSystemFactory,
  type FileSystemReadView,
  type FileSystemSeedView,
  type FileSystemWriteSeedView,
  attenuateToReadView,
  attenuateToSeedView,
  attenuateToWriteSeedView,
  snapshotFileBytes,
} from "./ports.js";

export { sha256Hex, utf8ByteLength, utf8Decode, utf8Encode } from "./sha256.js";

export {
  MAX_CERT_LINES,
  MAX_DOCUMENT_BYTES,
  type CapabilitiesManifest,
  type CertificateCweRecord,
  type CertificateProofRecord,
  type CertificateSealInput,
  type CompositionalCertificate,
  type CweDisposition,
  type DelegatedViewDecl,
  type ImplementationBinding,
  type PackageRole,
  type PortViewDecl,
  type VerificationFailure,
  type VerifyCertificateOptions,
  parseCapabilitiesManifest,
  parseCertificate,
  sealCertificate,
  verifyCertificate,
  verifyDelegations,
} from "./capabilities_and_cert.js";
