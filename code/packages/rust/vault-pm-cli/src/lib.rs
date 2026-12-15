//! Strict local CLI grammar, rendering, and product composition for vault-pm.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod shell;

mod agent;
mod crash;

/// Whether VLT-PM41 crash injection is compiled into this build.
///
/// A composition root that must never ship a kill switch can turn this into a
/// *compile* error rather than a test:
///
/// ```
/// const _: () = assert!(!coding_adventures_vault_pm_cli::CRASH_INJECTION_COMPILED);
/// ```
///
/// That matters because cargo's `--features <dep>/<feature>` syntax reaches a
/// direct dependency's features even when the root package declares none of
/// its own. Declaring no feature is therefore not enough on its own to keep
/// the instrumentation out of a product binary; refusing to compile with it is.
pub const CRASH_INJECTION_COMPILED: bool = cfg!(feature = "crash-injection");

use coding_adventures_vault_import_bitwarden::BitwardenJsonImporter;
use coding_adventures_vault_import_csv::CsvLoginImporter;
use coding_adventures_vault_import_export::{Importer, PortableRecord, PortableRecordKind};
use coding_adventures_vault_import_otpauth::OtpauthUriImporter;
use coding_adventures_vault_pm_application::{
    attachment_name_from_path, attachment_random_bytes, complete_generation_zero,
    open_portable_with_passphrase, portable_import_random_bytes, prepare_audited_generation_zero,
    rehydrate_prepared_init, AddItemRandomnessV1, ApiKeyConflictMergeInputV1, ApplicationError,
    AttachmentRandomnessV1, AuditEventViewV1, AuditVerificationV1, AuditedAccessRandomnessV1,
    AuditedGenerationZeroRandomness, BootstrapLocator, BootstrapStore, BootstrapStoreError,
    CardConflictMergeInputV1, DatabaseCredentialConflictMergeInputV1, DeleteItemRandomnessV1,
    GenerationZeroPolicyV1, ItemHistoryViewV1, LocalStateStore, LocalStateStoreError,
    LocalVaultStateV1, LoginEditInputV1, OpaqueConflictMergeInputV1, PassphraseRotationPolicyV1,
    PassphraseRotationRandomnessV1, PortableExportPolicyV1, PortableExportRandomnessV1,
    PortableImportRandomnessV1, PortableOpenPolicyV1, ReplaceItemRandomnessV1,
    ResolveItemConflictRandomnessV1, RestoreItemRandomnessV1, RevealedSecretEncodingV1,
    RevealedSecretV1, SecretDisclosureIntentV1, SecretFieldV1, SecureNoteConflictMergeInputV1,
    TotpConflictMergeInputV1, V1ApplicationRepositoryFactory, VaultAccessV1, VaultDoctorStateV1,
    VaultStatusStateV1, ADD_ITEM_RANDOM_BYTES, AUDITED_ACCESS_RANDOM_BYTES,
    AUDITED_GENERATION_ZERO_RANDOM_BYTES, DEFAULT_AUDIT_HISTORY_LIMIT, DEFAULT_ITEM_HISTORY_LIMIT,
    DELETE_ITEM_RANDOM_BYTES, MAX_ATTACHMENT_BYTES, MAX_PORTABLE_EXPORT_ARTIFACT_BYTES,
    PASSPHRASE_ROTATION_RANDOM_BYTES, PORTABLE_EXPORT_RANDOM_BYTES, REPLACE_ITEM_RANDOM_BYTES,
    RESOLVE_ITEM_CONFLICT_RANDOM_BYTES, RESTORE_ITEM_RANDOM_BYTES,
};
use coding_adventures_vault_pm_application_storage_core::StorageCoreApplicationStore;
use coding_adventures_vault_pm_cli_host::clipboard::{
    copy_and_schedule_clear, read_clear_request_from_stdin, run_scheduled_clear, PlatformClipboard,
};
use coding_adventures_vault_pm_cli_host::{
    read_attachment_source, read_external_import_source, read_portable_export,
    write_attachment_export, write_portable_export, CliHostError, ControllingTerminal, OsEntropy,
    SecretPrompt, TextPrompt,
};
use coding_adventures_vault_pm_config::{
    parse_config, render_config, ConfigName, CredentialRef, StorageConfigV1, StorageKind,
    StorageLocation, VaultConfigV1, VaultLocator as ConfigVaultLocator, VaultPmConfigV1,
    DEFAULT_AUTO_LOCK_SECONDS, DEFAULT_CLIPBOARD_CLEAR_SECONDS,
};
use coding_adventures_vault_pm_domain::{
    AttachmentId, ContentType, ItemDocument, ItemId, LwwRegister, ObservedSet, OperationId,
    RedactedItemView, RedactedRecordView, RevisionId,
};
use coding_adventures_vault_pm_local_host::{LocalHostError, LocalVaultPaths, LocalWriterGuard};
use coding_adventures_vault_pm_password_policy::{
    generate_password, CharacterClassesV1, PasswordPolicyError, PasswordPolicyV1,
    DEFAULT_PASSWORD_LENGTH,
};
use coding_adventures_vault_pm_storage::ReplicaSetObjectStore;
use coding_adventures_vault_pm_storage_removable::{
    copy_object_tree, scan_object_root, CopyError, SyncInterferenceKind,
};
use coding_adventures_vault_pm_storage_storage_core::StorageCoreObjectStore;
use coding_adventures_vault_records::{
    AnyRecord, ApiKey, Card, DatabaseCredential, Login, SecureNote, TotpSeed, API_KEY_V1, CARD_V1,
    DATABASE_CREDENTIAL_V1, LOGIN_V1, SECURE_NOTE_V1, TOTP_SEED_V1,
};
use coding_adventures_zeroize::{Zeroize, Zeroizing};
use core::fmt::{self, Debug, Formatter};
use crash::LocalBackend;
use shell::{run_shell, NativeShellTerminal, ShellTerminal};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_VAULT_NAME: &str = "personal";
const DEFAULT_STORAGE_NAME: &str = "local";
const PRODUCTION_KDF_MEMORY_KIB: u32 = 64 * 1024;
const PRODUCTION_KDF_ITERATIONS: u32 = 3;
const PRODUCTION_KDF_LANES: u8 = 1;
const ITEM_OPERATION_RANDOM_BYTES: usize = 32;
const DEFAULT_SEARCH_RESULT_LIMIT: usize = 100;
/// Host-level ceiling for a `vault-pm import bitwarden|csv` source file
/// (VLT-PM49 §4), matching the tightest adapter-level `MAX_SOURCE_BYTES`
/// (both `vault-import-bitwarden` and `vault-import-csv` currently use
/// 16 MiB) rather than a looser bound, so a file too large for either
/// adapter is refused at the read step instead of being fully read into
/// memory first only to be rejected one function call later.
const MAX_EXTERNAL_IMPORT_SOURCE_BYTES: usize = 16 * 1024 * 1024;

/// The verb this binary re-executes itself with to perform a timed clear.
///
/// It is a `&'static` slice of `&'static str` on purpose. The detached clearer
/// is spawned with exactly these arguments and nothing else, so there is no
/// place in the spawn for a secret, a salt, or a commitment to appear —
/// everything sensitive travels on the child's standard input, because argv is
/// readable by every account on the machine through `ps` (VLT-PM46 §2.2).
const CLIPBOARD_CLEAR_ARGUMENTS: &[&str] = &["clipboard", "clear"];
const USAGE: &str = "Usage:\n  vault-pm init [--vault NAME] [--storage NAME]\n  vault-pm vault create NAME\n  vault-pm [--vault NAME] status [--json]\n  vault-pm [--vault NAME] shell\n  vault-pm agent start\n  vault-pm agent stop\n  vault-pm agent status [--json]\n  vault-pm [--vault NAME] agent unlock\n  vault-pm [--vault NAME] agent lock\n  vault-pm agent run-foreground\n  vault-pm [--vault NAME] audit enable\n  vault-pm [--vault NAME] audit verify\n  vault-pm [--vault NAME] audit list\n  vault-pm [--vault NAME] audit show TRACE\n  vault-pm [--vault NAME] doctor [--unlock]\n  vault-pm [--vault NAME] passphrase rotate\n  vault-pm password generate [--length N] [--no-lowercase] [--no-uppercase] [--no-digits] [--no-symbols] [--exclude-ambiguous] (--reveal|--copy)\n  vault-pm [--vault NAME] export FILE [--best-effort]\n  vault-pm [--vault NAME] import portable FILE\n  vault-pm [--vault NAME] import bitwarden FILE\n  vault-pm [--vault NAME] import csv FILE\n  vault-pm [--vault NAME] import kdbx FILE\n  vault-pm [--vault NAME] import otpauth-uri FILE\n  vault-pm [--vault NAME] import otpauth-qr FILE\n  vault-pm --vault NAME restore FILE\n  vault-pm [--vault NAME] restore verify FILE\n  vault-pm [--vault NAME] item add login\n  vault-pm [--vault NAME] item add secure-note\n  vault-pm [--vault NAME] item add card\n  vault-pm [--vault NAME] item add api-key\n  vault-pm [--vault NAME] item add database-credential\n  vault-pm [--vault NAME] item add totp\n  vault-pm [--vault NAME] item edit ITEM\n  vault-pm [--vault NAME] item delete ITEM\n  vault-pm [--vault NAME] item list\n  vault-pm [--vault NAME] item show ITEM\n  vault-pm [--vault NAME] item reveal ITEM FIELD\n  vault-pm [--vault NAME] totp code ITEM (--reveal|--copy)\n  vault-pm clipboard clear\n  vault-pm [--vault NAME] attachment add ITEM FILE\n  vault-pm [--vault NAME] attachment list ITEM\n  vault-pm [--vault NAME] attachment export ITEM ATTACHMENT FILE\n  vault-pm [--vault NAME] search QUERY\n  vault-pm [--vault NAME] history list ITEM\n  vault-pm [--vault NAME] history restore ITEM REVISION\n  vault-pm [--vault NAME] conflict list ITEM\n  vault-pm [--vault NAME] conflict reveal ITEM REVISION FIELD\n  vault-pm [--vault NAME] conflict choose ITEM REVISION\n  vault-pm [--vault NAME] conflict merge login ITEM BASE_REVISION\n  vault-pm [--vault NAME] conflict merge secure-note ITEM BASE_REVISION\n  vault-pm [--vault NAME] conflict merge card ITEM BASE_REVISION\n  vault-pm [--vault NAME] conflict merge api-key ITEM BASE_REVISION\n  vault-pm [--vault NAME] conflict merge database-credential ITEM BASE_REVISION\n  vault-pm [--vault NAME] conflict merge totp ITEM BASE_REVISION\n  vault-pm [--vault NAME] conflict merge opaque ITEM BASE_REVISION\n  vault-pm storage add filesystem NAME PATH\n  vault-pm storage add removable NAME PATH\n  vault-pm storage list\n  vault-pm storage check NAME\n  vault-pm [--vault NAME] storage migrate SOURCE TARGET [--mirror]\n";

/// Stable process exit classes defined by VLT-PM00.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ExitCode {
    /// The command completed successfully.
    Success = 0,
    /// The command or caller input was invalid.
    InvalidInput = 2,
    /// Authentication or an unlocked session is required.
    Locked = 3,
    /// A requested item or object was not found.
    NotFound = 4,
    /// A concurrent update or recovery conflict requires resolution.
    Conflict = 5,
    /// Persisted integrity, permissions, or authentication failed closed.
    Integrity = 6,
    /// A local or remote storage provider was unavailable.
    Provider = 7,
    /// The selected backend or capability is unsupported.
    Unsupported = 8,
    /// An internal invariant failed.
    Internal = 10,
}

/// Complete payload-free result returned to the thin executable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliOutput {
    exit_code: ExitCode,
    stdout: String,
    stderr: String,
}

impl CliOutput {
    /// Return the stable process exit class.
    pub const fn exit_code(&self) -> ExitCode {
        self.exit_code
    }

    /// Borrow public standard output.
    pub fn stdout(&self) -> &str {
        &self.stdout
    }

    /// Borrow fixed, payload-free standard error.
    pub fn stderr(&self) -> &str {
        &self.stderr
    }

    fn success(stdout: impl Into<String>) -> Self {
        Self {
            exit_code: ExitCode::Success,
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    fn failure(error: CliFailure) -> Self {
        Self {
            exit_code: error.exit_code(),
            stdout: String::new(),
            stderr: format!("{}\n", error.message()),
        }
    }

    /// Prepend the fixed VLT-PM42 repair notice to standard error.
    ///
    /// Standard output is untouched on purpose: anything that parses a
    /// command's output must not have to learn a new line, and the exit class
    /// of a command that happened to also repair the vault is the exit class of
    /// the command.
    fn with_recovery_notice(mut self) -> Self {
        self.stderr.insert_str(0, RECOVERY_NOTICE);
        self
    }

    /// Prepend the fixed VLT-PM47 attachments-not-carried notice.
    ///
    /// Standard output is untouched for the same reason
    /// [`Self::with_recovery_notice`] leaves it alone: the exit class and the
    /// parseable output of a command that also had something to mention are
    /// the exit class and output of the command.
    fn with_attachment_notice(mut self) -> Self {
        self.stderr.insert_str(0, ATTACHMENT_EXPORT_NOTICE);
        self
    }

    /// Append the VLT-PM05 §13.9 best-effort export exclusion report to
    /// standard output.
    ///
    /// Unlike [`Self::with_attachment_notice`]/[`Self::with_recovery_notice`],
    /// this is dynamic, operator-actionable content, not a fixed sentence —
    /// the same "aggregate counts belong on stdout" shape VLT-PM49 §6's
    /// `created=/skipped=/failed=` import report already uses, extended one
    /// step further here because a count alone ("2 items excluded") gives
    /// the operator nothing to act on. Every id is already visible through
    /// this vault's own `item list`; printing it here is what lets an
    /// operator run `item delete ITEM` (or, once its schema is known, repair
    /// it) and re-export for a complete backup, rather than having to first
    /// go rediscover which items are poisoned. Only called when
    /// `excluded_item_ids` is non-empty, so an ordinary export's output
    /// never grows this line.
    fn with_excluded_items(mut self, excluded_item_ids: &[ItemId]) -> Self {
        self.stdout.push_str(&format!(
            "Excluded (too large to include): {}\n",
            excluded_item_ids.len()
        ));
        for item_id in excluded_item_ids {
            self.stdout.push_str(&item_id.to_user_string());
            self.stdout.push('\n');
        }
        self
    }
}

/// The one sentence an export that left attachments behind is announced with.
///
/// Fixed at compile time and payload-free: it names no vault, item, count, or
/// path. VLT-PM47 §8.3.
const ATTACHMENT_EXPORT_NOTICE: &str = "vault-pm: portable export does not carry attachments\n";

/// The one sentence a repaired vault is announced with.
///
/// Fixed at compile time and payload-free: it names no vault, item, revision,
/// object, provider, path, or count.
const RECOVERY_NOTICE: &str = "vault-pm: recovered an interrupted write\n";

/// Injected platform authorities used by the testable CLI driver.
///
/// Production uses [`NativeCliHost`]. Tests can replace paths, time, entropy,
/// and fixed-prompt secret collection without adding secret-bearing CLI flags.
pub trait CliHost {
    /// Resolve the complete platform-local layout.
    fn paths(&self) -> Result<LocalVaultPaths, HostError>;

    /// Collect and confirm a new vault passphrase.
    fn read_new_passphrase(&self) -> Result<Zeroizing<Vec<u8>>, HostError>;

    /// Collect the existing passphrase for recovery or one-shot unlock.
    fn read_existing_passphrase(&self) -> Result<Zeroizing<Vec<u8>>, HostError>;

    /// Collect a login title from the controlling terminal.
    fn read_login_title(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect a login username from the controlling terminal.
    fn read_login_username(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect the number of login URLs from the controlling terminal.
    fn read_login_url_count(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect one required login URL from the controlling terminal.
    fn read_login_url(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect a login password with terminal echo disabled.
    fn read_login_password(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect optional private login notes with terminal echo disabled.
    fn read_login_notes(&self) -> Result<Option<Zeroizing<String>>, HostError>;

    /// Collect a secure-note title from the controlling terminal.
    fn read_secure_note_title(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect a secure-note body with terminal echo disabled.
    fn read_secure_note_body(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect a payment-card title from the controlling terminal.
    fn read_card_title(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect a payment-card holder name from the controlling terminal.
    fn read_card_holder(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect a payment-card number with terminal echo disabled.
    fn read_card_number(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect a payment-card expiry month from the controlling terminal.
    fn read_card_expiry_month(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect a payment-card expiry year from the controlling terminal.
    fn read_card_expiry_year(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect a payment-card verification code with terminal echo disabled.
    fn read_card_cvv(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect an optional payment-card billing postal code.
    fn read_card_billing_postal_code(&self) -> Result<Option<Zeroizing<String>>, HostError>;

    /// Collect an API-key display label from the controlling terminal.
    fn read_api_key_label(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect an API-key service name from the controlling terminal.
    fn read_api_key_service(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect an API-key token with terminal echo disabled.
    fn read_api_key_token(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect an optional comma-separated API-key scope list.
    fn read_api_key_scopes(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect an optional API-key expiry in Unix seconds.
    fn read_api_key_expiry(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect a database-credential display label.
    fn read_database_label(&self) -> Result<Zeroizing<String>, HostError>;
    /// Collect a database engine identifier.
    fn read_database_engine(&self) -> Result<Zeroizing<String>, HostError>;
    /// Collect a database host.
    fn read_database_host(&self) -> Result<Zeroizing<String>, HostError>;
    /// Collect a database TCP port.
    fn read_database_port(&self) -> Result<Zeroizing<String>, HostError>;
    /// Collect an optional database or catalog name.
    fn read_database_name(&self) -> Result<Option<Zeroizing<String>>, HostError>;
    /// Collect a database username.
    fn read_database_username(&self) -> Result<Zeroizing<String>, HostError>;
    /// Collect a database password with terminal echo disabled.
    fn read_database_password(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect a TOTP display label.
    fn read_totp_label(&self) -> Result<Zeroizing<String>, HostError>;
    /// Collect an optional TOTP issuer.
    fn read_totp_issuer(&self) -> Result<Option<Zeroizing<String>>, HostError>;
    /// Collect a TOTP seed as canonical unpadded Base32 with echo disabled.
    fn read_totp_secret(&self) -> Result<Zeroizing<String>, HostError>;
    /// Collect a TOTP HMAC algorithm.
    fn read_totp_algorithm(&self) -> Result<Zeroizing<String>, HostError>;
    /// Collect a TOTP output digit count.
    fn read_totp_digits(&self) -> Result<Zeroizing<String>, HostError>;
    /// Collect a TOTP period in seconds.
    fn read_totp_period(&self) -> Result<Zeroizing<String>, HostError>;

    /// Collect an opaque record's whole canonical-CBOR payload as lowercase
    /// hexadecimal, with terminal echo disabled.
    fn read_opaque_payload(&self) -> Result<Zeroizing<String>, HostError>;

    /// Require explicit interactive confirmation before revealing a secret.
    fn confirm_secret_reveal(&self) -> Result<bool, HostError>;

    /// Require explicit interactive confirmation before a clipboard copy.
    ///
    /// Separate from [`Self::confirm_secret_reveal`] because the two prompts
    /// describe different consequences (VLT-PM46 §3.1). The ceremony around
    /// them — exact lowercase `yes`, `Denied` on refusal or host failure — is
    /// identical.
    fn confirm_secret_copy(&self) -> Result<bool, HostError>;

    /// Deliver one audited UTF-8 secret directly to the controlling terminal.
    fn write_revealed_text(&self, value: &str) -> Result<(), HostError>;

    /// Answer whether this host can perform a clipboard delivery at all.
    ///
    /// Called *before* any prompt, unlock, clock reading, entropy reservation,
    /// or audit event, so a person on a headless host learns that `--copy` is
    /// impossible without first typing their master passphrase. It spawns
    /// nothing and reads no clipboard.
    fn ensure_clipboard_available(&self) -> Result<(), HostError>;

    /// Deliver one audited UTF-8 secret to the clipboard and arm its clear.
    ///
    /// `clear_after_seconds` is VLT-PM07's `clipboard_clear_seconds`. The
    /// delivery is complete only when the verified clear has also been
    /// scheduled: an adapter that copied and failed to schedule must undo the
    /// copy rather than report success (VLT-PM46 §5.4).
    fn copy_revealed_text(&self, value: &str, clear_after_seconds: u32) -> Result<(), HostError>;

    /// Perform the detached half of a `--copy`: wait, verify, clear.
    ///
    /// Runs only in the process `vault-pm` spawned on itself. Its parameters
    /// arrive on standard input, never in argv, because argv is world-readable
    /// through `ps`.
    fn run_scheduled_clipboard_clear(&self) -> Result<(), HostError>;

    /// Collect and confirm a distinct portable-export passphrase without echo.
    fn read_export_passphrase(&self) -> Result<Zeroizing<Vec<u8>>, HostError>;

    /// Durably create one explicit encrypted portable-export destination.
    fn write_portable_export(&self, destination: &Path, artifact: &[u8]) -> Result<(), HostError>;

    /// Read one explicit encrypted portable artifact under the V1 size ceiling.
    fn read_portable_export(&self, source: &Path) -> Result<Vec<u8>, HostError>;

    /// Read one attachment source file under the V1 attachment ceiling.
    ///
    /// The buffer is `Zeroizing` because what it holds is the person's file,
    /// not an already-encrypted artifact: a refused or failed attach must not
    /// leave a copy of it in freed heap.
    fn read_attachment_source(&self, source: &Path) -> Result<Zeroizing<Vec<u8>>, HostError>;

    /// Durably create one explicit attachment destination without replacing it.
    fn write_attachment_export(&self, destination: &Path, contents: &[u8])
        -> Result<(), HostError>;

    /// Require an exact echoed `yes` before writing an attachment to a file.
    fn confirm_attachment_export(&self) -> Result<bool, HostError>;

    /// Collect the passphrase for an existing portable artifact without echo.
    fn read_import_passphrase(&self) -> Result<Zeroizing<Vec<u8>>, HostError>;

    /// Read one explicit external-format import source (Bitwarden JSON,
    /// CSV, ...) under the V1 size ceiling (VLT-PM49 §4).
    ///
    /// The buffer is `Zeroizing`: unlike a vault-pm portable artifact
    /// (already ciphertext), this file *is* the person's plaintext secrets.
    fn read_external_import_source(&self, source: &Path) -> Result<Zeroizing<Vec<u8>>, HostError>;

    /// Fill the entire generation-zero randomness block.
    fn fill_entropy(&self, output: &mut [u8]) -> Result<(), HostError>;

    /// Return the advisory current Unix time in milliseconds.
    fn now_ms(&self) -> Result<u64, HostError>;

    /// Return the bounded Argon2id policy for a new vault.
    fn generation_zero_kdf(&self) -> (u32, u32, u8);

    /// Return the bounded Argon2id policy for a portable export.
    fn portable_export_kdf(&self) -> (u32, u32, u8) {
        self.generation_zero_kdf()
    }

    /// Return the maximum accepted Argon2id policy for opening an artifact.
    fn portable_open_kdf(&self) -> (u32, u32, u8) {
        self.portable_export_kdf()
    }
}

/// Payload-free failure at an injected CLI host boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostError {
    /// The caller or platform returned an invalid value.
    Invalid,
    /// A required local authority was unavailable.
    Unavailable,
    /// The current platform or capability is unsupported.
    Unsupported,
}

/// Production platform authorities for the local executable.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeCliHost;

impl CliHost for NativeCliHost {
    fn paths(&self) -> Result<LocalVaultPaths, HostError> {
        LocalVaultPaths::resolve().map_err(map_native_local_host)
    }

    fn read_new_passphrase(&self) -> Result<Zeroizing<Vec<u8>>, HostError> {
        ControllingTerminal
            .read_new_passphrase()
            .map_err(map_native_cli_host)
    }

    fn read_existing_passphrase(&self) -> Result<Zeroizing<Vec<u8>>, HostError> {
        ControllingTerminal
            .read_secret(SecretPrompt::Unlock)
            .map_err(map_native_cli_host)
    }

    fn read_login_title(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::LoginTitle)
            .map_err(map_native_cli_host)
    }

    fn read_login_username(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::LoginUsername)
            .map_err(map_native_cli_host)
    }

    fn read_login_url_count(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::LoginUrlCount)
            .map_err(map_native_cli_host)
    }

    fn read_login_url(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::LoginUrl)
            .map_err(map_native_cli_host)
    }

    fn read_login_password(&self) -> Result<Zeroizing<String>, HostError> {
        self.read_utf8_secret(SecretPrompt::LoginPassword)
    }

    fn read_login_notes(&self) -> Result<Option<Zeroizing<String>>, HostError> {
        ControllingTerminal
            .read_optional_login_notes()
            .map_err(map_native_cli_host)?
            .map(|value| {
                core::str::from_utf8(&value)
                    .map(|text| Zeroizing::new(text.to_owned()))
                    .map_err(|_| HostError::Invalid)
            })
            .transpose()
    }

    fn read_secure_note_title(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::SecureNoteTitle)
            .map_err(map_native_cli_host)
    }

    fn read_secure_note_body(&self) -> Result<Zeroizing<String>, HostError> {
        self.read_utf8_secret(SecretPrompt::SecureNoteBody)
    }

    fn read_card_title(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::CardTitle)
            .map_err(map_native_cli_host)
    }

    fn read_card_holder(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::CardHolder)
            .map_err(map_native_cli_host)
    }

    fn read_card_number(&self) -> Result<Zeroizing<String>, HostError> {
        self.read_utf8_secret(SecretPrompt::CardNumber)
    }

    fn read_card_expiry_month(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::CardExpiryMonth)
            .map_err(map_native_cli_host)
    }

    fn read_card_expiry_year(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::CardExpiryYear)
            .map_err(map_native_cli_host)
    }

    fn read_card_cvv(&self) -> Result<Zeroizing<String>, HostError> {
        self.read_utf8_secret(SecretPrompt::CardCvv)
    }

    fn read_card_billing_postal_code(&self) -> Result<Option<Zeroizing<String>>, HostError> {
        let value = ControllingTerminal
            .read_text(TextPrompt::CardBillingPostalCode)
            .map_err(map_native_cli_host)?;
        Ok((!value.is_empty()).then_some(value))
    }

    fn read_api_key_label(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::ApiKeyLabel)
            .map_err(map_native_cli_host)
    }

    fn read_api_key_service(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::ApiKeyService)
            .map_err(map_native_cli_host)
    }

    fn read_api_key_token(&self) -> Result<Zeroizing<String>, HostError> {
        self.read_utf8_secret(SecretPrompt::ApiKeyToken)
    }

    fn read_api_key_scopes(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::ApiKeyScopes)
            .map_err(map_native_cli_host)
    }

    fn read_api_key_expiry(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::ApiKeyExpiry)
            .map_err(map_native_cli_host)
    }

    fn read_database_label(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::DatabaseLabel)
            .map_err(map_native_cli_host)
    }
    fn read_database_engine(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::DatabaseEngine)
            .map_err(map_native_cli_host)
    }
    fn read_database_host(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::DatabaseHost)
            .map_err(map_native_cli_host)
    }
    fn read_database_port(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::DatabasePort)
            .map_err(map_native_cli_host)
    }
    fn read_database_name(&self) -> Result<Option<Zeroizing<String>>, HostError> {
        let value = ControllingTerminal
            .read_text(TextPrompt::DatabaseName)
            .map_err(map_native_cli_host)?;
        Ok((!value.is_empty()).then_some(value))
    }
    fn read_database_username(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::DatabaseUsername)
            .map_err(map_native_cli_host)
    }
    fn read_database_password(&self) -> Result<Zeroizing<String>, HostError> {
        self.read_utf8_secret(SecretPrompt::DatabasePassword)
    }

    fn read_totp_label(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::TotpLabel)
            .map_err(map_native_cli_host)
    }
    fn read_totp_issuer(&self) -> Result<Option<Zeroizing<String>>, HostError> {
        let value = ControllingTerminal
            .read_text(TextPrompt::TotpIssuer)
            .map_err(map_native_cli_host)?;
        Ok((!value.is_empty()).then_some(value))
    }
    fn read_totp_secret(&self) -> Result<Zeroizing<String>, HostError> {
        self.read_utf8_secret(SecretPrompt::TotpSecret)
    }
    fn read_totp_algorithm(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::TotpAlgorithm)
            .map_err(map_native_cli_host)
    }
    fn read_totp_digits(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::TotpDigits)
            .map_err(map_native_cli_host)
    }
    fn read_totp_period(&self) -> Result<Zeroizing<String>, HostError> {
        ControllingTerminal
            .read_text(TextPrompt::TotpPeriod)
            .map_err(map_native_cli_host)
    }

    fn read_opaque_payload(&self) -> Result<Zeroizing<String>, HostError> {
        self.read_utf8_secret(SecretPrompt::OpaquePayload)
    }

    fn confirm_secret_reveal(&self) -> Result<bool, HostError> {
        ControllingTerminal
            .confirm_secret_reveal()
            .map_err(map_native_cli_host)
    }

    fn confirm_secret_copy(&self) -> Result<bool, HostError> {
        ControllingTerminal
            .confirm_secret_copy()
            .map_err(map_native_cli_host)
    }

    fn write_revealed_text(&self, value: &str) -> Result<(), HostError> {
        ControllingTerminal
            .write_revealed_text(value)
            .map_err(map_native_cli_host)
    }

    fn ensure_clipboard_available(&self) -> Result<(), HostError> {
        PlatformClipboard::detect()
            .map(|_| ())
            .map_err(map_native_cli_host)
    }

    fn copy_revealed_text(&self, value: &str, clear_after_seconds: u32) -> Result<(), HostError> {
        copy_and_schedule_clear(value, clear_after_seconds, CLIPBOARD_CLEAR_ARGUMENTS)
            .map_err(map_native_cli_host)
    }

    fn run_scheduled_clipboard_clear(&self) -> Result<(), HostError> {
        let request = read_clear_request_from_stdin().map_err(map_native_cli_host)?;
        run_scheduled_clear(&request).map_err(map_native_cli_host)
    }

    fn read_export_passphrase(&self) -> Result<Zeroizing<Vec<u8>>, HostError> {
        ControllingTerminal
            .read_export_passphrase()
            .map_err(map_native_cli_host)
    }

    fn write_portable_export(&self, destination: &Path, artifact: &[u8]) -> Result<(), HostError> {
        write_portable_export(destination, artifact).map_err(map_native_cli_host)
    }

    fn read_portable_export(&self, source: &Path) -> Result<Vec<u8>, HostError> {
        read_portable_export(source, MAX_PORTABLE_EXPORT_ARTIFACT_BYTES)
            .map_err(map_native_cli_host)
    }

    fn read_import_passphrase(&self) -> Result<Zeroizing<Vec<u8>>, HostError> {
        ControllingTerminal
            .read_secret(SecretPrompt::ImportPassphrase)
            .map_err(map_native_cli_host)
    }

    fn read_external_import_source(&self, source: &Path) -> Result<Zeroizing<Vec<u8>>, HostError> {
        read_external_import_source(source, MAX_EXTERNAL_IMPORT_SOURCE_BYTES)
            .map_err(map_native_cli_host)
    }

    fn read_attachment_source(&self, source: &Path) -> Result<Zeroizing<Vec<u8>>, HostError> {
        read_attachment_source(source, MAX_ATTACHMENT_BYTES).map_err(map_native_cli_host)
    }

    fn write_attachment_export(
        &self,
        destination: &Path,
        contents: &[u8],
    ) -> Result<(), HostError> {
        write_attachment_export(destination, contents).map_err(map_native_cli_host)
    }

    fn confirm_attachment_export(&self) -> Result<bool, HostError> {
        ControllingTerminal
            .confirm_attachment_export()
            .map_err(map_native_cli_host)
    }

    fn fill_entropy(&self, output: &mut [u8]) -> Result<(), HostError> {
        OsEntropy.fill(output).map_err(map_native_cli_host)
    }

    fn now_ms(&self) -> Result<u64, HostError> {
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| HostError::Unavailable)?;
        u64::try_from(elapsed.as_millis()).map_err(|_| HostError::Unavailable)
    }

    fn generation_zero_kdf(&self) -> (u32, u32, u8) {
        // `crash::kdf_policy_override` is only ever `Some` when this build has
        // the `crash-injection` feature compiled in — never in the shipped
        // `vault-pm` — and only when the drill's own test harness set the
        // three `VAULT_PM_DRILL_KDF_*` variables. See VLT-PM41 §8.1.
        crash::kdf_policy_override().unwrap_or((
            PRODUCTION_KDF_MEMORY_KIB,
            PRODUCTION_KDF_ITERATIONS,
            PRODUCTION_KDF_LANES,
        ))
    }
}

impl NativeCliHost {
    fn read_utf8_secret(&self, prompt: SecretPrompt) -> Result<Zeroizing<String>, HostError> {
        let bytes = ControllingTerminal
            .read_secret(prompt)
            .map_err(map_native_cli_host)?;
        core::str::from_utf8(&bytes).map_err(|_| HostError::Invalid)?;
        Ok(Zeroizing::new(
            String::from_utf8(bytes.into_inner()).expect("UTF-8 was validated before ownership"),
        ))
    }
}

/// Parse and execute one argument vector through an injected host.
///
/// `arguments` excludes the executable name. Non-Unicode arguments and every
/// unrecognized token fail with the same bounded invalid-command class.
pub fn run<I, S>(arguments: I, host: &dyn CliHost) -> CliOutput
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    run_with_terminal(arguments, host, &NativeShellTerminal)
}

/// Parse and execute one argument vector with an injected shell terminal.
///
/// Identical to [`run`] for every command except `shell`, which needs a
/// terminal to read command lines from and render results to. Tests use this
/// entry point to drive a scripted session; the executable uses [`run`], whose
/// terminal is the real controlling terminal.
pub fn run_with_terminal<I, S>(
    arguments: I,
    host: &dyn CliHost,
    terminal: &dyn ShellTerminal,
) -> CliOutput
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let invocation = match parse(arguments) {
        Ok(invocation) => invocation,
        Err(error) => return CliOutput::failure(error),
    };
    if matches!(invocation.command, Command::Help) {
        return CliOutput::success(USAGE);
    }
    // VLT-PM44 §1. `password generate` is dispatched here, beside `help`,
    // because it is the only other command that touches no vault: it must not
    // resolve the platform layout, must not take the cross-process writer lock,
    // and must work on a machine where `init` has never run — which is the most
    // common moment to want a generated password.
    if let Command::PasswordGenerate { policy, output } = &invocation.command {
        return match password_generate(host, policy, *output) {
            Ok(generated) => generated,
            Err(error) => CliOutput::failure(error),
        };
    }
    // VLT-PM46 §2.1. Dispatched here for the same reason `password generate`
    // is: the detached clearer touches no vault. It must not resolve the
    // platform layout and must not take the cross-process writer lock — a
    // process that sleeps for the configured timeout while holding the writer
    // lock would block every other `vault-pm` invocation for that whole window,
    // which is the one thing a background helper must never do.
    if matches!(invocation.command, Command::ClipboardClear) {
        return match host.run_scheduled_clipboard_clear() {
            Ok(()) => CliOutput::success(""),
            Err(error) => CliOutput::failure(map_host(error)),
        };
    }
    // VLT-PM48. Five of the six agent verbs are dispatched here, before the
    // cross-process writer lock is ever considered, because none of them
    // resolves configuration or touches one vault's durable state: they only
    // reach the agent's own socket. `agent unlock` is the exception — it must
    // authenticate against a real vault before it hands the agent anything —
    // and falls through to `execute` like every other authenticated command.
    match &invocation.command {
        Command::AgentStart => return agent_result(agent::agent_start(host)),
        Command::AgentStop => return agent_result(agent::agent_stop(host)),
        Command::AgentStatus { json } => {
            return agent_result(agent::agent_status(
                host,
                invocation.selected_vault.as_ref(),
                *json,
            ))
        }
        Command::AgentLock => {
            return agent_result(agent::agent_lock(host, invocation.selected_vault.as_ref()))
        }
        Command::AgentRunForeground => return agent_result(agent::agent_run_foreground(host)),
        _ => {}
    }
    // The shell is dispatched before `execute` because `execute` acquires the
    // cross-process writer lock for the whole command. A shell must not hold
    // that lock while it waits at a prompt, and its own per-command
    // invocations acquire it one at a time.
    if matches!(invocation.command, Command::Shell) {
        return match run_shell(host, terminal, invocation.selected_vault) {
            Ok(output) => output,
            Err(error) => CliOutput::failure(error),
        };
    }
    match execute(invocation, host) {
        Ok(output) => output,
        Err(error) => CliOutput::failure(error),
    }
}

fn agent_result(result: Result<CliOutput, CliFailure>) -> CliOutput {
    match result {
        Ok(output) => output,
        Err(error) => CliOutput::failure(error),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Invocation {
    selected_vault: Option<ConfigName>,
    command: Command,
}

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Init {
        vault: ConfigName,
        storage: ConfigName,
    },
    VaultCreate {
        vault: ConfigName,
    },
    Status {
        json: bool,
    },
    /// Begin one foreground interactive session over this same grammar.
    Shell,
    /// Start the local agent as a detached background process (VLT-PM48).
    AgentStart,
    /// Ask a running agent to forget everything and stop listening.
    AgentStop,
    /// Report whether the agent is running and which vaults it retains.
    AgentStatus {
        /// Render as one machine-readable JSON line instead of text.
        json: bool,
    },
    /// Authenticate once and hand the agent this vault's passphrase to
    /// retain.
    AgentUnlock,
    /// Ask the agent to forget one vault's retained passphrase, or every
    /// vault's.
    AgentLock,
    /// The detached process `agent start` re-executes this binary as.
    ///
    /// Not a command for people, listed in [`USAGE`] anyway for the same
    /// reason `ClipboardClear` is: a closed grammar with a hidden verb in it
    /// is not a closed grammar. It opens no vault, takes no writer lock, and
    /// authenticates nothing — it only binds the agent socket and serves
    /// requests until `agent stop` or `Shutdown` ends it.
    AgentRunForeground,
    AuditEnable,
    AuditVerify,
    AuditList,
    AuditShow {
        trace_id: OperationId,
    },
    Doctor {
        unlock: bool,
    },
    /// Re-wrap the vault root key under a newly collected master passphrase.
    PassphraseRotate,
    /// Mint one password that no vault ever stores (VLT-PM44).
    ///
    /// The policy is already validated by the time this variant exists: it
    /// cannot be constructed below the entropy floor, so the ceremony never has
    /// to re-check strength after the person has been prompted.
    PasswordGenerate {
        /// The validated length, alphabet, and entropy reservation.
        policy: PasswordPolicyV1,
        /// Where the one secret this command produces is delivered.
        output: SecretOutputMode,
    },
    /// Perform the detached half of a `--copy` delivery (VLT-PM46 §2.1).
    ///
    /// This is not a command for people, and the usage text lists it anyway: a
    /// closed grammar with a secret verb in it is not a closed grammar. It is
    /// what `vault-pm` re-executes itself as, so that a clear scheduled thirty
    /// seconds out survives the exit of a one-shot process. It opens no vault,
    /// resolves no platform layout, takes no writer lock, prompts for nothing,
    /// and publishes no audit event; its parameters arrive on standard input.
    ClipboardClear,
    PortableExport {
        destination: PathBuf,
        /// VLT-PM05 §13.9 / VLT-PM17 §2 amendment. `false` is every existing
        /// invocation's unmodified behavior: one unencodable item still
        /// fails the whole export. `true` is the explicit `--best-effort`
        /// ceremony that excludes such an item instead of failing outright.
        best_effort: bool,
    },
    PortableImport {
        source: PathBuf,
    },
    /// Decode an unencrypted Bitwarden JSON export and create new items from
    /// it (VLT-PM49).
    ImportBitwarden {
        source: PathBuf,
    },
    /// Decode a header-keyed browser/LastPass-style login CSV export and
    /// create new items from it (VLT-PM49).
    ImportCsv {
        source: PathBuf,
    },
    /// Decrypt a KDBX4 (KeePass 2.x / KeePassXC) database and create new
    /// items from it (VLT-PM49 §8, closed by Amendment 2). Unlike every
    /// other `import FORMAT FILE` command, this one also prompts for the
    /// database's own master password (§8.7): a KDBX file is itself an
    /// encrypted container, not a plaintext export.
    ImportKdbx {
        source: PathBuf,
    },
    /// Decode a file containing exactly one `otpauth://totp/...` URI and
    /// create one new item from it (VLT-PM49 §5.5).
    ImportOtpauthUri {
        source: PathBuf,
    },
    /// Parses, but always fails closed with the `unsupported` exit class
    /// before opening `source` (VLT-PM49 §9): decoding a QR code *image*
    /// into its embedded `otpauth://` URI is explicitly deferred, not
    /// silently missing from the grammar -- the same pattern §8 already
    /// established for `import kdbx`.
    ImportOtpauthQr {
        source: PathBuf,
    },
    PortableRestore {
        source: PathBuf,
    },
    PortableRestoreVerify {
        source: PathBuf,
    },
    ItemAddLogin,
    ItemAddSecureNote,
    ItemAddCard,
    ItemAddApiKey,
    ItemAddDatabaseCredential,
    ItemAddTotp,
    ItemEdit {
        item_id: ItemId,
    },
    ItemDelete {
        item_id: ItemId,
    },
    ItemList,
    ItemShow {
        item_id: ItemId,
    },
    /// Store one file against one live item (VLT-PM47 §6.1).
    AttachmentAdd {
        item_id: ItemId,
        source: PathBuf,
    },
    /// List one item's attachment metadata (VLT-PM47 §6.2).
    AttachmentList {
        item_id: ItemId,
    },
    /// Write one stored attachment back out as a plaintext file (§6.3).
    ///
    /// The destination is a required argument and never defaulted from the
    /// stored name. VLT-PM47 §4.6: the name is authored by whoever attached
    /// the file, which in a synced vault need not be this person, and no code
    /// path in this product turns a stored name into a filesystem path.
    AttachmentExport {
        item_id: ItemId,
        attachment_id: AttachmentId,
        destination: PathBuf,
    },
    ItemReveal {
        item_id: ItemId,
        field: SecretFieldV1,
    },
    TotpCode {
        item_id: ItemId,
        output: SecretOutputMode,
    },
    Search {
        query: SearchQuery,
    },
    HistoryList {
        item_id: ItemId,
    },
    HistoryRestore {
        item_id: ItemId,
        revision_id: RevisionId,
    },
    ConflictList {
        item_id: ItemId,
    },
    ConflictReveal {
        item_id: ItemId,
        revision_id: RevisionId,
        field: SecretFieldV1,
    },
    ConflictChoose {
        item_id: ItemId,
        revision_id: RevisionId,
    },
    ConflictMergeLogin {
        item_id: ItemId,
        base_revision: RevisionId,
    },
    ConflictMergeSecureNote {
        item_id: ItemId,
        base_revision: RevisionId,
    },
    ConflictMergeCard {
        item_id: ItemId,
        base_revision: RevisionId,
    },
    ConflictMergeApiKey {
        item_id: ItemId,
        base_revision: RevisionId,
    },
    ConflictMergeDatabaseCredential {
        item_id: ItemId,
        base_revision: RevisionId,
    },
    ConflictMergeTotp {
        item_id: ItemId,
        base_revision: RevisionId,
    },
    ConflictMergeOpaque {
        item_id: ItemId,
        base_revision: RevisionId,
    },
    /// Register a new named storage location (VLT-PM00 §23 item 14).
    ///
    /// Does not open or touch any vault -- it only adds one `[storage.NAME]`
    /// declaration to configuration, exactly like `vault create` adds one
    /// vault. `gdrive`/`webdav`/`s3` still parse -- the closed-grammar
    /// principle VLT-PM49 §8 used for `import kdbx` -- but always fail
    /// closed with the `unsupported` exit class before touching
    /// configuration, because Phase 1B implements only the local-directory
    /// kinds (`filesystem`, `removable`).
    StorageAdd {
        name: ConfigName,
        kind: StorageKind,
        path: PathBuf,
    },
    /// List every configured named storage location.
    StorageList,
    /// Report one named storage location's reachability and, for a
    /// local-directory kind, its third-party sync-interference scan
    /// (VLT-PM00 §12, §23 item 14) and any replica health it owns as a
    /// vault's configured mirror (§19.2).
    StorageCheck {
        name: ConfigName,
    },
    /// Copy one storage's committed objects to another, then either switch
    /// the selected vault's primary storage to it or, with `--mirror`, add
    /// it as a replica alongside the existing primary (VLT-PM00 §19.1,
    /// §19.2, §23 item 14).
    StorageMigrate {
        source: ConfigName,
        target: ConfigName,
        mirror: bool,
    },
    Help,
}

/// Where a command that produces exactly one live credential delivers it.
///
/// Shared by `password generate` (VLT-PM44) and `totp code` (VLT-PM45), which
/// are the two commands in this grammar whose entire output is a secret.
///
/// There is no third arm, and in particular no "print it to standard output".
/// VLT-PM00 §14.6 makes ordinary output redacted, and a default stdout mode
/// would put a live credential into shell history, terminal scrollback, `tee`
/// pipelines, and CI logs the first time anyone redirected it. One of the two
/// below is required, which also means the delivery is never chosen on the
/// person's behalf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SecretOutputMode {
    /// Confirm on the controlling terminal, then write there and nowhere else.
    Reveal,
    /// Confirm on the controlling terminal, then write to the system clipboard
    /// and schedule a verified clear (VLT-PM46).
    ///
    /// The confirmation, the audit event, and their ordering are identical to
    /// [`Self::Reveal`]; only the final delivery differs. `--copy` is a change
    /// of channel, not a new disclosure path, and the ceremony above it is what
    /// makes that true.
    Copy,
}

struct SearchQuery(Zeroizing<String>);

impl SearchQuery {
    fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }

    fn into_zeroizing(self) -> Zeroizing<String> {
        self.0
    }
}

impl Debug for SearchQuery {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("SearchQuery(<redacted>)")
    }
}

impl PartialEq for SearchQuery {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_str() == other.0.as_str()
    }
}

impl Eq for SearchQuery {}

fn parse<I, S>(arguments: I) -> Result<Invocation, CliFailure>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut values = Vec::new();
    for value in arguments {
        match value.into().into_string() {
            Ok(value) => values.push(value),
            Err(_) => {
                for value in &mut values {
                    value.zeroize();
                }
                return Err(CliFailure::InvalidCommand);
            }
        }
    }
    let command_index = usize::from(values.first().is_some_and(|value| value == "--vault")) * 2;
    if values
        .get(command_index)
        .is_some_and(|name| name == "search")
    {
        let command = parse_search(&mut values, command_index)?;
        let selected_vault = if command_index == 2 {
            values
                .get(1)
                .cloned()
                .map(ConfigName::new)
                .transpose()
                .map_err(|_| CliFailure::InvalidCommand)?
        } else {
            None
        };
        return Ok(Invocation {
            selected_vault,
            command,
        });
    }
    let Some(name) = values.get(command_index).map(String::as_str) else {
        return Err(CliFailure::InvalidCommand);
    };
    let selected_vault = if command_index == 2 {
        Some(ConfigName::new(values[1].clone()).map_err(|_| CliFailure::InvalidCommand)?)
    } else {
        None
    };
    let tail = &values[command_index + 1..];
    let command = match name {
        "--help" | "-h" | "help" if tail.is_empty() => Ok(Command::Help),
        "init" => parse_init(tail),
        "vault" => parse_vault(tail),
        "status" => parse_status(tail),
        "shell" if tail.is_empty() => Ok(Command::Shell),
        "agent" => parse_agent(tail),
        "audit" => parse_audit(tail),
        "doctor" => parse_doctor(tail),
        "passphrase" => parse_passphrase(tail),
        "password" => parse_password(tail),
        "totp" => parse_totp(tail),
        "clipboard" => parse_clipboard(tail),
        "export" => parse_export(tail),
        "import" => parse_import(tail),
        "restore" => parse_restore(tail),
        "item" => parse_item(tail),
        "attachment" => parse_attachment(tail),
        "history" => parse_history(tail),
        "conflict" => parse_conflict(tail),
        "storage" => parse_storage(tail),
        _ => Err(CliFailure::InvalidCommand),
    }?;
    // A `--vault` selector names a target for the command to operate on.
    // `init` and `vault create` build a vault rather than opening one, `help`
    // reads nothing, `password generate` (VLT-PM44 §2.2) touches no vault at
    // all, and the three agent *lifecycle* verbs act on the agent process
    // itself rather than one vault (VLT-PM48 §6) — `agent unlock` and `agent
    // lock` are the ones that do take a selector, matching every other
    // authenticated command. `storage add`/`storage list`/`storage check`
    // (VLT-PM00 §23 item 14) join the same list for the same reason: they
    // read or extend configuration itself, not any one vault's contents —
    // `storage migrate` is the one storage verb that *does* take a selector,
    // because it names which vault's `local_store`/`remote_stores` to
    // rewrite. For the nine listed here the selector would be a statement
    // with no referent, and accepting it silently would let a person believe
    // they had aimed a command that was never aimable.
    if selected_vault.is_some()
        && matches!(
            &command,
            Command::Init { .. }
                | Command::VaultCreate { .. }
                | Command::Help
                | Command::PasswordGenerate { .. }
                | Command::ClipboardClear
                | Command::AgentStart
                | Command::AgentStop
                | Command::AgentRunForeground
                | Command::StorageAdd { .. }
                | Command::StorageList
                | Command::StorageCheck { .. }
        )
    {
        return Err(CliFailure::InvalidCommand);
    }
    if matches!(&command, Command::PortableRestore { .. }) && selected_vault.is_none() {
        return Err(CliFailure::InvalidCommand);
    }
    Ok(Invocation {
        selected_vault,
        command,
    })
}

fn parse_search(values: &mut [String], command_index: usize) -> Result<Command, CliFailure> {
    let query_index = command_index + 1;
    if values.len() != query_index + 1 || values[query_index].starts_with('-') {
        for value in values.iter_mut().skip(query_index) {
            value.zeroize();
        }
        return Err(CliFailure::InvalidCommand);
    }
    let query = core::mem::take(&mut values[query_index]);
    Ok(Command::Search {
        query: SearchQuery::new(query),
    })
}

/// Parse the `attachment` verb (VLT-PM00 §14.4).
///
/// Three shapes, and the third's destination is required rather than
/// bracketed. §14.4 originally wrote it `[PATH]`, and VLT-PM47 §2.1 removed
/// the bracket: the only available default was the stored attachment name
/// resolved against the process working directory, and that name can be
/// authored by a synchronising peer.
fn parse_attachment(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [action, item, source] if action == "add" && !source.is_empty() => {
            Ok(Command::AttachmentAdd {
                item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
                source: PathBuf::from(source),
            })
        }
        [action, item] if action == "list" => Ok(Command::AttachmentList {
            item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
        }),
        [action, item, attachment, destination]
            if action == "export" && !destination.is_empty() =>
        {
            Ok(Command::AttachmentExport {
                item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
                attachment_id: AttachmentId::from_user_string(attachment)
                    .map_err(|_| CliFailure::InvalidCommand)?,
                destination: PathBuf::from(destination),
            })
        }
        _ => Err(CliFailure::InvalidCommand),
    }
}

fn parse_vault(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [action, name] if action == "create" => Ok(Command::VaultCreate {
            vault: ConfigName::new(name.clone()).map_err(|_| CliFailure::InvalidCommand)?,
        }),
        _ => Err(CliFailure::InvalidCommand),
    }
}

/// Parse the `storage` verb (VLT-PM00 §23 item 14).
///
/// `storage add` takes a location `PATH` as a required fourth argument. §14.4
/// originally wrote the surface without one; a location cannot be defaulted
/// the way `init`'s two default names can; the same divergence VLT-PM47 §2.1
/// recorded for `attachment export`'s destination applies here.
fn parse_storage(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [action, kind, name, path] if action == "add" && !name.is_empty() && !path.is_empty() => {
            Ok(Command::StorageAdd {
                kind: StorageKind::parse(kind).map_err(|_| CliFailure::InvalidCommand)?,
                name: ConfigName::new(name.clone()).map_err(|_| CliFailure::InvalidCommand)?,
                path: PathBuf::from(path),
            })
        }
        [action] if action == "list" => Ok(Command::StorageList),
        [action, name] if action == "check" => Ok(Command::StorageCheck {
            name: ConfigName::new(name.clone()).map_err(|_| CliFailure::InvalidCommand)?,
        }),
        [action, source, target] if action == "migrate" => Ok(Command::StorageMigrate {
            source: ConfigName::new(source.clone()).map_err(|_| CliFailure::InvalidCommand)?,
            target: ConfigName::new(target.clone()).map_err(|_| CliFailure::InvalidCommand)?,
            mirror: false,
        }),
        [action, source, target, flag] if action == "migrate" && flag == "--mirror" => {
            Ok(Command::StorageMigrate {
                source: ConfigName::new(source.clone()).map_err(|_| CliFailure::InvalidCommand)?,
                target: ConfigName::new(target.clone()).map_err(|_| CliFailure::InvalidCommand)?,
                mirror: true,
            })
        }
        _ => Err(CliFailure::InvalidCommand),
    }
}

fn parse_restore(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [source] if !source.is_empty() => Ok(Command::PortableRestore {
            source: PathBuf::from(source),
        }),
        [action, source] if action == "verify" && !source.is_empty() => {
            Ok(Command::PortableRestoreVerify {
                source: PathBuf::from(source),
            })
        }
        _ => Err(CliFailure::InvalidCommand),
    }
}

/// Parse the `import` verb (VLT-PM49 §3, extended by §5.5/§9).
///
/// V1 requires an explicit format keyword -- `portable`, `bitwarden`,
/// `csv`, `kdbx`, `otpauth-uri`, or `otpauth-qr` -- rather than letting
/// one format own the bare `import FILE` form VLT-PM18 originally
/// specified. `kdbx` and `otpauth-qr` still parse (VLT-PM49 §8, §9): the
/// grammar names every format VLT-PM00 §14.4 documents, and a format
/// missing from `--help` with no explanation is worse than one that
/// always answers `unsupported`.
fn parse_import(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [format, source] if !source.is_empty() && format == "portable" => {
            Ok(Command::PortableImport {
                source: PathBuf::from(source),
            })
        }
        [format, source] if !source.is_empty() && format == "bitwarden" => {
            Ok(Command::ImportBitwarden {
                source: PathBuf::from(source),
            })
        }
        [format, source] if !source.is_empty() && format == "csv" => Ok(Command::ImportCsv {
            source: PathBuf::from(source),
        }),
        [format, source] if !source.is_empty() && format == "kdbx" => Ok(Command::ImportKdbx {
            source: PathBuf::from(source),
        }),
        [format, source] if !source.is_empty() && format == "otpauth-uri" => {
            Ok(Command::ImportOtpauthUri {
                source: PathBuf::from(source),
            })
        }
        [format, source] if !source.is_empty() && format == "otpauth-qr" => {
            Ok(Command::ImportOtpauthQr {
                source: PathBuf::from(source),
            })
        }
        _ => Err(CliFailure::InvalidCommand),
    }
}

/// Parse the `export` noun.
///
/// | Input | Result |
/// |---|---|
/// | `export backup.vpm` | `PortableExport { best_effort: false }` |
/// | `export backup.vpm --best-effort` | `PortableExport { best_effort: true }` |
/// | `export` | invalid; no destination |
/// | `export backup.vpm extra` | invalid; one positional, one optional flag |
/// | `export --best-effort backup.vpm` | invalid; the flag is closed to this
///   one fixed position, matching `item show ITEM [--field FIELD]`'s own
///   flags-after-positional order elsewhere in this grammar |
/// | `export backup.vpm --jumble` | matches no arm |
fn parse_export(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [destination] if !destination.is_empty() => Ok(Command::PortableExport {
            destination: PathBuf::from(destination),
            best_effort: false,
        }),
        [destination, flag] if !destination.is_empty() && flag == "--best-effort" => {
            Ok(Command::PortableExport {
                destination: PathBuf::from(destination),
                best_effort: true,
            })
        }
        _ => Err(CliFailure::InvalidCommand),
    }
}

fn parse_audit(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [action] if action == "enable" => Ok(Command::AuditEnable),
        [action] if action == "verify" => Ok(Command::AuditVerify),
        [action] if action == "list" => Ok(Command::AuditList),
        [action, trace] if action == "show" => Ok(Command::AuditShow {
            trace_id: OperationId::from_user_string(trace)
                .map_err(|_| CliFailure::InvalidCommand)?,
        }),
        _ => Err(CliFailure::InvalidCommand),
    }
}

fn parse_history(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [action, item] if action == "list" => Ok(Command::HistoryList {
            item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
        }),
        [action, item, revision] if action == "restore" => Ok(Command::HistoryRestore {
            item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
            revision_id: RevisionId::from_user_string(revision)
                .map_err(|_| CliFailure::InvalidCommand)?,
        }),
        _ => Err(CliFailure::InvalidCommand),
    }
}

fn parse_conflict(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [action, item] if action == "list" => Ok(Command::ConflictList {
            item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
        }),
        [action, item, revision, field] if action == "reveal" => Ok(Command::ConflictReveal {
            item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
            revision_id: RevisionId::from_user_string(revision)
                .map_err(|_| CliFailure::InvalidCommand)?,
            field: parse_secret_field(field)?,
        }),
        [action, item, revision] if action == "choose" => Ok(Command::ConflictChoose {
            item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
            revision_id: RevisionId::from_user_string(revision)
                .map_err(|_| CliFailure::InvalidCommand)?,
        }),
        [action, kind, item, revision] if action == "merge" && kind == "login" => {
            Ok(Command::ConflictMergeLogin {
                item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
                base_revision: RevisionId::from_user_string(revision)
                    .map_err(|_| CliFailure::InvalidCommand)?,
            })
        }
        [action, kind, item, revision] if action == "merge" && kind == "secure-note" => {
            Ok(Command::ConflictMergeSecureNote {
                item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
                base_revision: RevisionId::from_user_string(revision)
                    .map_err(|_| CliFailure::InvalidCommand)?,
            })
        }
        [action, kind, item, revision] if action == "merge" && kind == "card" => {
            Ok(Command::ConflictMergeCard {
                item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
                base_revision: RevisionId::from_user_string(revision)
                    .map_err(|_| CliFailure::InvalidCommand)?,
            })
        }
        [action, kind, item, revision] if action == "merge" && kind == "api-key" => {
            Ok(Command::ConflictMergeApiKey {
                item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
                base_revision: RevisionId::from_user_string(revision)
                    .map_err(|_| CliFailure::InvalidCommand)?,
            })
        }
        [action, kind, item, revision] if action == "merge" && kind == "database-credential" => {
            Ok(Command::ConflictMergeDatabaseCredential {
                item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
                base_revision: RevisionId::from_user_string(revision)
                    .map_err(|_| CliFailure::InvalidCommand)?,
            })
        }
        [action, kind, item, revision] if action == "merge" && kind == "totp" => {
            Ok(Command::ConflictMergeTotp {
                item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
                base_revision: RevisionId::from_user_string(revision)
                    .map_err(|_| CliFailure::InvalidCommand)?,
            })
        }
        [action, kind, item, revision] if action == "merge" && kind == "opaque" => {
            Ok(Command::ConflictMergeOpaque {
                item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
                base_revision: RevisionId::from_user_string(revision)
                    .map_err(|_| CliFailure::InvalidCommand)?,
            })
        }
        _ => Err(CliFailure::InvalidCommand),
    }
}

fn parse_item(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [action, kind] if action == "add" && kind == "login" => Ok(Command::ItemAddLogin),
        [action, kind] if action == "add" && kind == "secure-note" => {
            Ok(Command::ItemAddSecureNote)
        }
        [action, kind] if action == "add" && kind == "card" => Ok(Command::ItemAddCard),
        [action, kind] if action == "add" && kind == "api-key" => Ok(Command::ItemAddApiKey),
        [action, kind] if action == "add" && kind == "database-credential" => {
            Ok(Command::ItemAddDatabaseCredential)
        }
        [action, kind] if action == "add" && kind == "totp" => Ok(Command::ItemAddTotp),
        [action, item] if action == "edit" => Ok(Command::ItemEdit {
            item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
        }),
        [action, item] if action == "delete" => Ok(Command::ItemDelete {
            item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
        }),
        [action] if action == "list" => Ok(Command::ItemList),
        [action, item] if action == "show" => Ok(Command::ItemShow {
            item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
        }),
        [action, item, field] if action == "reveal" => Ok(Command::ItemReveal {
            item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
            field: parse_secret_field(field)?,
        }),
        _ => Err(CliFailure::InvalidCommand),
    }
}

fn parse_secret_field(value: &str) -> Result<SecretFieldV1, CliFailure> {
    match value {
        "login-password" => Ok(SecretFieldV1::LoginPassword),
        "login-notes" => Ok(SecretFieldV1::LoginNotes),
        "secure-note-body" => Ok(SecretFieldV1::SecureNoteBody),
        "card-number" => Ok(SecretFieldV1::CardNumber),
        "card-cvv" => Ok(SecretFieldV1::CardCvv),
        "api-key-token" => Ok(SecretFieldV1::ApiKeyToken),
        "database-password" => Ok(SecretFieldV1::DatabasePassword),
        "totp-secret" => Ok(SecretFieldV1::TotpSecret),
        _ => Err(CliFailure::InvalidCommand),
    }
}

fn parse_init(arguments: &[String]) -> Result<Command, CliFailure> {
    let mut vault = None;
    let mut storage = None;
    let mut index = 0;
    while index < arguments.len() {
        let destination = match arguments[index].as_str() {
            "--vault" if vault.is_none() => &mut vault,
            "--storage" if storage.is_none() => &mut storage,
            _ => return Err(CliFailure::InvalidCommand),
        };
        let value = arguments.get(index + 1).ok_or(CliFailure::InvalidCommand)?;
        *destination =
            Some(ConfigName::new(value.clone()).map_err(|_| CliFailure::InvalidCommand)?);
        index += 2;
    }
    Ok(Command::Init {
        vault: vault.unwrap_or(ConfigName::new(DEFAULT_VAULT_NAME).expect("fixed valid name")),
        storage: storage
            .unwrap_or(ConfigName::new(DEFAULT_STORAGE_NAME).expect("fixed valid name")),
    })
}

fn parse_status(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [] => Ok(Command::Status { json: false }),
        [argument] if argument == "--json" => Ok(Command::Status { json: true }),
        _ => Err(CliFailure::InvalidCommand),
    }
}

fn parse_doctor(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [] => Ok(Command::Doctor { unlock: false }),
        [argument] if argument == "--unlock" => Ok(Command::Doctor { unlock: true }),
        _ => Err(CliFailure::InvalidCommand),
    }
}

/// Parse the `agent` noun (VLT-PM48).
///
/// `status` is the only verb with a flag; every other verb takes no
/// arguments at all, for the same reason `passphrase rotate` does not: none
/// of them ever needs to accept a secret, a path, or a policy on argv.
fn parse_agent(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [action] if action == "start" => Ok(Command::AgentStart),
        [action] if action == "stop" => Ok(Command::AgentStop),
        [action] if action == "status" => Ok(Command::AgentStatus { json: false }),
        [action, flag] if action == "status" && flag == "--json" => {
            Ok(Command::AgentStatus { json: true })
        }
        [action] if action == "unlock" => Ok(Command::AgentUnlock),
        [action] if action == "lock" => Ok(Command::AgentLock),
        [action] if action == "run-foreground" => Ok(Command::AgentRunForeground),
        _ => Err(CliFailure::InvalidCommand),
    }
}

/// Parse the `passphrase` noun.
///
/// `rotate` is the only verb, and it takes no arguments at all: VLT-PM00 §14.5
/// forbids a passphrase reaching this process through argv, an environment
/// variable, command history, a URL, or config, and a flag that named a file or
/// a policy would be the first step toward one that named a secret.
fn parse_passphrase(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [verb] if verb == "rotate" => Ok(Command::PassphraseRotate),
        _ => Err(CliFailure::InvalidCommand),
    }
}

/// Whether a verb refuses the leading `--vault` selector because it opens no
/// vault.
///
/// The interactive shell binds one vault at session start and prefixes every
/// delegated command with that selector, so it has to ask. `password generate`
/// is the only verb in the grammar that a session can usefully run and that
/// takes no target: it mints a value and hands it to the terminal, consulting
/// neither the retained authenticator nor the bound vault. Refusing the verb in
/// the shell instead would have been the smaller change and the worse one — a
/// generator is exactly the thing you reach for mid-session, while adding a
/// vault name to a command that ignores it would be a decoration that reads as
/// a fact.
pub(crate) fn takes_no_vault_selector(verb: &str) -> bool {
    verb == "password"
}

/// Parse the `password` noun.
///
/// `generate` is the only verb, and this is the crate's one real flag parser.
/// Every other command's arguments are positional or a single boolean, so they
/// are matched as exhaustive slice patterns; a policy is genuinely a set of
/// independent options and needs a loop.
///
/// The loop's structure carries three rules at once, and all three come out of
/// the `_` arm:
///
/// | Input | Why it fails |
/// |---|---|
/// | `--jumble` | matches no arm |
/// | `--reveal --copy` | the second output mode finds `output` already set |
/// | `--no-digits --no-digits` | the second one finds `digits` already cleared |
/// | `--length` at the end | there is no following value to take |
/// | `--length=24` | `--length=24` is one token and matches no arm |
///
/// Duplicate rejection needs no bookkeeping flags because the state being built
/// *is* the record: a class starts selected and can only be cleared once, and
/// an output mode starts absent and can only be set once. There is nowhere for
/// a second occurrence to go.
///
/// Validation deliberately happens here, at parse time, rather than in the
/// ceremony. A policy below the entropy floor is a malformed request, not a
/// runtime failure, and finding out before the confirmation prompt means an
/// under-strength request costs the person no terminal interaction and this
/// process no randomness.
fn parse_password(arguments: &[String]) -> Result<Command, CliFailure> {
    let Some((verb, flags)) = arguments.split_first() else {
        return Err(CliFailure::InvalidCommand);
    };
    if verb != "generate" {
        return Err(CliFailure::InvalidCommand);
    }
    let mut length: Option<usize> = None;
    let mut classes = CharacterClassesV1::all();
    let mut exclude_ambiguous = false;
    let mut output: Option<SecretOutputMode> = None;
    let mut index = 0;
    while index < flags.len() {
        match flags[index].as_str() {
            "--length" if length.is_none() => {
                let value = flags.get(index + 1).ok_or(CliFailure::InvalidCommand)?;
                length = Some(parse_password_length(value)?);
                index += 2;
                continue;
            }
            "--no-lowercase" if classes.lowercase => classes.lowercase = false,
            "--no-uppercase" if classes.uppercase => classes.uppercase = false,
            "--no-digits" if classes.digits => classes.digits = false,
            "--no-symbols" if classes.symbols => classes.symbols = false,
            "--exclude-ambiguous" if !exclude_ambiguous => exclude_ambiguous = true,
            "--reveal" if output.is_none() => output = Some(SecretOutputMode::Reveal),
            "--copy" if output.is_none() => output = Some(SecretOutputMode::Copy),
            _ => return Err(CliFailure::InvalidCommand),
        }
        index += 1;
    }
    let output = output.ok_or(CliFailure::InvalidCommand)?;
    let policy = PasswordPolicyV1::new(
        length.unwrap_or(DEFAULT_PASSWORD_LENGTH),
        classes,
        exclude_ambiguous,
    )
    .map_err(map_password_policy)?;
    Ok(Command::PasswordGenerate { policy, output })
}

/// Parse the `totp` noun.
///
/// `code` is the only verb, and the shape is fixed at exactly three tokens:
/// `code ITEM (--reveal|--copy)`. That is short enough to match as a slice
/// pattern rather than through a flag loop, and matching it exhaustively is
/// what makes every near-miss below fall out for free:
///
/// | Input | Why it fails |
/// |---|---|
/// | `totp code ABC` | no output flag; the delivery is never defaulted |
/// | `totp code ABC --reveal --copy` | four tokens, no arm |
/// | `totp code ABC --reveal --reveal` | four tokens, no arm |
/// | `totp code --reveal` | `--reveal` is not a canonical item selector |
/// | `totp code abc --reveal` | lowercase; `ItemId::from_user_string` refuses |
/// | `totp show ABC --reveal` | the verb is closed |
/// | `totp code ABC --json` | matches no output flag |
///
/// The output flag is required rather than defaulted for the reason VLT-PM44 §2
/// gave for the generator and VLT-PM45 §2.2 repeats: the interesting half of
/// this command's output is a live second factor, and a default that printed it
/// would put it into shell history the first time anyone redirected the command.
/// Parse the `clipboard` noun.
///
/// Exactly `clipboard clear`, and nothing else. There is no delay flag, no
/// salt flag, and no digest flag — not as an omission but as the point: those
/// three values are precisely what must never appear in an argument vector,
/// since `ps` and `/proc/<pid>/cmdline` publish one process's arguments to
/// every account on the machine. They arrive on standard input instead
/// (VLT-PM46 §2.2).
///
/// | Input | Result |
/// |---|---|
/// | `clipboard clear` | the command |
/// | `clipboard clear 30` | invalid; there are no parameters here |
/// | `clipboard` | invalid |
/// | `clipboard wipe` | invalid; the verb is closed |
/// | `--vault work clipboard clear` | invalid; it opens no vault |
fn parse_clipboard(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [action] if action == "clear" => Ok(Command::ClipboardClear),
        _ => Err(CliFailure::InvalidCommand),
    }
}

fn parse_totp(arguments: &[String]) -> Result<Command, CliFailure> {
    match arguments {
        [action, item, flag] if action == "code" => Ok(Command::TotpCode {
            item_id: ItemId::from_user_string(item).map_err(|_| CliFailure::InvalidCommand)?,
            output: match flag.as_str() {
                "--reveal" => SecretOutputMode::Reveal,
                "--copy" => SecretOutputMode::Copy,
                _ => return Err(CliFailure::InvalidCommand),
            },
        }),
        _ => Err(CliFailure::InvalidCommand),
    }
}

/// Read the one number this grammar accepts.
///
/// One to three ASCII decimal digits, no sign, no separator, no whitespace, no
/// leading zero. `str::parse` alone would accept `+24`, `24 ` on some inputs,
/// and `007`, and a grammar with two spellings of one number is a grammar where
/// a typo can silently mean something else. The range itself is checked by
/// `PasswordPolicyV1::new`, so this function's only job is the spelling.
fn parse_password_length(value: &str) -> Result<usize, CliFailure> {
    let digits = value.as_bytes();
    if digits.is_empty()
        || digits.len() > 3
        || !digits.iter().all(u8::is_ascii_digit)
        || (digits.len() > 1 && digits[0] == b'0')
    {
        return Err(CliFailure::InvalidCommand);
    }
    value.parse().map_err(|_| CliFailure::InvalidCommand)
}

/// Mint one password and deliver it to the controlling terminal.
///
/// The order of the four steps below is the contract from VLT-PM44 §5, not an
/// implementation detail.
///
/// **Clipboard availability is checked *first*, before any prompt.** This is
/// the position VLT-PM44 §2.3's blanket `--copy` refusal used to occupy, kept
/// for the same reason and with a narrower condition: a person who asked for a
/// delivery this host cannot perform should be told immediately, not after
/// confirming a reveal they did not ask for. Only the condition changed, from
/// "always" to "when this host has no clipboard" (VLT-PM46 §3.2).
///
/// The clear delay is the **product default**, not a configured value, and
/// that is forced by this command's own contract rather than chosen: §1 above
/// says it resolves no platform layout and works where `init` has never run, so
/// there is no config file it is allowed to open. VLT-PM46 §6 records the
/// consequence — a person who configured 120 seconds for their vault gets 30
/// for a generated password.
///
/// Confirmation comes *before* generation. VLT-PM00 §14.6 requires an
/// interactive confirmation before any reveal, and putting it first buys a
/// property `item reveal` cannot have: on refusal no password is ever created,
/// so there is no secret to wipe because none existed. Unlike a stored-secret
/// reveal there is no audit event that must be published before the answer is
/// known, so nothing forces the other order.
///
/// The randomness is reserved in one call, from the operating-system CSPRNG by
/// way of [`CliHost::fill_entropy`], and both the reserve and the password live
/// in wipe-on-drop buffers for their whole lifetime. The password is borrowed
/// for the terminal write and never copied into [`CliOutput`], so ordinary
/// standard output and standard error are empty on success.
fn password_generate(
    host: &dyn CliHost,
    policy: &PasswordPolicyV1,
    output: SecretOutputMode,
) -> Result<CliOutput, CliFailure> {
    if matches!(output, SecretOutputMode::Copy) {
        host.ensure_clipboard_available().map_err(map_host)?;
    }
    let confirmed = match output {
        SecretOutputMode::Reveal => host.confirm_secret_reveal(),
        SecretOutputMode::Copy => host.confirm_secret_copy(),
    }
    .map_err(map_host)?;
    if !confirmed {
        return Err(CliFailure::InvalidCommand);
    }
    let mut reserve = Zeroizing::new(vec![0_u8; policy.required_entropy_bytes()]);
    host.fill_entropy(reserve.as_mut_slice())
        .map_err(map_host)?;
    let password = generate_password(policy, &reserve).map_err(map_password_policy)?;
    deliver_one_secret(
        host,
        output,
        password.as_str(),
        DEFAULT_CLIPBOARD_CLEAR_SECONDS,
    )?;
    Ok(CliOutput::success(""))
}

/// Hand one already-authorized secret to the channel the person chose.
///
/// This function is the *entire* difference between `--reveal` and `--copy`.
/// Everything above it — grammar, unlock, confirmation, audit publication — has
/// already happened identically for both, which is what makes `--copy` a change
/// of channel rather than a second, quieter way to get a secret out.
fn deliver_one_secret(
    host: &dyn CliHost,
    output: SecretOutputMode,
    value: &str,
    clear_after_seconds: u32,
) -> Result<(), CliFailure> {
    match output {
        SecretOutputMode::Reveal => host.write_revealed_text(value),
        SecretOutputMode::Copy => host.copy_revealed_text(value, clear_after_seconds),
    }
    .map_err(map_host)
}

fn execute(invocation: Invocation, host: &dyn CliHost) -> Result<CliOutput, CliFailure> {
    let paths = host.paths().map_err(map_host)?;
    let prepared = paths.prepare().map_err(map_local_host)?;
    let writer = prepared.try_acquire_writer().map_err(map_local_host)?;
    let Invocation {
        selected_vault,
        command,
    } = invocation;
    let selected_vault = selected_vault.as_ref();

    // VLT-PM42 §6. A repair nobody mentions is indistinguishable from no
    // repair, so the composition root watches the durable lifecycle state
    // across the command it is about to run: once before, and — only if that
    // reading found something repairable — once after. Both readings happen
    // inside the cross-process writer lock the command already holds, which is
    // what makes the inference sound: no other local writer can move the state
    // between them, so `RecoveryRequired` before and `Locked` after means
    // *this* command finished an interrupted publication.
    // `observed_a_repair` below states the whole rule, including the rows that
    // must stay quiet.
    let before = observed_vault_state(prepared.paths(), &writer, selected_vault);
    let result = dispatch(command, host, prepared.paths(), &writer, selected_vault);
    // VLT-PM48. A `Locked` result means whatever passphrase this command used
    // was rejected — including, possibly, one an unlocked agent supplied
    // opportunistically (`agent::passphrase_for`). Forgetting it now is the
    // same self-heal `ShellSession`'s own dispatch performs in-process
    // (VLT-PM40 §3.4 rule 2): without it, a stale cached value (for example
    // after an out-of-band passphrase rotation on another device) would keep
    // being tried, and keep failing, until its idle bound expired on its own.
    // Best effort and unconditional: this runs whether or not the agent was
    // actually the source of the passphrase, and whether or not one is even
    // running — both are harmless no-ops.
    if matches!(&result, Ok(output) if output.exit_code() == ExitCode::Locked) {
        best_effort_forget_agent_cache(prepared.paths(), &writer, selected_vault);
    }
    // The second reading is taken only when the first one found something that
    // could be repaired, and that condition is load-bearing rather than an
    // optimization. `LocalStateStore::load` initializes its backend, and a
    // backend initialization is itself a durable step — one VLT-PM41's ledger
    // names and kills processes at. Reading unconditionally would therefore
    // append durable writes *after* every ceremony's own last one, making
    // "the portable-export artifact is the last thing this command makes
    // durable" false. An observation about a command must not move the command.
    let after = if matches!(before, Some(VaultStatusStateV1::RecoveryRequired)) {
        observed_vault_state(prepared.paths(), &writer, selected_vault)
    } else {
        None
    };
    if !observed_a_repair(before, after) {
        return result;
    }
    // The notice is attached to a failed command too. A repair that happened
    // is worth saying even when the verb that triggered it went on to report
    // `not found`, and rendering the failure here produces exactly the output
    // the caller would have rendered from the error.
    Ok(match result {
        Ok(output) => output.with_recovery_notice(),
        Err(error) => CliOutput::failure(error).with_recovery_notice(),
    })
}

/// Resolve the vault a `Locked` command was aimed at, and tell the agent to
/// forget its cached passphrase. Every failure is swallowed: reading
/// configuration again to name a vault for a cleanup step must never turn a
/// command's own (already-rendered) `Locked` result into a different failure.
fn best_effort_forget_agent_cache(
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) {
    let Ok(Some(exact_config)) = writer.load_config() else {
        return;
    };
    let Ok(config) = decode_config(&exact_config) else {
        return;
    };
    let vault_name = selected_vault
        .cloned()
        .unwrap_or_else(|| config.default_vault().clone());
    agent::forget_cached_passphrase_on_rejection(paths, &vault_name);
}

/// Whether two observations prove *this* command finished an interrupted
/// publication.
///
/// The whole truth table, because the interesting cases are the ones that must
/// stay quiet:
///
/// | before | after | repair announced | why |
/// |---|---|---|---|
/// | `RecoveryRequired` | `Locked` | **yes** | the journal was replayed and the owner state is `Active`, and only this command held the writer lock |
/// | `RecoveryRequired` | `RecoveryRequired` | no | still wedged; nothing was finished |
/// | `RecoveryRequired` | `None` | no | the observation could not be taken, which is not evidence of anything |
/// | `RecoveryRequired` | `Absent` or `Prepared` | no | not a repair — owner state went missing or backwards |
/// | anything else | anything | no | there was nothing to repair |
///
/// Two rows are worth stating out loud.
///
/// `None` means the state could not be read — an owner-state file that just
/// became unreadable, a store that went away mid-command. `None` is not
/// `RecoveryRequired`, which makes "the state is no longer `RecoveryRequired`"
/// perfectly true and completely uninformative; believing it would announce a
/// repair on a vault that is still wedged, precisely the false claim
/// [`observed_vault_state`] exists to avoid.
///
/// `Absent` and `Prepared` are named rather than lumped into "anything else"
/// for the same reason. Neither is reachable today — the owner-state store
/// exposes no delete, and both `PreparedInit` writers demand absence — but if
/// one ever appeared it would mean the owner state was lost or rolled back, and
/// calling that "recovered an interrupted write" would be a worse lie than
/// saying nothing. `Unlocked` cannot appear either, since the observation
/// always builds a fresh locked handle. So the affirmative row names the one
/// state a completed repair actually leaves behind.
const fn observed_a_repair(
    before: Option<VaultStatusStateV1>,
    after: Option<VaultStatusStateV1>,
) -> bool {
    matches!(before, Some(VaultStatusStateV1::RecoveryRequired))
        && matches!(after, Some(VaultStatusStateV1::Locked))
}

/// Read the durable lifecycle state of the vault this invocation targets.
///
/// Deliberately total, and deliberately silent about why it failed: this
/// observation exists only to decide whether one sentence is added to standard
/// error, so every difficulty — no configuration yet, a selector naming a vault
/// that does not exist, an unreadable owner-state file — must degrade to
/// `None`, "say nothing", rather than change what the command itself reports.
///
/// `None` therefore biases the notice toward silence. That is the safe
/// direction: a missing notice loses a courtesy, while a wrong one would be a
/// false claim about a person's vault. The caller must honour that bias in
/// *both* observations — see [`execute`], where an unobservable after-state is
/// treated as "say nothing" rather than as "no longer recovery required".
///
/// # This is an observation, not a pure one
///
/// Reading owner state is not free of effect. `LocalStateStore::load`
/// initializes its backend first, and `FsStorageBackend::initialize` creates
/// missing roots and sweeps stranded temporaries — so this function *writes*,
/// idempotently, inside the writer lock the command already holds. Under the
/// `crash-injection` feature that initialization is a named durable step the
/// VLT-PM41 drill counts and kills processes at, which is why [`execute`] takes
/// the second reading only when the first found something to repair.
fn observed_vault_state(
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Option<VaultStatusStateV1> {
    let exact_config = writer.load_config().ok()??;
    let config = decode_config(&exact_config).ok()?;
    let vault = configured_vault(paths, &config, selected_vault).ok()?;
    let locator = application_locator(vault.locator());
    let application_store = application_store(paths);
    VaultAccessV1::locked(locator)
        .status(&application_store)
        .ok()
        .map(|report| report.state())
}

fn dispatch(
    command: Command,
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<CliOutput, CliFailure> {
    match command {
        Command::Init { vault, storage } => init(host, paths, writer, vault, storage),
        Command::VaultCreate { vault } => vault_create(host, paths, writer, vault),
        Command::Status { json } => status(paths, writer, selected_vault, json),
        Command::AuditEnable => audit_enable(host, paths, writer, selected_vault),
        Command::AuditVerify => audit_verify(host, paths, writer, selected_vault),
        Command::AuditList => audit_list(host, paths, writer, selected_vault),
        Command::AuditShow { trace_id } => {
            audit_show(host, paths, writer, selected_vault, trace_id)
        }
        Command::Doctor { unlock } => doctor(host, paths, writer, selected_vault, unlock),
        Command::PassphraseRotate => passphrase_rotate(host, paths, writer, selected_vault),
        Command::AgentUnlock => agent::agent_unlock(host, paths, writer, selected_vault),
        Command::PortableExport {
            destination,
            best_effort,
        } => portable_export(
            host,
            paths,
            writer,
            selected_vault,
            &destination,
            best_effort,
        ),
        Command::PortableImport { source } => {
            portable_import(host, paths, writer, selected_vault, &source)
        }
        Command::ImportBitwarden { source } => import_external(
            host,
            paths,
            writer,
            selected_vault,
            &source,
            &BitwardenJsonImporter,
        ),
        Command::ImportCsv { source } => import_external(
            host,
            paths,
            writer,
            selected_vault,
            &source,
            &CsvLoginImporter,
        ),
        Command::ImportKdbx { source } => {
            import_kdbx(host, paths, writer, selected_vault, &source)
        }
        Command::ImportOtpauthUri { source } => import_external(
            host,
            paths,
            writer,
            selected_vault,
            &source,
            &OtpauthUriImporter,
        ),
        // VLT-PM49 §9: always fails closed before opening `source`. Turning
        // a QR code *image* into its embedded `otpauth://` URI text is
        // explicitly deferred -- the URI-file half of this feature
        // (`import otpauth-uri`, immediately above) ships in this slice.
        Command::ImportOtpauthQr { source: _ } => Err(CliFailure::Unsupported),
        Command::PortableRestore { source } => {
            portable_restore(host, paths, writer, selected_vault, &source)
        }
        Command::PortableRestoreVerify { source } => {
            portable_restore_verify(host, paths, writer, selected_vault, &source)
        }
        Command::ItemAddLogin => item_add_login(host, paths, writer, selected_vault),
        Command::ItemAddSecureNote => item_add_secure_note(host, paths, writer, selected_vault),
        Command::ItemAddCard => item_add_card(host, paths, writer, selected_vault),
        Command::ItemAddApiKey => item_add_api_key(host, paths, writer, selected_vault),
        Command::ItemAddDatabaseCredential => {
            item_add_database_credential(host, paths, writer, selected_vault)
        }
        Command::ItemAddTotp => item_add_totp(host, paths, writer, selected_vault),
        Command::ItemEdit { item_id } => {
            item_edit_login(host, paths, writer, selected_vault, item_id)
        }
        Command::ItemDelete { item_id } => {
            item_delete(host, paths, writer, selected_vault, item_id)
        }
        Command::ItemList => item_list(host, paths, writer, selected_vault),
        Command::ItemShow { item_id } => item_show(host, paths, writer, selected_vault, item_id),
        Command::AttachmentAdd { item_id, source } => {
            attachment_add(host, paths, writer, selected_vault, item_id, &source)
        }
        Command::AttachmentList { item_id } => {
            attachment_list(host, paths, writer, selected_vault, item_id)
        }
        Command::AttachmentExport {
            item_id,
            attachment_id,
            destination,
        } => attachment_export(
            host,
            paths,
            writer,
            selected_vault,
            item_id,
            attachment_id,
            &destination,
        ),
        Command::ItemReveal { item_id, field } => {
            item_reveal(host, paths, writer, selected_vault, item_id, field)
        }
        Command::TotpCode { item_id, output } => {
            totp_code(host, paths, writer, selected_vault, item_id, output)
        }
        Command::Search { query } => item_search(host, paths, writer, selected_vault, query),
        Command::HistoryList { item_id } => {
            history_list(host, paths, writer, selected_vault, item_id)
        }
        Command::HistoryRestore {
            item_id,
            revision_id,
        } => history_restore(host, paths, writer, selected_vault, item_id, revision_id),
        Command::ConflictList { item_id } => {
            conflict_list(host, paths, writer, selected_vault, item_id)
        }
        Command::ConflictReveal {
            item_id,
            revision_id,
            field,
        } => conflict_reveal(
            host,
            paths,
            writer,
            selected_vault,
            item_id,
            revision_id,
            field,
        ),
        Command::ConflictChoose {
            item_id,
            revision_id,
        } => conflict_choose(host, paths, writer, selected_vault, item_id, revision_id),
        Command::ConflictMergeLogin {
            item_id,
            base_revision,
        } => conflict_merge_login(host, paths, writer, selected_vault, item_id, base_revision),
        Command::ConflictMergeSecureNote {
            item_id,
            base_revision,
        } => {
            conflict_merge_secure_note(host, paths, writer, selected_vault, item_id, base_revision)
        }
        Command::ConflictMergeCard {
            item_id,
            base_revision,
        } => conflict_merge_card(host, paths, writer, selected_vault, item_id, base_revision),
        Command::ConflictMergeApiKey {
            item_id,
            base_revision,
        } => conflict_merge_api_key(host, paths, writer, selected_vault, item_id, base_revision),
        Command::ConflictMergeDatabaseCredential {
            item_id,
            base_revision,
        } => conflict_merge_database_credential(
            host,
            paths,
            writer,
            selected_vault,
            item_id,
            base_revision,
        ),
        Command::ConflictMergeTotp {
            item_id,
            base_revision,
        } => conflict_merge_totp(host, paths, writer, selected_vault, item_id, base_revision),
        Command::ConflictMergeOpaque {
            item_id,
            base_revision,
        } => conflict_merge_opaque(host, paths, writer, selected_vault, item_id, base_revision),
        Command::StorageAdd { name, kind, path } => storage_add(writer, name, kind, path),
        Command::StorageList => storage_list(writer),
        Command::StorageCheck { name } => storage_check(writer, name),
        Command::StorageMigrate {
            source,
            target,
            mirror,
        } => storage_migrate(host, paths, writer, selected_vault, source, target, mirror),
        Command::Help
        | Command::Shell
        | Command::PasswordGenerate { .. }
        | Command::ClipboardClear
        | Command::AgentStart
        | Command::AgentStop
        | Command::AgentStatus { .. }
        | Command::AgentLock
        | Command::AgentRunForeground => {
            unreachable!(
                "help, shell, password generate, clipboard clear, and every agent verb but \
                 `agent unlock` return before writer acquisition"
            )
        }
    }
}

/// One unlocked vault, plus the policy values the ceremony above it may need.
///
/// `clipboard_clear_seconds` is carried here rather than re-read at delivery
/// time because the config was already loaded and the selected vault already
/// resolved to get this far. Loading it a second time would be a second durable
/// read inside a command whose durable-write ordering VLT-PM41 pins down, and
/// an observation about a command must not move the command.
struct AuthenticatedAccess {
    access: VaultAccessV1,
    store: StorageCoreApplicationStore<LocalBackend>,
    clipboard_clear_seconds: u32,
}

/// Unlock and return only what the twenty-nine existing call sites want.
///
/// A thin wrapper over [`open_authenticated_access`] so that adding a policy
/// value to the opened result did not become a twenty-nine-file edit.
fn authenticated_access(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<(VaultAccessV1, StorageCoreApplicationStore<LocalBackend>), CliFailure> {
    let opened = open_authenticated_access(host, paths, writer, selected_vault)?;
    Ok((opened.access, opened.store))
}

fn open_authenticated_access(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<AuthenticatedAccess, CliFailure> {
    let exact_config = writer
        .load_config()
        .map_err(map_local_host)?
        .ok_or(CliFailure::InvalidCommand)?;
    let config = decode_config(&exact_config)?;
    let vault = configured_vault(paths, &config, selected_vault)?;
    let clipboard_clear_seconds = vault.clipboard_clear_seconds();
    let locator = application_locator(vault.locator());
    let application_store = application_store(paths);
    let repository_factory = configured_repository_factory(&config, vault)?;
    let mut access = VaultAccessV1::locked(locator);
    // VLT-PM48. Every authenticated command funnels its passphrase collection
    // through this one function, so this is the single place that makes the
    // running agent's cached passphrase reach the whole grammar: a running,
    // unlocked agent skips the prompt below; anything else falls back to it
    // unchanged.
    let vault_name = selected_vault
        .cloned()
        .unwrap_or_else(|| config.default_vault().clone());
    let passphrase = agent::passphrase_for(host, paths, &vault_name).map_err(map_host)?;
    // VLT-PM42. A process killed inside a mutation publication leaves an exact
    // journal that this open finishes with the passphrase it just collected.
    // Before that, every command on this path answered a crash with exit 2
    // `invalid command` — telling a person their command was wrong about a
    // vault that was intact and one replay from healthy.
    access
        .unlock_recovering_pending_publication(
            passphrase,
            &application_store,
            &application_store,
            &repository_factory,
        )
        .map_err(map_application)?;
    Ok(AuthenticatedAccess {
        access,
        store: application_store,
        clipboard_clear_seconds,
    })
}

fn audited_access_inputs(
    host: &dyn CliHost,
) -> Result<(u64, AuditedAccessRandomnessV1), CliFailure> {
    let wall_time_ms = host.now_ms().map_err(map_host)?;
    let mut random = [0_u8; AUDITED_ACCESS_RANDOM_BYTES];
    host.fill_entropy(&mut random).map_err(map_host)?;
    Ok((wall_time_ms, AuditedAccessRandomnessV1::new(random)))
}

struct PortableRestoreAuditInputs {
    import: (u64, AuditedAccessRandomnessV1),
    verify: (u64, AuditedAccessRandomnessV1),
}

fn portable_restore_audit_inputs(
    host: &dyn CliHost,
) -> Result<PortableRestoreAuditInputs, CliFailure> {
    let import_wall_time_ms = host.now_ms().map_err(map_host)?;
    let verify_wall_time_ms = host.now_ms().map_err(map_host)?;
    let mut combined = [0_u8; AUDITED_ACCESS_RANDOM_BYTES * 2];
    host.fill_entropy(&mut combined).map_err(map_host)?;
    let mut import_random = [0_u8; AUDITED_ACCESS_RANDOM_BYTES];
    let mut verify_random = [0_u8; AUDITED_ACCESS_RANDOM_BYTES];
    import_random.copy_from_slice(&combined[..AUDITED_ACCESS_RANDOM_BYTES]);
    verify_random.copy_from_slice(&combined[AUDITED_ACCESS_RANDOM_BYTES..]);
    Ok(PortableRestoreAuditInputs {
        import: (
            import_wall_time_ms,
            AuditedAccessRandomnessV1::new(import_random),
        ),
        verify: (
            verify_wall_time_ms,
            AuditedAccessRandomnessV1::new(verify_random),
        ),
    })
}

fn portable_export(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    destination: &Path,
    best_effort: bool,
) -> Result<CliOutput, CliFailure> {
    let exact_config = writer
        .load_config()
        .map_err(map_local_host)?
        .ok_or(CliFailure::InvalidCommand)?;
    let config = decode_config(&exact_config)?;
    let vault = configured_vault(paths, &config, selected_vault)?;
    let locator = application_locator(vault.locator());
    let application_store = application_store(paths);
    let exact_bootstrap = application_store
        .load_latest(locator)
        .map_err(map_bootstrap_store)?
        .ok_or(CliFailure::Integrity)?;
    let (wall_time_ms, audit_randomness) = audited_access_inputs(host)?;
    let mut export_random = [0_u8; PORTABLE_EXPORT_RANDOM_BYTES];
    host.fill_entropy(&mut export_random).map_err(map_host)?;
    let (memory_kib, iterations, lanes) = host.portable_export_kdf();
    let policy =
        PortableExportPolicyV1::new(memory_kib, iterations, lanes).map_err(map_application)?;

    let repository_factory = configured_repository_factory(&config, vault)?;
    let mut access = VaultAccessV1::locked(locator);
    let export_vault_name = selected_vault
        .cloned()
        .unwrap_or_else(|| config.default_vault().clone());
    let vault_passphrase =
        agent::passphrase_for(host, paths, &export_vault_name).map_err(map_host)?;
    // VLT-PM42. An export must describe a settled vault, so an interrupted
    // publication is finished before the artifact is computed.
    access
        .unlock_recovering_pending_publication(
            vault_passphrase,
            &application_store,
            &application_store,
            &repository_factory,
        )
        .map_err(map_application)?;
    let unlocked = access.as_unlocked().map_err(map_application)?;
    let audit_enabled = unlocked.audit_enabled();
    // VLT-PM47 §8.3. A portable snapshot carries records and not blobs, so
    // every attachment in this vault stays behind. Sampled here, while the
    // session is still borrowed, because the next thing this ceremony does is
    // consume it.
    let attachments_left_behind = unlocked.attachment_bearing_item_count() > 0;
    let export_passphrase = match host.read_export_passphrase() {
        Ok(passphrase) => passphrase,
        Err(error) => {
            if audit_enabled {
                access
                    .into_unlocked()
                    .map_err(map_application)?
                    .record_audited_portable_export_host_failure(
                        wall_time_ms,
                        audit_randomness,
                        &application_store,
                    )
                    .map_err(map_application)?;
            }
            return Err(map_host(error));
        }
    };
    let export_randomness = PortableExportRandomnessV1::new(export_random);
    // `best_effort` picks the completeness policy before anything is built,
    // matching the rest of this command's "decide, then act once" shape —
    // VLT-PM05 §13.9. `false` reaches exactly the two calls this function
    // has always made; `true` is the new, explicit ceremony, threaded
    // through both the audited and pre-audit-epoch branches the same way
    // every other choice in this function already is.
    let (artifact, excluded_item_ids) = if best_effort {
        let outcome = if audit_enabled {
            access
                .into_unlocked()
                .map_err(map_application)?
                .audited_export_portable_with_passphrase_best_effort(
                    &exact_bootstrap,
                    export_passphrase,
                    policy,
                    export_randomness,
                    wall_time_ms,
                    audit_randomness,
                    &application_store,
                )
                .map_err(map_application)?
                .into_operation()
                .map_err(map_application)?
        } else {
            let operation = access
                .as_unlocked()
                .map_err(map_application)?
                .export_portable_with_passphrase_best_effort(
                    &exact_bootstrap,
                    export_passphrase,
                    policy,
                    export_randomness,
                );
            access.lock();
            operation.map_err(map_application)?
        };
        let excluded_item_ids = outcome.excluded_item_ids().to_vec();
        (outcome.into_artifact(), excluded_item_ids)
    } else {
        let artifact = if audit_enabled {
            access
                .into_unlocked()
                .map_err(map_application)?
                .audited_export_portable_with_passphrase(
                    &exact_bootstrap,
                    export_passphrase,
                    policy,
                    export_randomness,
                    wall_time_ms,
                    audit_randomness,
                    &application_store,
                )
                .map_err(map_application)?
                .into_operation()
                .map_err(map_application)?
        } else {
            let operation = access
                .as_unlocked()
                .map_err(map_application)?
                .export_portable_with_passphrase(
                    &exact_bootstrap,
                    export_passphrase,
                    policy,
                    export_randomness,
                );
            access.lock();
            operation.map_err(map_application)?
        };
        (artifact, Vec::new())
    };
    crash::around_export_artifact(|| host.write_portable_export(destination, artifact.as_bytes()))
        .map_err(map_host)?;
    let mut output = CliOutput::success("Portable export written.\n");
    // VLT-PM05 §13.9. Only ever non-empty when `best_effort` was requested
    // and this export actually excluded something, so an ordinary export's
    // stdout is unchanged.
    if !excluded_item_ids.is_empty() {
        output = output.with_excluded_items(&excluded_item_ids);
    }
    // Told, rather than discovered later. An operator who believes an export
    // is a backup and finds out at restore time that their recovery codes did
    // not travel has been misled by silence, and this product's whole posture
    // is that it does not do that. The notice is a fixed compile-time sentence
    // on standard error and names no item, count, or path — the same shape as
    // the VLT-PM42 recovery notice, and for the same reason: nothing that
    // parses this command's standard output has to learn a new line.
    Ok(if attachments_left_behind {
        output.with_attachment_notice()
    } else {
        output
    })
}

struct PortableImportContext {
    access: VaultAccessV1,
    application_store: StorageCoreApplicationStore<LocalBackend>,
    wall_time_ms: u64,
    failure_randomness: AuditedAccessRandomnessV1,
}

impl PortableImportContext {
    fn fail(self, error: CliFailure) -> Result<CliOutput, CliFailure> {
        self.access
            .into_unlocked()
            .map_err(map_application)?
            .record_audited_portable_import_host_failure(
                self.wall_time_ms,
                self.failure_randomness,
                &self.application_store,
            )
            .map_err(map_application)?;
        Err(error)
    }

    fn complete(
        self,
        snapshot: coding_adventures_vault_pm_application::OpenedPortableSnapshotV1,
        randomness: PortableImportRandomnessV1,
        item_count: usize,
        candidate_count: usize,
        attachments_left_behind: bool,
    ) -> Result<CliOutput, CliFailure> {
        self.access
            .into_unlocked()
            .map_err(map_application)?
            .audited_import_opened_portable_snapshot(
                snapshot,
                self.wall_time_ms,
                randomness,
                self.failure_randomness,
                &self.application_store,
            )
            .map_err(map_application)?;
        let output = CliOutput::success(format!(
            "Portable import complete: items={item_count} candidates={candidate_count}.\n"
        ));
        // The other half of the export notice. The snapshot's items may name
        // attachments, but the chunk and manifest objects those names refer to
        // are repository objects that no record snapshot carries, so import
        // drops the membership rather than creating an item that claims
        // attachments this vault has no bytes for. Saying so here is what
        // makes the loss a fact the operator was told rather than one they
        // find at the moment they need the file.
        Ok(if attachments_left_behind {
            output.with_attachment_notice()
        } else {
            output
        })
    }
}

fn portable_import(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    source: &Path,
) -> Result<CliOutput, CliFailure> {
    let (memory_kib, iterations, lanes) = host.portable_open_kdf();
    let open_policy =
        PortableOpenPolicyV1::new(memory_kib, iterations, lanes).map_err(map_application)?;
    let (wall_time_ms, failure_randomness) = audited_access_inputs(host)?;
    let (mut access, application_store) =
        authenticated_access(host, paths, writer, selected_vault)?;
    if !access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled()
    {
        access.lock();
        return Err(CliFailure::InvalidCommand);
    }
    let context = PortableImportContext {
        access,
        application_store,
        wall_time_ms,
        failure_randomness,
    };
    let artifact = match host.read_portable_export(source) {
        Ok(artifact) => artifact,
        Err(error) => return context.fail(map_host(error)),
    };
    let passphrase = match host.read_import_passphrase() {
        Ok(passphrase) => passphrase,
        Err(error) => return context.fail(map_host(error)),
    };
    let snapshot = match open_portable_with_passphrase(&artifact, passphrase, open_policy) {
        Ok(snapshot) => snapshot,
        Err(error) => return context.fail(map_application(error)),
    };
    let item_count = snapshot.item_count();
    let candidate_count = snapshot.candidate_count();
    let attachments_left_behind = snapshot.attachment_bearing_item_count() > 0;
    let random_bytes = match portable_import_random_bytes(&snapshot) {
        Ok(count) => count,
        Err(error) => return context.fail(map_application(error)),
    };
    let mut random = vec![0_u8; random_bytes];
    if let Err(error) = host.fill_entropy(&mut random) {
        return context.fail(map_host(error));
    }
    let randomness = match PortableImportRandomnessV1::new(random, &snapshot) {
        Ok(randomness) => randomness,
        Err(error) => return context.fail(map_application(error)),
    };
    context.complete(
        snapshot,
        randomness,
        item_count,
        candidate_count,
        attachments_left_behind,
    )
}

struct PortableRestoreVerifyContext {
    access: VaultAccessV1,
    application_store: StorageCoreApplicationStore<LocalBackend>,
    wall_time_ms: u64,
    randomness: AuditedAccessRandomnessV1,
}

impl PortableRestoreVerifyContext {
    fn fail(self, error: CliFailure) -> Result<CliOutput, CliFailure> {
        self.access
            .into_unlocked()
            .map_err(map_application)?
            .record_audited_portable_restore_verify_host_failure(
                self.wall_time_ms,
                self.randomness,
                &self.application_store,
            )
            .map_err(map_application)?;
        Err(error)
    }

    fn complete(
        self,
        expectation: coding_adventures_vault_pm_application::PortableRestoreExpectationV1,
    ) -> Result<coding_adventures_vault_pm_application::PortableRestoreVerificationV1, CliFailure>
    {
        self.access
            .into_unlocked()
            .map_err(map_application)?
            .audited_verify_portable_restore(
                expectation,
                self.wall_time_ms,
                self.randomness,
                &self.application_store,
            )
            .map_err(map_application)?
            .into_operation()
            .map_err(map_application)
    }
}

fn portable_restore(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    source: &Path,
) -> Result<CliOutput, CliFailure> {
    let selected_vault = selected_vault.ok_or(CliFailure::InvalidCommand)?;
    let exact_config = writer
        .load_config()
        .map_err(map_local_host)?
        .ok_or(CliFailure::InvalidCommand)?;
    let config = decode_config(&exact_config)?;
    if config.default_vault() == selected_vault {
        return Err(CliFailure::InvalidCommand);
    }

    let (memory_kib, iterations, lanes) = host.portable_open_kdf();
    let open_policy =
        PortableOpenPolicyV1::new(memory_kib, iterations, lanes).map_err(map_application)?;
    let PortableRestoreAuditInputs {
        import: (import_wall_time_ms, import_failure_randomness),
        verify: (verify_wall_time_ms, verify_randomness),
    } = portable_restore_audit_inputs(host)?;
    let (mut access, application_store) =
        authenticated_access(host, paths, writer, Some(selected_vault))?;
    if !access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled()
    {
        access.lock();
        return Err(CliFailure::InvalidCommand);
    }
    let import_context = PortableImportContext {
        access,
        application_store,
        wall_time_ms: import_wall_time_ms,
        failure_randomness: import_failure_randomness,
    };
    let artifact = match host.read_portable_export(source) {
        Ok(artifact) => artifact,
        Err(error) => return import_context.fail(map_host(error)),
    };
    let passphrase = match host.read_import_passphrase() {
        Ok(passphrase) => passphrase,
        Err(error) => return import_context.fail(map_host(error)),
    };
    let snapshot = match open_portable_with_passphrase(&artifact, passphrase, open_policy) {
        Ok(snapshot) => snapshot,
        Err(error) => return import_context.fail(map_application(error)),
    };
    let expectation = match snapshot.prepare_restore_verification() {
        Ok(expectation) => expectation,
        Err(error) => return import_context.fail(map_application(error)),
    };
    let item_count = snapshot.item_count();
    let candidate_count = snapshot.candidate_count();
    let attachments_left_behind = snapshot.attachment_bearing_item_count() > 0;
    let random_bytes = match portable_import_random_bytes(&snapshot) {
        Ok(count) => count,
        Err(error) => return import_context.fail(map_application(error)),
    };
    let mut random = vec![0_u8; random_bytes];
    if let Err(error) = host.fill_entropy(&mut random) {
        return import_context.fail(map_host(error));
    }
    let randomness = match PortableImportRandomnessV1::new(random, &snapshot) {
        Ok(randomness) => randomness,
        Err(error) => return import_context.fail(map_application(error)),
    };
    import_context.complete(
        snapshot,
        randomness,
        item_count,
        candidate_count,
        attachments_left_behind,
    )?;

    let (mut access, application_store) =
        authenticated_access(host, paths, writer, Some(selected_vault))?;
    if !access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled()
    {
        access.lock();
        return Err(CliFailure::InvalidCommand);
    }
    let report = PortableRestoreVerifyContext {
        access,
        application_store,
        wall_time_ms: verify_wall_time_ms,
        randomness: verify_randomness,
    }
    .complete(expectation)?;
    let output = CliOutput::success(format!(
        "Portable restore completed and verified: items={} candidates={} conflicts={}.\n",
        report.item_count(),
        report.candidate_count(),
        report.conflicted_item_count(),
    ));
    // The word *verified* is doing real work in that sentence, and it is true:
    // the comparison normalises attachments out of both sides, so it is
    // sound. But an operator restoring a vault reads "verified" as "everything
    // came back", and the attachments did not. The same fixed sentence the
    // export and import ceremonies use is the honest amendment, and it is on
    // standard error so the verified line stays exactly what it was.
    Ok(if attachments_left_behind {
        output.with_attachment_notice()
    } else {
        output
    })
}

fn portable_restore_verify(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    source: &Path,
) -> Result<CliOutput, CliFailure> {
    let (memory_kib, iterations, lanes) = host.portable_open_kdf();
    let open_policy =
        PortableOpenPolicyV1::new(memory_kib, iterations, lanes).map_err(map_application)?;
    let (wall_time_ms, randomness) = audited_access_inputs(host)?;
    let (mut access, application_store) =
        authenticated_access(host, paths, writer, selected_vault)?;
    if !access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled()
    {
        access.lock();
        return Err(CliFailure::InvalidCommand);
    }
    let context = PortableRestoreVerifyContext {
        access,
        application_store,
        wall_time_ms,
        randomness,
    };
    let artifact = match host.read_portable_export(source) {
        Ok(artifact) => artifact,
        Err(error) => return context.fail(map_host(error)),
    };
    let passphrase = match host.read_import_passphrase() {
        Ok(passphrase) => passphrase,
        Err(error) => return context.fail(map_host(error)),
    };
    let snapshot = match open_portable_with_passphrase(&artifact, passphrase, open_policy) {
        Ok(snapshot) => snapshot,
        Err(error) => return context.fail(map_application(error)),
    };
    let expectation = match snapshot.prepare_restore_verification() {
        Ok(expectation) => expectation,
        Err(error) => return context.fail(map_application(error)),
    };
    let report = context.complete(expectation)?;
    Ok(CliOutput::success(format!(
        "Portable restore verified: items={} candidates={} conflicts={}.\n",
        report.item_count(),
        report.candidate_count(),
        report.conflicted_item_count(),
    )))
}

struct ItemCreateContext {
    access: VaultAccessV1,
    application_store: StorageCoreApplicationStore<LocalBackend>,
    now_ms: u64,
    randomness: AddItemRandomnessV1,
    item_id: ItemId,
    favorite_operation: OperationId,
    failure_randomness: AuditedAccessRandomnessV1,
    audit_enabled: bool,
}

impl ItemCreateContext {
    fn document(
        &self,
        content_type: &'static str,
        record: AnyRecord,
    ) -> Result<ItemDocument, CliFailure> {
        ItemDocument::new(
            self.item_id,
            ContentType::new(content_type).map_err(|_| CliFailure::Internal)?,
            self.now_ms,
            self.now_ms,
            LwwRegister::new(false, self.now_ms, self.favorite_operation),
            ObservedSet::new(),
            ObservedSet::new(),
            record,
            ObservedSet::new(),
            BTreeMap::new(),
        )
        .map_err(|_| CliFailure::InvalidCommand)
    }

    fn fail(self, error: CliFailure) -> Result<CliOutput, CliFailure> {
        if self.audit_enabled {
            self.access
                .into_unlocked()
                .map_err(map_application)?
                .record_audited_item_create_host_failure(
                    self.randomness,
                    self.now_ms,
                    self.failure_randomness,
                    &self.application_store,
                )
                .map_err(map_application)?;
        }
        Err(error)
    }

    fn complete(self, document: ItemDocument) -> Result<CliOutput, CliFailure> {
        self.access
            .into_unlocked()
            .map_err(map_application)?
            .add_item(
                document,
                self.now_ms,
                self.randomness,
                &self.application_store,
            )
            .map_err(map_application)?;
        Ok(CliOutput::success(format!(
            "Item added: {}\n",
            self.item_id.to_user_string()
        )))
    }
}

fn prepare_item_create(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<ItemCreateContext, CliFailure> {
    let now_ms = host.now_ms().map_err(map_host)?;
    let mut mutation_random = [0_u8; ADD_ITEM_RANDOM_BYTES];
    host.fill_entropy(&mut mutation_random).map_err(map_host)?;
    let randomness = AddItemRandomnessV1::new(mutation_random);
    let item_id = randomness.item_id();
    let mut operation_random = [0_u8; ITEM_OPERATION_RANDOM_BYTES];
    host.fill_entropy(&mut operation_random).map_err(map_host)?;
    let mut failure_random = [0_u8; AUDITED_ACCESS_RANDOM_BYTES];
    host.fill_entropy(&mut failure_random).map_err(map_host)?;
    let failure_randomness = AuditedAccessRandomnessV1::new(failure_random);
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let audit_enabled = access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled();
    Ok(ItemCreateContext {
        access,
        application_store,
        now_ms,
        randomness,
        item_id,
        favorite_operation: OperationId::new(operation_random),
        failure_randomness,
        audit_enabled,
    })
}

fn item_add_login(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<CliOutput, CliFailure> {
    let context = prepare_item_create(host, paths, writer, selected_vault)?;
    let input = match read_login_form(host) {
        Ok(input) => input,
        Err(error) => return context.fail(map_host(error)),
    };
    let document = context.document(
        LOGIN_V1,
        AnyRecord::Login(Login {
            title: input.title.into_inner(),
            username: input.username.into_inner(),
            password: input.password.into_inner(),
            urls: input.urls.into_iter().map(Zeroizing::into_inner).collect(),
            notes: input.notes.map(Zeroizing::into_inner),
        }),
    );
    let document = match document {
        Ok(document) => document,
        Err(error) => return context.fail(error),
    };
    context.complete(document)
}

struct LoginFormV1 {
    title: Zeroizing<String>,
    username: Zeroizing<String>,
    password: Zeroizing<String>,
    urls: Vec<Zeroizing<String>>,
    notes: Option<Zeroizing<String>>,
}

fn read_login_form(host: &dyn CliHost) -> Result<LoginFormV1, HostError> {
    let title = host.read_login_title()?;
    let username = host.read_login_username()?;
    let password = host.read_login_password()?;
    let count = host.read_login_url_count()?;
    let count = parse_login_url_count(&count).map_err(|_| HostError::Invalid)?;
    let mut urls = Vec::with_capacity(count);
    for _ in 0..count {
        urls.push(host.read_login_url()?);
    }
    let notes = host.read_login_notes()?;
    Ok(LoginFormV1 {
        title,
        username,
        password,
        urls,
        notes,
    })
}

fn parse_login_url_count(value: &str) -> Result<usize, CliFailure> {
    if value.is_empty()
        || (value.len() > 1 && value.starts_with('0'))
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(CliFailure::InvalidCommand);
    }
    let count = value
        .parse::<usize>()
        .map_err(|_| CliFailure::InvalidCommand)?;
    (count <= 16 && count.to_string() == value)
        .then_some(count)
        .ok_or(CliFailure::InvalidCommand)
}

fn item_add_secure_note(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<CliOutput, CliFailure> {
    let context = prepare_item_create(host, paths, writer, selected_vault)?;
    let input = (|| {
        Ok::<_, HostError>((
            host.read_secure_note_title()?,
            host.read_secure_note_body()?,
        ))
    })();
    let (title, body) = match input {
        Ok(input) => input,
        Err(error) => return context.fail(map_host(error)),
    };
    let document = context.document(
        SECURE_NOTE_V1,
        AnyRecord::SecureNote(SecureNote {
            title: title.into_inner(),
            body: body.into_inner(),
        }),
    );
    let document = match document {
        Ok(document) => document,
        Err(error) => return context.fail(error),
    };
    context.complete(document)
}

fn item_add_card(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<CliOutput, CliFailure> {
    let context = prepare_item_create(host, paths, writer, selected_vault)?;
    let input = (|| {
        Ok::<_, HostError>((
            host.read_card_title()?,
            host.read_card_holder()?,
            host.read_card_number()?,
            host.read_card_expiry_month()?,
            host.read_card_expiry_year()?,
            host.read_card_cvv()?,
            host.read_card_billing_postal_code()?,
        ))
    })();
    let (title, holder, number, expiry_month, expiry_year, cvv, billing_zip) = match input {
        Ok(input) => input,
        Err(error) => return context.fail(map_host(error)),
    };
    if validate_ascii_digits(&number, 8, 19).is_err() || validate_ascii_digits(&cvv, 3, 4).is_err()
    {
        return context.fail(CliFailure::InvalidCommand);
    }
    let expiry_month = match parse_card_expiry_month(&expiry_month) {
        Ok(value) => value,
        Err(error) => return context.fail(error),
    };
    let expiry_year = match parse_card_expiry_year(&expiry_year) {
        Ok(value) => value,
        Err(error) => return context.fail(error),
    };
    let document = context.document(
        CARD_V1,
        AnyRecord::Card(Card {
            title: title.into_inner(),
            holder: holder.into_inner(),
            number: number.into_inner(),
            expiry_month,
            expiry_year,
            cvv: cvv.into_inner(),
            billing_zip: billing_zip.map(Zeroizing::into_inner),
        }),
    );
    let document = match document {
        Ok(document) => document,
        Err(error) => return context.fail(error),
    };
    context.complete(document)
}

fn item_add_api_key(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<CliOutput, CliFailure> {
    let context = prepare_item_create(host, paths, writer, selected_vault)?;
    let input = (|| {
        Ok::<_, HostError>((
            host.read_api_key_label()?,
            host.read_api_key_service()?,
            host.read_api_key_token()?,
            host.read_api_key_scopes()?,
            host.read_api_key_expiry()?,
        ))
    })();
    let (label, service, token, scopes, expiry) = match input {
        Ok(input) => input,
        Err(error) => return context.fail(map_host(error)),
    };
    let scopes = match parse_api_key_scopes(&scopes) {
        Ok(scopes) => scopes,
        Err(error) => return context.fail(error),
    };
    let expires_at = match parse_optional_unix_seconds(&expiry) {
        Ok(expires_at) => expires_at,
        Err(error) => return context.fail(error),
    };
    let document = context.document(
        API_KEY_V1,
        AnyRecord::ApiKey(ApiKey {
            label: label.into_inner(),
            service: service.into_inner(),
            token: token.into_inner(),
            scopes,
            expires_at,
        }),
    );
    let document = match document {
        Ok(document) => document,
        Err(error) => return context.fail(error),
    };
    context.complete(document)
}

fn parse_api_key_scopes(value: &str) -> Result<Vec<String>, CliFailure> {
    if value.is_empty() {
        return Ok(Vec::new());
    }
    let mut seen = BTreeSet::new();
    let mut scopes = Vec::new();
    for scope in value.split(',') {
        if scopes.len() == 64
            || scope.is_empty()
            || scope.trim() != scope
            || scope.len() > 256
            || !seen.insert(scope)
        {
            return Err(CliFailure::InvalidCommand);
        }
        scopes.push(scope.to_owned());
    }
    Ok(scopes)
}

fn parse_optional_unix_seconds(value: &str) -> Result<Option<u64>, CliFailure> {
    if value.is_empty() {
        return Ok(None);
    }
    if value.starts_with('0') || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(CliFailure::InvalidCommand);
    }
    let seconds = value
        .parse::<u64>()
        .map_err(|_| CliFailure::InvalidCommand)?;
    (seconds != 0 && seconds.to_string() == value)
        .then_some(Some(seconds))
        .ok_or(CliFailure::InvalidCommand)
}

fn item_add_database_credential(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<CliOutput, CliFailure> {
    let context = prepare_item_create(host, paths, writer, selected_vault)?;
    let input = (|| {
        Ok::<_, HostError>((
            host.read_database_label()?,
            host.read_database_engine()?,
            host.read_database_host()?,
            host.read_database_port()?,
            host.read_database_name()?,
            host.read_database_username()?,
            host.read_database_password()?,
        ))
    })();
    let (label, engine, database_host, port, database, username, password) = match input {
        Ok(input) => input,
        Err(error) => return context.fail(map_host(error)),
    };
    if validate_database_engine(&engine).is_err() {
        return context.fail(CliFailure::InvalidCommand);
    }
    let port = match parse_database_port(&port) {
        Ok(port) => port,
        Err(error) => return context.fail(error),
    };
    let document = context.document(
        DATABASE_CREDENTIAL_V1,
        AnyRecord::DatabaseCredential(DatabaseCredential {
            label: label.into_inner(),
            engine: engine.into_inner(),
            host: database_host.into_inner(),
            port,
            database: database.map(Zeroizing::into_inner),
            username: username.into_inner(),
            password: password.into_inner(),
            lease_id: None,
            expires_at: None,
        }),
    );
    let document = match document {
        Ok(document) => document,
        Err(error) => return context.fail(error),
    };
    context.complete(document)
}

fn validate_database_engine(value: &str) -> Result<(), CliFailure> {
    let mut bytes = value.bytes();
    let Some(first) = bytes.next() else {
        return Err(CliFailure::InvalidCommand);
    };
    if value.len() > 32
        || !first.is_ascii_lowercase()
        || !bytes
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_".contains(&byte))
    {
        return Err(CliFailure::InvalidCommand);
    }
    Ok(())
}

fn parse_database_port(value: &str) -> Result<u16, CliFailure> {
    if value.starts_with('0') || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(CliFailure::InvalidCommand);
    }
    let port = value
        .parse::<u16>()
        .map_err(|_| CliFailure::InvalidCommand)?;
    (port != 0 && port.to_string() == value)
        .then_some(port)
        .ok_or(CliFailure::InvalidCommand)
}

fn item_add_totp(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<CliOutput, CliFailure> {
    let context = prepare_item_create(host, paths, writer, selected_vault)?;
    let input = (|| {
        Ok::<_, HostError>((
            host.read_totp_label()?,
            host.read_totp_issuer()?,
            host.read_totp_secret()?,
            host.read_totp_algorithm()?,
            host.read_totp_digits()?,
            host.read_totp_period()?,
        ))
    })();
    let (label, issuer, secret, algorithm, digits, period) = match input {
        Ok(input) => input,
        Err(error) => return context.fail(map_host(error)),
    };
    let secret = match decode_totp_base32(&secret) {
        Ok(secret) => secret,
        Err(error) => return context.fail(error),
    };
    if !matches!(algorithm.as_str(), "SHA1" | "SHA256" | "SHA512") {
        return context.fail(CliFailure::InvalidCommand);
    }
    let digits = match digits.as_str() {
        "6" => 6,
        "8" => 8,
        _ => return context.fail(CliFailure::InvalidCommand),
    };
    let period = match parse_totp_period(&period) {
        Ok(period) => period,
        Err(error) => return context.fail(error),
    };
    let document = context.document(
        TOTP_SEED_V1,
        AnyRecord::TotpSeed(TotpSeed {
            label: label.into_inner(),
            issuer: issuer.map(Zeroizing::into_inner),
            secret: secret.into_inner(),
            algorithm: algorithm.into_inner(),
            digits,
            period,
        }),
    );
    let document = match document {
        Ok(document) => document,
        Err(error) => return context.fail(error),
    };
    context.complete(document)
}

fn decode_totp_base32(value: &str) -> Result<Zeroizing<Vec<u8>>, CliFailure> {
    if value.is_empty() || value.len() > 256 {
        return Err(CliFailure::InvalidCommand);
    }
    let mut output = Zeroizing::new(Vec::with_capacity(value.len() * 5 / 8));
    let mut buffer = 0_u16;
    let mut bits = 0_u8;
    for byte in value.bytes() {
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'2'..=b'7' => byte - b'2' + 26,
            _ => return Err(CliFailure::InvalidCommand),
        };
        buffer = (buffer << 5) | u16::from(digit);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            output.push((buffer >> bits) as u8);
            buffer &= (1_u16 << bits) - 1;
        }
    }
    if output.is_empty()
        || (bits != 0 && buffer != 0)
        || encode_totp_base32(&output).as_str() != value
    {
        return Err(CliFailure::InvalidCommand);
    }
    Ok(output)
}

fn encode_totp_base32(value: &[u8]) -> Zeroizing<String> {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut output = Zeroizing::new(String::with_capacity((value.len() * 8).div_ceil(5)));
    let mut buffer = 0_u16;
    let mut bits = 0_u8;
    for byte in value {
        buffer = (buffer << 8) | u16::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            output.push(ALPHABET[((buffer >> bits) & 0x1f) as usize] as char);
            buffer &= (1_u16 << bits) - 1;
        }
    }
    if bits != 0 {
        output.push(ALPHABET[((buffer << (5 - bits)) & 0x1f) as usize] as char);
    }
    output
}

fn parse_totp_period(value: &str) -> Result<u32, CliFailure> {
    if value.starts_with('0') || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(CliFailure::InvalidCommand);
    }
    let period = value
        .parse::<u32>()
        .map_err(|_| CliFailure::InvalidCommand)?;
    (period != 0 && period <= 3_600 && period.to_string() == value)
        .then_some(period)
        .ok_or(CliFailure::InvalidCommand)
}

fn validate_ascii_digits(value: &str, min: usize, max: usize) -> Result<(), CliFailure> {
    if (min..=max).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit()) {
        Ok(())
    } else {
        Err(CliFailure::InvalidCommand)
    }
}

fn parse_card_expiry_month(value: &str) -> Result<u8, CliFailure> {
    let month = value
        .parse::<u8>()
        .map_err(|_| CliFailure::InvalidCommand)?;
    if (1..=12).contains(&month) && month.to_string() == value {
        Ok(month)
    } else {
        Err(CliFailure::InvalidCommand)
    }
}

fn parse_card_expiry_year(value: &str) -> Result<u16, CliFailure> {
    if value.len() != 4 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(CliFailure::InvalidCommand);
    }
    let year = value
        .parse::<u16>()
        .map_err(|_| CliFailure::InvalidCommand)?;
    (year != 0)
        .then_some(year)
        .ok_or(CliFailure::InvalidCommand)
}

// === VLT-PM49: Bitwarden JSON / browser CSV external import ================

/// Read, decode, and create vault-pm items from an external plaintext
/// export (VLT-PM49). Each mapped record is created through the exact same
/// audited `item add` publication path a person typing at the CLI uses,
/// once per record -- see VLT-PM49 §4 for why this reuses that path rather
/// than a new bulk-mutation primitive.
fn import_external(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    source: &Path,
    importer: &dyn Importer,
) -> Result<CliOutput, CliFailure> {
    // No vault is opened yet: a missing/oversize/malformed source is
    // refused before any authentication prompt, and needs no audit event,
    // because nothing vault-side has happened (VLT-PM49 §4 step 1-2).
    let bytes = host.read_external_import_source(source).map_err(map_host)?;
    let records = importer
        .import(&bytes)
        .map_err(|_| CliFailure::InvalidCommand)?;
    drop(bytes);

    create_items_from_portable_records(host, paths, writer, selected_vault, records)
}

/// Decrypt a KDBX4 database and create new items from it (VLT-PM49 §8.7).
/// Parallel to, but not reusing, `import_external` end to end: unlike every
/// plaintext format, this one also needs the database's own master
/// password, so it reads the source and collects that password itself
/// before handing both to `vault_import_keepass::decode`. From the
/// resulting `Vec<PortableRecord>` onward it shares the exact same
/// "map, authenticate, create, aggregate" tail `import_external` uses,
/// factored into `create_items_from_portable_records` so that ceremony is
/// written once, not duplicated for a fourth format.
fn import_kdbx(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    source: &Path,
) -> Result<CliOutput, CliFailure> {
    // Same size ceiling every other `import FORMAT FILE` source already
    // uses (VLT-PM49 §8.7/§8.8) -- no second ceiling introduced for KDBX.
    let bytes = host.read_external_import_source(source).map_err(map_host)?;
    // The KDBX database's own master password, not vault-pm's -- collected
    // through the same host method `portable_import`/`portable_restore`
    // already use for an externally-supplied encrypted blob's passphrase
    // (VLT-PM49 §8.7).
    let password = host.read_import_passphrase().map_err(map_host)?;
    let records = coding_adventures_vault_import_keepass::decode(&bytes, &password)
        // A wrong password and a malformed/corrupt source are
        // indistinguishable by construction (VLT-PM49 §8.3/§8.8); both
        // land on the same `invalid` exit class every other adapter's
        // decode failure already uses.
        .map_err(|_| CliFailure::InvalidCommand)?;
    drop(bytes);
    drop(password);

    create_items_from_portable_records(host, paths, writer, selected_vault, records)
}

/// Shared tail of every VLT-PM49 import ceremony (§4): map each decoded
/// `PortableRecord` onto zero-or-more vault-pm records, and -- if that
/// mapping produced anything at all -- authenticate once per record and
/// publish it through the exact same audited `item add` path a person
/// typing at the CLI uses.
fn create_items_from_portable_records(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    records: Vec<PortableRecord>,
) -> Result<CliOutput, CliFailure> {
    let mut skipped: u64 = 0;
    let mut failed: u64 = 0;
    let mut to_create: Vec<(&'static str, AnyRecord)> = Vec::new();
    for record in &records {
        match map_portable_record(record) {
            None => skipped += 1,
            Some(outcomes) => {
                for outcome in outcomes {
                    match outcome {
                        Ok(item) => to_create.push(item),
                        Err(()) => failed += 1,
                    }
                }
            }
        }
    }
    drop(records);

    // Nothing to create: report the outcome and open no vault at all. An
    // import that creates nothing is not a mutation (VLT-PM49 §4 step 4).
    if to_create.is_empty() {
        return Ok(CliOutput::success(format!(
            "Import complete: created=0 skipped={skipped} failed={failed}\n"
        )));
    }

    let mut created: u64 = 0;
    for (content_type, record) in to_create {
        // Re-authenticates every iteration by construction: `add_item`
        // consumes its session so a successful caller cannot keep using
        // stale pins or catalog contents (VLT-PM49 §4.1). A failure here
        // (e.g. locked) aborts the remaining import; whatever was already
        // durably created stays created (VLT-PM49 §6).
        let context = prepare_item_create(host, paths, writer, selected_vault)?;
        match context.document(content_type, record) {
            Ok(document) => match context.complete(document) {
                Ok(_) => created += 1,
                Err(_) => failed += 1,
            },
            Err(error) => {
                // Publishes its own audited host-failure event, matching
                // every interactive `item add` form's existing behavior on
                // a document-construction failure.
                let _ = context.fail(error);
                failed += 1;
            }
        }
    }

    Ok(CliOutput::success(format!(
        "Import complete: created={created} skipped={skipped} failed={failed}\n"
    )))
}

/// Map one decoded external record onto zero, one, or two vault-pm records
/// (VLT-PM49 §5). `None` means the record's kind has no vault-pm
/// equivalent and is counted as *skipped*; `Some` carries one outcome per
/// vault-pm item this record should become, each independently `Ok` (ready
/// to create) or `Err` (mapping failed, counted as *failed*).
fn map_portable_record(
    record: &PortableRecord,
) -> Option<Vec<Result<(&'static str, AnyRecord), ()>>> {
    match &record.kind {
        PortableRecordKind::Login => {
            let mut outcomes = Vec::with_capacity(2);
            outcomes.push(Ok((
                LOGIN_V1,
                AnyRecord::Login(Login {
                    title: record.title.clone(),
                    username: record.username.clone().unwrap_or_default(),
                    password: record.password.as_deref().cloned().unwrap_or_default(),
                    urls: record.url.clone().into_iter().collect(),
                    notes: record.notes.clone(),
                }),
            )));
            if let Some(seed) = &record.totp_seed {
                outcomes.push(
                    decode_external_totp_field(&record.title, seed)
                        .map(|totp| (TOTP_SEED_V1, AnyRecord::TotpSeed(totp))),
                );
            }
            Some(outcomes)
        }
        PortableRecordKind::SecureNote => Some(vec![Ok((
            SECURE_NOTE_V1,
            AnyRecord::SecureNote(SecureNote {
                title: record.title.clone(),
                body: record.notes.clone().unwrap_or_default(),
            }),
        ))]),
        PortableRecordKind::Card => Some(vec![map_card_record(record)]),
        PortableRecordKind::Totp => Some(vec![match &record.totp_seed {
            Some(seed) => decode_external_totp_field(&record.title, seed)
                .map(|totp| (TOTP_SEED_V1, AnyRecord::TotpSeed(totp))),
            None => Err(()),
        }]),
        // `SshKey` has no vault-pm item type yet; `Custom(_)` is every
        // format adapter's catch-all for a kind it recognized but this
        // product doesn't model (e.g. Bitwarden identities). Both are
        // *skipped*, not silently dropped: the caller still counts them.
        // `PortableRecordKind` is `#[non_exhaustive]` upstream, so a future
        // added variant also falls through here rather than failing to
        // compile -- it is treated the same as any other unmapped kind
        // until this match is deliberately extended.
        PortableRecordKind::SshKey | PortableRecordKind::Custom(_) => None,
        _ => None,
    }
}

fn map_card_record(record: &PortableRecord) -> Result<(&'static str, AnyRecord), ()> {
    let holder = card_custom_field(record, "holder").ok_or(())?;
    let number = card_custom_field(record, "number").ok_or(())?;
    validate_ascii_digits(&number, 8, 19).map_err(|_| ())?;
    let expiry_month =
        parse_card_expiry_month(&card_custom_field(record, "expiry_month").ok_or(())?)
            .map_err(|_| ())?;
    let expiry_year = parse_card_expiry_year(&card_custom_field(record, "expiry_year").ok_or(())?)
        .map_err(|_| ())?;
    let cvv = card_custom_field(record, "cvv").ok_or(())?;
    validate_ascii_digits(&cvv, 3, 4).map_err(|_| ())?;
    let billing_zip = card_custom_field(record, "billing_zip");
    Ok((
        CARD_V1,
        AnyRecord::Card(Card {
            title: record.title.clone(),
            holder,
            number,
            expiry_month,
            expiry_year,
            cvv,
            billing_zip,
        }),
    ))
}

fn card_custom_field(record: &PortableRecord, key: &str) -> Option<String> {
    record.custom_fields.get(key).map(|value| (**value).clone())
}

/// Maximum accepted bytes for a raw TOTP field or an `otpauth://` query
/// string (VLT-PM49 §5.3) -- generous for any real export, and small
/// enough that a crafted field cannot force meaningful extra work.
const MAX_EXTERNAL_TOTP_FIELD_BYTES: usize = 2_048;

/// Decode a TOTP seed carried by an external record, as either a raw
/// (possibly padded/lowercase/whitespace-separated) Base32 string or an
/// `otpauth://totp/...` URI (VLT-PM49 §5.3). `hotp` URIs are refused,
/// matching VLT-PM29's TOTP-only scope.
fn decode_external_totp_field(title: &str, raw: &str) -> Result<TotpSeed, ()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_EXTERNAL_TOTP_FIELD_BYTES {
        return Err(());
    }
    // `str::get` rather than direct indexing: a byte offset that lands
    // inside a multi-byte UTF-8 character panics on `&trimmed[..10]`, and
    // this field comes straight from an untrusted imported file (VLT-PM00
    // §7.1 adversary 6). `get` returns `None` instead of panicking, which
    // this cleanly treats as "not the otpauth prefix" and falls through to
    // the Base32 path.
    if trimmed
        .get(..10)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("otpauth://"))
    {
        return parse_otpauth_totp_uri(title, trimmed);
    }
    let normalized: String = trimmed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '=')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let secret = decode_totp_base32(&normalized).map_err(|_| ())?;
    Ok(TotpSeed {
        label: title.to_owned(),
        issuer: None,
        secret: secret.into_inner(),
        algorithm: "SHA1".to_owned(),
        digits: 6,
        period: 30,
    })
}

fn parse_otpauth_totp_uri(title: &str, uri: &str) -> Result<TotpSeed, ()> {
    const PREFIX: &str = "otpauth://totp/";
    // Same reasoning as the `get(..10)` check above: `uri[..PREFIX.len()]`
    // would panic instead of refusing the record if a multi-byte character
    // straddles that byte offset in an untrusted field.
    let Some(prefix) = uri.get(..PREFIX.len()) else {
        return Err(());
    };
    if !prefix.eq_ignore_ascii_case(PREFIX) {
        return Err(());
    }
    let rest = &uri[PREFIX.len()..];
    let query = match rest.find('?') {
        Some(position) => &rest[position + 1..],
        None => return Err(()),
    };
    if query.len() > MAX_EXTERNAL_TOTP_FIELD_BYTES {
        return Err(());
    }
    let mut secret: Option<Zeroizing<Vec<u8>>> = None;
    let mut issuer: Option<String> = None;
    let mut algorithm = "SHA1".to_owned();
    let mut digits: u8 = 6;
    let mut period: u32 = 30;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let Some(equals) = pair.find('=') else {
            return Err(());
        };
        let key = &pair[..equals];
        let value = percent_decode(&pair[equals + 1..])?;
        match key {
            "secret" => {
                let normalized: String = value
                    .chars()
                    .filter(|c| !c.is_whitespace() && *c != '=')
                    .map(|c| c.to_ascii_uppercase())
                    .collect();
                secret = Some(decode_totp_base32(&normalized).map_err(|_| ())?);
            }
            "issuer" => {
                if value.is_empty() || value.len() > 256 {
                    return Err(());
                }
                issuer = Some(value);
            }
            "algorithm" => {
                let upper = value.to_ascii_uppercase();
                if !matches!(upper.as_str(), "SHA1" | "SHA256" | "SHA512") {
                    return Err(());
                }
                algorithm = upper;
            }
            "digits" => {
                digits = match value.as_str() {
                    "6" => 6,
                    "8" => 8,
                    _ => return Err(()),
                };
            }
            "period" => {
                period = parse_totp_period(&value).map_err(|_| ())?;
            }
            // Unknown query parameters (e.g. a peer's future extension)
            // are ignored rather than rejected -- the same
            // forward-compatible stance VLT-PM49 §2 takes for unknown
            // Bitwarden JSON top-level keys.
            _ => {}
        }
    }
    let secret = secret.ok_or(())?;
    Ok(TotpSeed {
        label: title.to_owned(),
        issuer,
        secret: secret.into_inner(),
        algorithm,
        digits,
        period,
    })
}

/// Bounded percent-decoder for one `otpauth://` query value. `+` decodes
/// to a literal space (the `application/x-www-form-urlencoded` convention
/// real `otpauth://` producers use for an issuer containing spaces).
fn percent_decode(value: &str) -> Result<String, ()> {
    if value.len() > MAX_EXTERNAL_TOTP_FIELD_BYTES {
        return Err(());
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err(());
                }
                let high = hex_nibble(bytes[index + 1]).ok_or(())?;
                let low = hex_nibble(bytes[index + 2]).ok_or(())?;
                out.push((high << 4) | low);
                index += 3;
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| ())
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn item_list(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<CliOutput, CliFailure> {
    let (mut access, application_store) =
        authenticated_access(host, paths, writer, selected_vault)?;
    let result = if access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled()
    {
        let (wall_time_ms, randomness) = audited_access_inputs(host)?;
        access
            .into_unlocked()
            .map_err(map_application)?
            .audited_list_items(wall_time_ms, randomness, &application_store)
            .map_err(map_application)?
            .into_operation()
    } else {
        let result = access
            .as_unlocked()
            .and_then(|session| session.list_items());
        access.lock();
        result
    };
    let items = result.map_err(map_application)?;
    Ok(render_item_rows(items, "No items.\n"))
}

fn item_search(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    query: SearchQuery,
) -> Result<CliOutput, CliFailure> {
    let (mut access, application_store) =
        authenticated_access(host, paths, writer, selected_vault)?;
    let query = query.into_zeroizing();
    let result = if access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled()
    {
        let (wall_time_ms, randomness) = audited_access_inputs(host)?;
        access
            .into_unlocked()
            .map_err(map_application)?
            .audited_search_items(
                query,
                None,
                DEFAULT_SEARCH_RESULT_LIMIT,
                wall_time_ms,
                randomness,
                &application_store,
            )
            .map_err(map_application)?
            .into_operation()
    } else {
        let result = access
            .as_unlocked()
            .and_then(|session| session.search_items(query, None, DEFAULT_SEARCH_RESULT_LIMIT));
        access.lock();
        result
    };
    let items = result.map_err(map_application)?;
    Ok(render_item_rows(items, "No matches.\n"))
}

fn render_item_rows(items: Vec<RedactedItemView>, empty: &'static str) -> CliOutput {
    if items.is_empty() {
        return CliOutput::success(empty);
    }
    let mut output = String::new();
    for item in items {
        output.push_str(&item.item_id.to_user_string());
        output.push('\t');
        output.push_str(item.schema.as_str());
        output.push('\t');
        output.push_str(&quoted(record_title(&item.record)));
        output.push('\n');
    }
    CliOutput::success(output)
}

fn item_edit_login(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
) -> Result<CliOutput, CliFailure> {
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let audit_enabled = access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled();
    if audit_enabled {
        let (wall_time_ms, failure_randomness) = audited_access_inputs(host)?;
        let preparation = access
            .into_unlocked()
            .map_err(map_application)?
            .prepare_audited_login_edit(
                item_id,
                wall_time_ms,
                failure_randomness,
                &application_store,
            )
            .map_err(map_application)?
            .into_preparation()
            .map_err(map_application)?;
        let input = match read_login_edit_input(host) {
            Ok(input) => input,
            Err(error) => {
                preparation
                    .record_audited_host_failure(&application_store)
                    .map_err(map_application)?;
                return Err(map_host(error));
            }
        };
        let mut mutation_random = [0_u8; REPLACE_ITEM_RANDOM_BYTES];
        if let Err(error) = host.fill_entropy(&mut mutation_random) {
            preparation
                .record_audited_host_failure(&application_store)
                .map_err(map_application)?;
            return Err(map_host(error));
        }
        preparation
            .complete_audited(
                input,
                ReplaceItemRandomnessV1::new(mutation_random),
                &application_store,
            )
            .map_err(map_application)?
            .into_operation()
            .map_err(map_application)?;
    } else {
        let preparation = access
            .into_unlocked()
            .map_err(map_application)?
            .prepare_login_edit(item_id)
            .map_err(map_application)?;
        let input = read_login_edit_input(host).map_err(map_host)?;
        let wall_time_ms = host.now_ms().map_err(map_host)?;
        let mut mutation_random = [0_u8; REPLACE_ITEM_RANDOM_BYTES];
        host.fill_entropy(&mut mutation_random).map_err(map_host)?;
        preparation
            .complete(
                input,
                wall_time_ms,
                ReplaceItemRandomnessV1::new(mutation_random),
                &application_store,
            )
            .map_err(map_application)?;
    }
    Ok(CliOutput::success(format!(
        "Item updated: {}\n",
        item_id.to_user_string()
    )))
}

fn read_login_edit_input(host: &dyn CliHost) -> Result<LoginEditInputV1, HostError> {
    let input = read_login_form(host)?;
    Ok(LoginEditInputV1::new(
        input.title,
        input.username,
        input.password,
        input.urls,
        input.notes,
    ))
}

fn item_show(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
) -> Result<CliOutput, CliFailure> {
    let (mut access, application_store) =
        authenticated_access(host, paths, writer, selected_vault)?;
    let item = if access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled()
    {
        let (wall_time_ms, randomness) = audited_access_inputs(host)?;
        access
            .into_unlocked()
            .map_err(map_application)?
            .audited_get_item(item_id, wall_time_ms, randomness, &application_store)
            .map_err(map_application)?
            .into_operation()
            .map_err(map_application)?
    } else {
        let result = access
            .as_unlocked()
            .and_then(|session| session.get_item(item_id));
        access.lock();
        result
            .map_err(map_application)?
            .ok_or(CliFailure::NotFound)?
    };
    render_item(item)
}

/// Store one file against one live item.
///
/// Ordering, and every step of it is load-bearing (VLT-PM47 §6.1). The source
/// is read and its name validated **before** the passphrase prompt, so a
/// person who named a missing file, a directory, or something over the ceiling
/// learns it immediately rather than after typing their master passphrase —
/// the position VLT-PM44 §2.3, VLT-PM45 §2.3, and VLT-PM46 §3.2 all put a
/// pre-flight check in, for the same reason.
///
/// The entropy block is sized from the file's length and reserved before
/// authentication like every other mutation's, and the plaintext is dropped at
/// the end of this function whether or not the attach succeeded.
fn attachment_add(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    source: &Path,
) -> Result<CliOutput, CliFailure> {
    let name = source
        .to_str()
        .ok_or(CliFailure::InvalidCommand)
        .and_then(|path| attachment_name_from_path(path).map_err(map_application))?;
    let contents = host.read_attachment_source(source).map_err(map_host)?;
    let random_bytes = attachment_random_bytes(contents.len() as u64).map_err(map_application)?;
    let mut random = Zeroizing::new(vec![0_u8; random_bytes]);
    host.fill_entropy(&mut random).map_err(map_host)?;
    let mutation_randomness = AttachmentRandomnessV1::new(random.to_vec(), contents.len() as u64)
        .map_err(map_application)?;
    let (wall_time_ms, failure_randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let attachment_id = access
        .into_unlocked()
        .map_err(map_application)?
        .audited_attach_attachment(
            item_id,
            name,
            &contents,
            wall_time_ms,
            mutation_randomness,
            failure_randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?;
    Ok(CliOutput::success(format!(
        "Attachment added: {}\n",
        attachment_id.to_user_string()
    )))
}

/// List one item's attachment metadata.
///
/// Non-secret output on ordinary standard output: identity, name, plaintext
/// byte length, and content hash. No confirmation ceremony, for the reason
/// `item show` needs none (VLT-PM47 §6.2).
fn attachment_list(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let summaries = access
        .into_unlocked()
        .map_err(map_application)?
        .audited_list_attachments(item_id, wall_time_ms, randomness, &application_store)
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?;
    if summaries.is_empty() {
        return Ok(CliOutput::success("No attachments.\n"));
    }
    let mut rendered = String::new();
    for summary in &summaries {
        rendered.push_str(&format!(
            "{}\tbytes={}\tsha256={}\tname={}\n",
            summary.attachment_id().to_user_string(),
            summary.total_plaintext_len(),
            hex_lower(summary.content_sha256()),
            // Every stored, peer-authorable string this CLI renders goes
            // through `quoted`, and the attachment name is the most
            // peer-authorable of them: in a synced vault it was typed on
            // another device. `validate_attachment_name` already refuses
            // Unicode category Cc, so an ANSI escape cannot get here — but it
            // admits Cf and Zl/Zp, so a right-to-left override or a line
            // separator can still make a name render as a different name, and
            // the operator picks which attachment to export by reading this
            // list. `escape_debug`, which `quoted` uses, escapes exactly that
            // set. Validation at the boundary is not allowed to be the only
            // gate for something printed to a terminal.
            quoted(summary.name()),
        ));
    }
    Ok(CliOutput::success(rendered))
}

/// Write one stored attachment back out as a plaintext file.
///
/// This is VLT-PM25's disclosure ceremony with a different final channel, and
/// the ordering below is that ceremony's (VLT-PM47 §6.3). Two things happen
/// before the passphrase prompt: the audit clock and randomness are reserved,
/// and — deliberately — nothing else, because the destination cannot be
/// meaningfully pre-checked without racing the write.
///
/// A refusal at the prompt, or a host failure collecting the answer, publishes
/// `Denied` and writes nothing. The plaintext is dropped and wiped at the end
/// of this function on every path.
fn attachment_export(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    attachment_id: AttachmentId,
    destination: &Path,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let (confirmed, host_error) = match host.confirm_attachment_export() {
        Ok(confirmed) => (confirmed, None),
        Err(error) => (false, Some(error)),
    };
    let exported = access
        .into_unlocked()
        .map_err(map_application)?
        .audited_export_attachment(
            item_id,
            attachment_id,
            SecretDisclosureIntentV1::InteractiveReveal { confirmed },
            wall_time_ms,
            randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_operation();
    if let Some(error) = host_error {
        // The same shape `totp code` uses: an unauthorized intent must have
        // been refused by the application, and anything else means the two
        // layers disagree about what just happened.
        if !matches!(exported, Err(ApplicationError::InvalidInput)) {
            return Err(CliFailure::Internal);
        }
        return Err(map_host(error));
    }
    let content = exported.map_err(map_application)?;
    crash::around_attachment_artifact(|| {
        host.write_attachment_export(destination, content.as_bytes())
    })
    .map_err(map_host)?;
    drop(content);
    Ok(CliOutput::success("Attachment written.\n"))
}

/// Render one hash as lowercase hexadecimal.
///
/// A content hash of plaintext the operator can already obtain, so this is not
/// a disclosure — but it is the value that makes the byte-identical round trip
/// checkable by hand, which is why it is rendered at all.
fn hex_lower(value: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut rendered = String::with_capacity(64);
    for byte in value {
        rendered.push(DIGITS[usize::from(byte >> 4)] as char);
        rendered.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    rendered
}

fn item_reveal(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    field: SecretFieldV1,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let (confirmed, confirmation_error) = match host.confirm_secret_reveal() {
        Ok(confirmed) => (confirmed, None),
        Err(error) => (false, Some(error)),
    };
    let disclosed = access
        .into_unlocked()
        .map_err(map_application)?
        .audited_reveal_current_item_field(
            item_id,
            field,
            SecretDisclosureIntentV1::InteractiveReveal { confirmed },
            wall_time_ms,
            randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_operation();
    if let Some(error) = confirmation_error {
        if !matches!(disclosed, Err(ApplicationError::InvalidInput)) {
            return Err(CliFailure::Internal);
        }
        return Err(map_host(error));
    }
    let secret = disclosed.map_err(map_application)?;
    deliver_revealed_secret(host, field, secret)?;
    Ok(CliOutput::success(""))
}

/// Show the current one-time code for one stored TOTP item.
///
/// The step order is VLT-PM45 §3.2, §4.1, and §5.3, not an implementation
/// detail, and three of the steps are where they are on purpose.
///
/// **`--copy`'s clipboard is checked first**, before the audit reservation and
/// before the passphrase prompt. That is exactly where VLT-PM45 §2.3's blanket
/// refusal used to sit, and it stays there for the same reason: making someone
/// unlock the vault and confirm a disclosure before telling them the delivery
/// is impossible would be worse than telling them immediately. Only the
/// condition narrowed, from "always" to "when this host has no clipboard"
/// (VLT-PM46 §3.2). The check spawns nothing, reads no clipboard, and publishes
/// no audit event, so a host without one costs a person nothing.
///
/// **Everything between the check and the delivery is unchanged.** The audit
/// event, its ordering, its outcomes, and the second clock reading are the same
/// for both output modes; `--copy` alters the last step and nothing else. The
/// confirmation prompt is the one visible difference, because it has to
/// describe a clipboard rather than this terminal (VLT-PM46 §3.1).
///
/// **The audit inputs are reserved before authentication**, unchanged from
/// `item_reveal`: VLT-PM15's ceremony requires the complete advisory time and
/// randomness for an attempt to exist before the attempt does.
///
/// **The clock is read a second time**, after unlock and after the confirmation
/// answer, immediately before the computation. The reserved reading is stale by
/// construction — an Argon2id derivation and a human reading a prompt sit
/// between the two, so several seconds is ordinary and a whole thirty-second
/// period is entirely reachable. Reusing the reserved reading would routinely
/// produce the *previous* code: six digits, correct-looking, and rejected by
/// the site. This is the single most likely way for this command to be subtly
/// and intermittently wrong, so the second reading is explicit here rather than
/// hidden inside the application.
///
/// Output is split by sensitivity. The code goes only to the controlling
/// terminal through the §14.6 reveal path. The remaining-validity line goes to
/// ordinary standard output, because it is a function of the clock and the
/// stored period and anyone with a watch can reproduce it — hiding a public
/// number on the private channel would make the command's non-secret output
/// invisible to a script and buy nothing.
fn totp_code(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    output: SecretOutputMode,
) -> Result<CliOutput, CliFailure> {
    if matches!(output, SecretOutputMode::Copy) {
        host.ensure_clipboard_available().map_err(map_host)?;
    }
    let (wall_time_ms, randomness) = audited_access_inputs(host)?;
    let AuthenticatedAccess {
        access,
        store: application_store,
        clipboard_clear_seconds,
    } = open_authenticated_access(host, paths, writer, selected_vault)?;
    let confirmation = match output {
        SecretOutputMode::Reveal => host.confirm_secret_reveal(),
        SecretOutputMode::Copy => host.confirm_secret_copy(),
    };
    let (confirmed, confirmation_error) = match confirmation {
        Ok(confirmed) => (confirmed, None),
        Err(error) => (false, Some(error)),
    };
    // VLT-PM45 §4.1. The fresh reading. It is taken even on the refusal path so
    // that a refusal and a success cost the same host calls in the same order,
    // and so that a later reordering cannot accidentally make the clock read
    // conditional on the answer.
    //
    // A clock failure *here* is folded into the same channel as a failure to
    // collect the confirmation, rather than returned with `?`. An early return
    // would be the one path through this command on which an authenticated
    // attempt reached the confirmation prompt and then left no audit row at
    // all — the exact "an access that happened and left no trace" outcome the
    // ceremony exists to prevent. Instead the attempt proceeds as unconfirmed,
    // publishes `Denied`, and only then returns the payload-free host error.
    // `code_time_ms` is unused on that path because an unauthorized intent
    // never reaches the selector; the placeholder is never a computed code.
    let (code_time_ms, clock_error) = match host.now_ms() {
        Ok(value) => (value, None),
        Err(error) => (0, Some(error)),
    };
    let confirmed = confirmed && clock_error.is_none();
    let host_error = confirmation_error.or(clock_error);
    let computed = access
        .into_unlocked()
        .map_err(map_application)?
        .audited_current_item_totp_code(
            item_id,
            SecretDisclosureIntentV1::InteractiveReveal { confirmed },
            code_time_ms,
            wall_time_ms,
            randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_operation();
    if let Some(error) = host_error {
        if !matches!(computed, Err(ApplicationError::InvalidInput)) {
            return Err(CliFailure::Internal);
        }
        return Err(map_host(error));
    }
    let code = computed.map_err(map_application)?;
    deliver_one_secret(host, output, code.code(), clipboard_clear_seconds)?;
    let remaining = code.remaining_seconds();
    drop(code);
    Ok(CliOutput::success(format!(
        "Code valid for {remaining} more seconds\n"
    )))
}

fn deliver_revealed_secret(
    host: &dyn CliHost,
    field: SecretFieldV1,
    secret: RevealedSecretV1,
) -> Result<(), CliFailure> {
    match (field, secret.encoding()) {
        (_, RevealedSecretEncodingV1::Utf8) => {
            let value =
                core::str::from_utf8(secret.as_bytes()).map_err(|_| CliFailure::Integrity)?;
            host.write_revealed_text(value).map_err(map_host)?;
        }
        (SecretFieldV1::TotpSecret, RevealedSecretEncodingV1::Bytes) => {
            let value = encode_totp_base32(secret.as_bytes());
            host.write_revealed_text(&value).map_err(map_host)?;
        }
        (_, RevealedSecretEncodingV1::Bytes) => return Err(CliFailure::Unsupported),
    }
    drop(secret);
    Ok(())
}

fn item_delete(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
) -> Result<CliOutput, CliFailure> {
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let audit_enabled = access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled();
    let (now_ms, failure_randomness) = if audit_enabled {
        let (wall_time_ms, randomness) = audited_access_inputs(host)?;
        (wall_time_ms, Some(randomness))
    } else {
        (host.now_ms().map_err(map_host)?, None)
    };
    let mut mutation_random = [0_u8; DELETE_ITEM_RANDOM_BYTES];
    host.fill_entropy(&mut mutation_random).map_err(map_host)?;
    let session = access.into_unlocked().map_err(map_application)?;
    if let Some(failure_randomness) = failure_randomness {
        session
            .audited_delete_current_item(
                item_id,
                now_ms,
                now_ms,
                DeleteItemRandomnessV1::new(mutation_random),
                failure_randomness,
                &application_store,
            )
            .map_err(map_application)?
            .into_operation()
            .map_err(map_application)?;
    } else {
        session
            .delete_current_item(
                item_id,
                now_ms,
                now_ms,
                DeleteItemRandomnessV1::new(mutation_random),
                &application_store,
            )
            .map_err(map_application)?;
    }
    Ok(CliOutput::success(format!(
        "Item deleted: {}\n",
        item_id.to_user_string()
    )))
}

fn history_list(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
) -> Result<CliOutput, CliFailure> {
    let (mut access, application_store) =
        authenticated_access(host, paths, writer, selected_vault)?;
    let result = if access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled()
    {
        let (wall_time_ms, randomness) = audited_access_inputs(host)?;
        access
            .into_unlocked()
            .map_err(map_application)?
            .audited_item_history(
                item_id,
                DEFAULT_ITEM_HISTORY_LIMIT,
                wall_time_ms,
                randomness,
                &application_store,
            )
            .map_err(map_application)?
            .into_operation()
    } else {
        let result = access
            .as_unlocked()
            .and_then(|session| session.item_history(item_id, DEFAULT_ITEM_HISTORY_LIMIT));
        access.lock();
        result
    };
    let history = result.map_err(map_application)?;
    if history.is_empty() {
        return Err(CliFailure::NotFound);
    }
    render_history(history)
}

fn render_history(history: Vec<ItemHistoryViewV1>) -> Result<CliOutput, CliFailure> {
    let mut output = String::new();
    for revision in history {
        output.push_str(&revision.revision_id().to_user_string());
        if let Some(item) = revision.redacted_item() {
            output.push_str("\tlive\tparents=");
            output.push_str(&revision.causal_parent_count().to_string());
            output.push_str("\tupdated=");
            output.push_str(&revision.advisory_time_ms().to_string());
            output.push('\t');
            output.push_str(item.schema.as_str());
            output.push('\t');
            output.push_str(&quoted(record_title(&item.record)));
        } else {
            output.push_str("\tdeleted\tparents=");
            output.push_str(&revision.causal_parent_count().to_string());
            output.push_str("\tdeleted=");
            output.push_str(&revision.advisory_time_ms().to_string());
        }
        output.push('\n');
    }
    Ok(CliOutput::success(output))
}

fn conflict_list(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let candidates = access
        .into_unlocked()
        .map_err(map_application)?
        .audited_conflict_candidates(item_id, wall_time_ms, randomness, &application_store)
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?;
    render_history(candidates)
}

fn conflict_reveal(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    revision_id: RevisionId,
    field: SecretFieldV1,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let (confirmed, confirmation_error) = match host.confirm_secret_reveal() {
        Ok(confirmed) => (confirmed, None),
        Err(error) => (false, Some(error)),
    };
    let disclosed = access
        .into_unlocked()
        .map_err(map_application)?
        .audited_reveal_conflict_candidate_field(
            item_id,
            revision_id,
            field,
            SecretDisclosureIntentV1::InteractiveReveal { confirmed },
            wall_time_ms,
            randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_operation();
    if let Some(error) = confirmation_error {
        if !matches!(disclosed, Err(ApplicationError::InvalidInput)) {
            return Err(CliFailure::Internal);
        }
        return Err(map_host(error));
    }
    let secret = disclosed.map_err(map_application)?;
    deliver_revealed_secret(host, field, secret)?;
    Ok(CliOutput::success(""))
}

fn conflict_choose(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    revision_id: RevisionId,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, failure_randomness) = audited_access_inputs(host)?;
    let mut mutation_random = [0_u8; RESOLVE_ITEM_CONFLICT_RANDOM_BYTES];
    host.fill_entropy(&mut mutation_random).map_err(map_host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    access
        .into_unlocked()
        .map_err(map_application)?
        .audited_resolve_item_conflict_for_item(
            item_id,
            revision_id,
            wall_time_ms,
            ResolveItemConflictRandomnessV1::new(mutation_random),
            failure_randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?;
    Ok(CliOutput::success(format!(
        "Conflict resolved: {}\n",
        item_id.to_user_string()
    )))
}

fn conflict_merge_login(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    base_revision: RevisionId,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, failure_randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let preparation = access
        .into_unlocked()
        .map_err(map_application)?
        .prepare_audited_login_conflict_merge(
            item_id,
            base_revision,
            wall_time_ms,
            failure_randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_preparation()
        .map_err(map_application)?;
    let input = match read_login_edit_input(host) {
        Ok(input) => input,
        Err(error) => {
            preparation
                .record_audited_host_failure(&application_store)
                .map_err(map_application)?;
            return Err(map_host(error));
        }
    };
    let mut mutation_random = [0_u8; RESOLVE_ITEM_CONFLICT_RANDOM_BYTES];
    if let Err(error) = host.fill_entropy(&mut mutation_random) {
        preparation
            .record_audited_host_failure(&application_store)
            .map_err(map_application)?;
        return Err(map_host(error));
    }
    preparation
        .complete_audited(
            input,
            ResolveItemConflictRandomnessV1::new(mutation_random),
            &application_store,
        )
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?;
    Ok(CliOutput::success(format!(
        "Conflict merged: {}\n",
        item_id.to_user_string()
    )))
}

fn conflict_merge_secure_note(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    base_revision: RevisionId,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, failure_randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let preparation = access
        .into_unlocked()
        .map_err(map_application)?
        .prepare_audited_secure_note_conflict_merge(
            item_id,
            base_revision,
            wall_time_ms,
            failure_randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_preparation()
        .map_err(map_application)?;
    let input = (|| {
        Ok::<_, HostError>(SecureNoteConflictMergeInputV1::new(
            host.read_secure_note_title()?,
            host.read_secure_note_body()?,
        ))
    })();
    let input = match input {
        Ok(input) => input,
        Err(error) => {
            preparation
                .record_audited_host_failure(&application_store)
                .map_err(map_application)?;
            return Err(map_host(error));
        }
    };
    let mut mutation_random = [0_u8; RESOLVE_ITEM_CONFLICT_RANDOM_BYTES];
    if let Err(error) = host.fill_entropy(&mut mutation_random) {
        preparation
            .record_audited_host_failure(&application_store)
            .map_err(map_application)?;
        return Err(map_host(error));
    }
    preparation
        .complete_audited(
            input,
            ResolveItemConflictRandomnessV1::new(mutation_random),
            &application_store,
        )
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?;
    Ok(CliOutput::success(format!(
        "Conflict merged: {}\n",
        item_id.to_user_string()
    )))
}

fn conflict_merge_card(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    base_revision: RevisionId,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, failure_randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let preparation = access
        .into_unlocked()
        .map_err(map_application)?
        .prepare_audited_card_conflict_merge(
            item_id,
            base_revision,
            wall_time_ms,
            failure_randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_preparation()
        .map_err(map_application)?;
    let input = (|| {
        Ok::<_, HostError>(CardConflictMergeInputV1::new(
            host.read_card_title()?,
            host.read_card_holder()?,
            host.read_card_number()?,
            host.read_card_expiry_month()?,
            host.read_card_expiry_year()?,
            host.read_card_cvv()?,
            host.read_card_billing_postal_code()?,
        ))
    })();
    let input = match input {
        Ok(input) => input,
        Err(error) => {
            preparation
                .record_audited_host_failure(&application_store)
                .map_err(map_application)?;
            return Err(map_host(error));
        }
    };
    let mut mutation_random = [0_u8; RESOLVE_ITEM_CONFLICT_RANDOM_BYTES];
    if let Err(error) = host.fill_entropy(&mut mutation_random) {
        preparation
            .record_audited_host_failure(&application_store)
            .map_err(map_application)?;
        return Err(map_host(error));
    }
    preparation
        .complete_audited(
            input,
            ResolveItemConflictRandomnessV1::new(mutation_random),
            &application_store,
        )
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?;
    Ok(CliOutput::success(format!(
        "Conflict merged: {}\n",
        item_id.to_user_string()
    )))
}

fn conflict_merge_api_key(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    base_revision: RevisionId,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, failure_randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let preparation = access
        .into_unlocked()
        .map_err(map_application)?
        .prepare_audited_api_key_conflict_merge(
            item_id,
            base_revision,
            wall_time_ms,
            failure_randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_preparation()
        .map_err(map_application)?;
    // The scope and expiry lines travel to the application exactly as typed:
    // the audited preparation, not the CLI, is what turns them into a record,
    // so an invalid form is recorded before its error is ever returned.
    let input = (|| {
        Ok::<_, HostError>(ApiKeyConflictMergeInputV1::new(
            host.read_api_key_label()?,
            host.read_api_key_service()?,
            host.read_api_key_token()?,
            host.read_api_key_scopes()?,
            host.read_api_key_expiry()?,
        ))
    })();
    let input = match input {
        Ok(input) => input,
        Err(error) => {
            preparation
                .record_audited_host_failure(&application_store)
                .map_err(map_application)?;
            return Err(map_host(error));
        }
    };
    let mut mutation_random = [0_u8; RESOLVE_ITEM_CONFLICT_RANDOM_BYTES];
    if let Err(error) = host.fill_entropy(&mut mutation_random) {
        preparation
            .record_audited_host_failure(&application_store)
            .map_err(map_application)?;
        return Err(map_host(error));
    }
    preparation
        .complete_audited(
            input,
            ResolveItemConflictRandomnessV1::new(mutation_random),
            &application_store,
        )
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?;
    Ok(CliOutput::success(format!(
        "Conflict merged: {}\n",
        item_id.to_user_string()
    )))
}

fn conflict_merge_database_credential(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    base_revision: RevisionId,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, failure_randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let preparation = access
        .into_unlocked()
        .map_err(map_application)?
        .prepare_audited_database_credential_conflict_merge(
            item_id,
            base_revision,
            wall_time_ms,
            failure_randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_preparation()
        .map_err(map_application)?;
    // The engine and port lines travel to the application exactly as typed:
    // the audited preparation, not the CLI, is what turns them into a record,
    // so an invalid form is recorded before its error is ever returned.
    let input = (|| {
        Ok::<_, HostError>(DatabaseCredentialConflictMergeInputV1::new(
            host.read_database_label()?,
            host.read_database_engine()?,
            host.read_database_host()?,
            host.read_database_port()?,
            host.read_database_name()?,
            host.read_database_username()?,
            host.read_database_password()?,
        ))
    })();
    let input = match input {
        Ok(input) => input,
        Err(error) => {
            preparation
                .record_audited_host_failure(&application_store)
                .map_err(map_application)?;
            return Err(map_host(error));
        }
    };
    let mut mutation_random = [0_u8; RESOLVE_ITEM_CONFLICT_RANDOM_BYTES];
    if let Err(error) = host.fill_entropy(&mut mutation_random) {
        preparation
            .record_audited_host_failure(&application_store)
            .map_err(map_application)?;
        return Err(map_host(error));
    }
    preparation
        .complete_audited(
            input,
            ResolveItemConflictRandomnessV1::new(mutation_random),
            &application_store,
        )
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?;
    Ok(CliOutput::success(format!(
        "Conflict merged: {}\n",
        item_id.to_user_string()
    )))
}

fn conflict_merge_totp(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    base_revision: RevisionId,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, failure_randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let preparation = access
        .into_unlocked()
        .map_err(map_application)?
        .prepare_audited_totp_conflict_merge(
            item_id,
            base_revision,
            wall_time_ms,
            failure_randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_preparation()
        .map_err(map_application)?;
    // The Base32 seed line and every parameter travel to the application
    // exactly as typed: the audited preparation, not the CLI, is what decodes
    // and turns them into a record, so an invalid form is recorded before its
    // error is ever returned.
    let input = (|| {
        Ok::<_, HostError>(TotpConflictMergeInputV1::new(
            host.read_totp_label()?,
            host.read_totp_issuer()?,
            host.read_totp_secret()?,
            host.read_totp_algorithm()?,
            host.read_totp_digits()?,
            host.read_totp_period()?,
        ))
    })();
    let input = match input {
        Ok(input) => input,
        Err(error) => {
            preparation
                .record_audited_host_failure(&application_store)
                .map_err(map_application)?;
            return Err(map_host(error));
        }
    };
    let mut mutation_random = [0_u8; RESOLVE_ITEM_CONFLICT_RANDOM_BYTES];
    if let Err(error) = host.fill_entropy(&mut mutation_random) {
        preparation
            .record_audited_host_failure(&application_store)
            .map_err(map_application)?;
        return Err(map_host(error));
    }
    preparation
        .complete_audited(
            input,
            ResolveItemConflictRandomnessV1::new(mutation_random),
            &application_store,
        )
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?;
    Ok(CliOutput::success(format!(
        "Conflict merged: {}\n",
        item_id.to_user_string()
    )))
}

fn conflict_merge_opaque(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    base_revision: RevisionId,
) -> Result<CliOutput, CliFailure> {
    let (wall_time_ms, failure_randomness) = audited_access_inputs(host)?;
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let preparation = access
        .into_unlocked()
        .map_err(map_application)?
        .prepare_audited_opaque_conflict_merge(
            item_id,
            base_revision,
            wall_time_ms,
            failure_randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_preparation()
        .map_err(map_application)?;
    // One hidden prompt is the whole form: an opaque record has no schema this
    // product can turn into a field list, and the content type it will keep is
    // the base's rather than anything the terminal could offer. The line
    // travels to the application exactly as typed, so the audited preparation
    // decodes it and an invalid payload is recorded before its error returns.
    let input = host.read_opaque_payload();
    let input = match input {
        Ok(payload) => OpaqueConflictMergeInputV1::new(payload),
        Err(error) => {
            preparation
                .record_audited_host_failure(&application_store)
                .map_err(map_application)?;
            return Err(map_host(error));
        }
    };
    let mut mutation_random = [0_u8; RESOLVE_ITEM_CONFLICT_RANDOM_BYTES];
    if let Err(error) = host.fill_entropy(&mut mutation_random) {
        preparation
            .record_audited_host_failure(&application_store)
            .map_err(map_application)?;
        return Err(map_host(error));
    }
    preparation
        .complete_audited(
            input,
            ResolveItemConflictRandomnessV1::new(mutation_random),
            &application_store,
        )
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?;
    Ok(CliOutput::success(format!(
        "Conflict merged: {}\n",
        item_id.to_user_string()
    )))
}

fn history_restore(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    item_id: ItemId,
    revision_id: RevisionId,
) -> Result<CliOutput, CliFailure> {
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let audit_enabled = access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled();
    let (now_ms, failure_randomness) = if audit_enabled {
        let (wall_time_ms, randomness) = audited_access_inputs(host)?;
        (wall_time_ms, Some(randomness))
    } else {
        (host.now_ms().map_err(map_host)?, None)
    };
    let mut mutation_random = [0_u8; RESTORE_ITEM_RANDOM_BYTES];
    host.fill_entropy(&mut mutation_random).map_err(map_host)?;
    let session = access.into_unlocked().map_err(map_application)?;
    if let Some(failure_randomness) = failure_randomness {
        session
            .audited_restore_item_for_item(
                item_id,
                revision_id,
                DEFAULT_ITEM_HISTORY_LIMIT,
                now_ms,
                RestoreItemRandomnessV1::new(mutation_random),
                failure_randomness,
                &application_store,
            )
            .map_err(map_application)?
            .into_operation()
            .map_err(map_application)?;
    } else {
        session
            .restore_item_for_item(
                item_id,
                revision_id,
                DEFAULT_ITEM_HISTORY_LIMIT,
                now_ms,
                RestoreItemRandomnessV1::new(mutation_random),
                &application_store,
            )
            .map_err(map_application)?;
    }
    Ok(CliOutput::success(format!(
        "Item restored: {}\n",
        item_id.to_user_string()
    )))
}

fn record_title(record: &RedactedRecordView) -> &str {
    match record {
        RedactedRecordView::Login { title, .. }
        | RedactedRecordView::SecureNote { title, .. }
        | RedactedRecordView::Card { title, .. } => title,
        RedactedRecordView::TotpSeed { label, .. }
        | RedactedRecordView::ApiKey { label, .. }
        | RedactedRecordView::DatabaseCredential { label, .. } => label,
        // Neither an opaque nor a quarantined record has a title field to
        // show, so both fall back to their (always-present) declared
        // content type — `item list` still names the item instead of
        // showing a blank column, which matters most for `Quarantined`:
        // it is the one signal in the list that this item exists and is
        // broken, rather than the item silently vanishing from the list.
        RedactedRecordView::Opaque { content_type, .. }
        | RedactedRecordView::Quarantined { content_type, .. } => content_type.as_str(),
    }
}

fn render_item(item: RedactedItemView) -> Result<CliOutput, CliFailure> {
    let mut output = format!(
        "Item: {}\nType: {}\n",
        item.item_id.to_user_string(),
        item.schema.as_str(),
    );
    match &item.record {
        RedactedRecordView::Login {
            title,
            username,
            urls,
            has_notes,
            ..
        } => {
            output.push_str("Title: ");
            output.push_str(&quoted(title));
            output.push_str("\nUsername: ");
            output.push_str(&quoted(username));
            output.push('\n');
            if urls.is_empty() {
                output.push_str("URL: none\n");
            } else {
                for url in urls {
                    output.push_str("URL: ");
                    output.push_str(&quoted(url));
                    output.push('\n');
                }
            }
            output.push_str("Password: <redacted>\nNotes: ");
            output.push_str(if *has_notes { "present\n" } else { "absent\n" });
        }
        RedactedRecordView::SecureNote { title, .. } => {
            output.push_str("Title: ");
            output.push_str(&quoted(title));
            output.push_str("\nBody: <redacted>\n");
        }
        RedactedRecordView::Card {
            title,
            holder,
            last_four,
            expiry_month,
            expiry_year,
            has_billing_zip,
            ..
        } => {
            output.push_str("Title: ");
            output.push_str(&quoted(title));
            output.push_str("\nCardholder: ");
            output.push_str(&quoted(holder));
            output.push_str("\nLast four: ");
            output.push_str(&quoted(last_four));
            output.push_str(&format!("\nExpiry: {expiry_month:02}/{expiry_year:04}\n"));
            output.push_str("Card number: <redacted>\nCVV: <redacted>\n");
            output.push_str("Billing postal code: ");
            output.push_str(if *has_billing_zip {
                "present\n"
            } else {
                "absent\n"
            });
        }
        RedactedRecordView::TotpSeed {
            label,
            issuer,
            algorithm,
            digits,
            period,
            ..
        } => {
            output.push_str("Label: ");
            output.push_str(&quoted(label));
            output.push_str("\nIssuer: ");
            match issuer {
                Some(issuer) => output.push_str(&quoted(issuer)),
                None => output.push_str("none"),
            }
            output.push_str("\nAlgorithm: ");
            output.push_str(algorithm);
            output.push_str(&format!(
                "\nDigits: {digits}\nPeriod: {period}\nSecret: <redacted>\n"
            ));
        }
        RedactedRecordView::ApiKey {
            label,
            service,
            scopes,
            expires_at,
            ..
        } => {
            output.push_str("Label: ");
            output.push_str(&quoted(label));
            output.push_str("\nService: ");
            output.push_str(&quoted(service));
            output.push('\n');
            if scopes.is_empty() {
                output.push_str("Scopes: none\n");
            } else {
                for scope in scopes {
                    output.push_str("Scope: ");
                    output.push_str(&quoted(scope));
                    output.push('\n');
                }
            }
            output.push_str("Expiry: ");
            match expires_at {
                Some(seconds) => output.push_str(&seconds.to_string()),
                None => output.push_str("none"),
            }
            output.push_str("\nToken: <redacted>\n");
        }
        RedactedRecordView::DatabaseCredential {
            label,
            engine,
            host,
            port,
            database,
            username,
            expires_at,
            has_lease_id,
            ..
        } => {
            output.push_str("Label: ");
            output.push_str(&quoted(label));
            output.push_str("\nEngine: ");
            output.push_str(&quoted(engine));
            output.push_str("\nHost: ");
            output.push_str(&quoted(host));
            output.push_str(&format!("\nPort: {port}\nDatabase: "));
            match database {
                Some(database) => output.push_str(&quoted(database)),
                None => output.push_str("none"),
            }
            output.push_str("\nUsername: ");
            output.push_str(&quoted(username));
            output.push_str("\nLease: ");
            output.push_str(if *has_lease_id { "present" } else { "absent" });
            output.push_str("\nExpiry: ");
            match expires_at {
                Some(seconds) => output.push_str(&seconds.to_string()),
                None => output.push_str("none"),
            }
            output.push_str("\nPassword: <redacted>\n");
        }
        // Unlike `Opaque` (an ordinary content type this build simply
        // doesn't have a renderer for, and therefore declines with
        // `Unsupported`), a quarantined item's declared type IS
        // recognised — its payload just doesn't parse as that type's
        // schema. There is no per-field detail to show, so `item show`
        // succeeds with a placeholder instead of erroring: an operator
        // asking to see item X should learn that X exists and is broken,
        // not receive an error that reads the same as "this command
        // doesn't support that kind of item yet."
        RedactedRecordView::Quarantined { reason, .. } => {
            output.push_str("Content: could not be read (");
            output.push_str(reason);
            output.push_str(")\n");
        }
        _ => return Err(CliFailure::Unsupported),
    }
    output.push_str(if item.favorite {
        "Favorite: yes\n"
    } else {
        "Favorite: no\n"
    });
    output.push_str(&format!("Updated: {}\n", item.updated_at_ms));
    Ok(CliOutput::success(output))
}

fn quoted(value: &str) -> String {
    format!("{value:?}")
}

fn init(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    vault_name: ConfigName,
    storage_name: ConfigName,
) -> Result<CliOutput, CliFailure> {
    match writer.load_config().map_err(map_local_host)? {
        Some(exact_config) => resume_init(host, paths, &exact_config, vault_name, storage_name),
        None => begin_init(host, paths, writer, vault_name, storage_name),
    }
}

fn begin_init(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    vault_name: ConfigName,
    storage_name: ConfigName,
) -> Result<CliOutput, CliFailure> {
    let passphrase = host.read_new_passphrase().map_err(map_host)?;
    let mut random_bytes = [0_u8; AUDITED_GENERATION_ZERO_RANDOM_BYTES];
    host.fill_entropy(&mut random_bytes).map_err(map_host)?;
    let (memory_kib, iterations, lanes) = host.generation_zero_kdf();
    let policy = GenerationZeroPolicyV1::new(
        memory_kib,
        iterations,
        lanes,
        host.now_ms().map_err(map_host)?,
    )
    .map_err(map_application)?;
    let prepared = prepare_audited_generation_zero(
        passphrase,
        policy,
        AuditedGenerationZeroRandomness::new(random_bytes),
    )
    .map_err(map_application)?;
    let locator = prepared.bootstrap_locator();
    let exact_prepared = prepared.owner_state().encode().map_err(map_application)?;
    let application_store = application_store(paths);

    // There is no configuration yet, so nothing on this platform home can
    // legitimately reference any locator: any `PreparedInit` journal already
    // sitting in the local-state namespace is provably the unreachable
    // remainder of an earlier generation zero that crashed before its own
    // configuration write ever landed (VLT-PM41 §8). Reclaim it before this
    // attempt installs its own journal under a different random locator.
    application_store
        .reclaim_orphaned_preparations(&BTreeSet::new())
        .map_err(map_local_state)?;

    // Install the retry journal before making its random locator discoverable.
    // A crash before config publication therefore leaves only unreachable
    // opaque data; a crash after publication always has exact recovery bytes.
    application_store
        .compare_exchange(locator, None, &exact_prepared)
        .map_err(map_local_state)?;
    let config = initial_config(paths, locator, vault_name, storage_name)?;
    crash::around_config_create(|| writer.create_config(render_config(&config).as_bytes()))
        .map_err(map_local_host)?;

    let repository_factory = repository_factory(paths.object_root());
    complete_generation_zero(
        prepared,
        &application_store,
        &application_store,
        &repository_factory,
    )
    .map_err(map_application)?;
    Ok(CliOutput::success("Vault initialized.\n"))
}

fn resume_init(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    exact_config: &[u8],
    vault_name: ConfigName,
    storage_name: ConfigName,
) -> Result<CliOutput, CliFailure> {
    let config = decode_config(exact_config)?;
    if config.default_vault() != &vault_name {
        return Err(CliFailure::AlreadyInitialized);
    }
    let vault = configured_vault(paths, &config, None)?;
    if vault.local_store() != &storage_name {
        return Err(CliFailure::AlreadyInitialized);
    }
    let locator = application_locator(vault.locator());
    let application_store = application_store(paths);
    let exact_state = application_store
        .load(locator)
        .map_err(map_local_state)?
        .ok_or(CliFailure::Integrity)?;
    let state = LocalVaultStateV1::decode(&exact_state).map_err(map_application)?;
    let LocalVaultStateV1::PreparedInit(_) = state else {
        return match state {
            LocalVaultStateV1::Active(_) => Err(CliFailure::AlreadyInitialized),
            LocalVaultStateV1::PendingPublication { .. }
            | LocalVaultStateV1::PendingRotation(_) => {
                resume_interrupted_write(host, &config, vault, locator, &application_store)
            }
            LocalVaultStateV1::PreparedInit(_) => unreachable!(),
        };
    };
    let passphrase = host.read_existing_passphrase().map_err(map_host)?;
    let prepared = rehydrate_prepared_init(passphrase, state).map_err(map_application)?;
    let repository_factory = configured_repository_factory(&config, vault)?;
    complete_generation_zero(
        prepared,
        &application_store,
        &application_store,
        &repository_factory,
    )
    .map_err(map_application)?;
    Ok(CliOutput::success("Vault initialized.\n"))
}

/// Finish an interrupted durable write found by a resume path.
///
/// VLT-PM42. `init` and `vault create` both mean "finish whatever was
/// interrupted here", and both used to refuse a `PendingPublication` with the
/// conflict class. That refusal answered the right observation the wrong way:
/// the vault's *creation* had indeed finished, so there was no generation zero
/// left to resume — a later mutation had been cut short instead. A pending
/// publication is the same promise one generation on, and these are the verbs
/// a stuck person retries.
///
/// VLT-PM43 adds the second journal, an interrupted passphrase rotation, to the
/// same sentence. The passphrase collected below is used only by the unlock
/// that follows the repair: a rotation roll-forward consumes none, so a person
/// who reaches here after an interrupted rotation must type the *new*
/// passphrase — the one they had just confirmed when the machine stopped.
///
/// The repaired vault is opened before success is reported, so "recovered"
/// means a real authenticated open of the repaired durable bytes succeeded,
/// not merely that a write returned.
fn resume_interrupted_write(
    host: &dyn CliHost,
    config: &VaultPmConfigV1,
    vault: &VaultConfigV1,
    locator: BootstrapLocator,
    application_store: &StorageCoreApplicationStore<LocalBackend>,
) -> Result<CliOutput, CliFailure> {
    let repository_factory = configured_repository_factory(config, vault)?;
    let passphrase = host.read_existing_passphrase().map_err(map_host)?;
    let mut access = VaultAccessV1::locked(locator);
    access
        .unlock_recovering_pending_publication(
            passphrase,
            application_store,
            application_store,
            &repository_factory,
        )
        .map_err(map_application)?;
    access.lock();
    Ok(CliOutput::success("Vault recovered.\n"))
}

fn vault_create(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    vault_name: ConfigName,
) -> Result<CliOutput, CliFailure> {
    let exact_config = writer
        .load_config()
        .map_err(map_local_host)?
        .ok_or(CliFailure::InvalidCommand)?;
    let config = decode_config(&exact_config)?;
    if config.select_vault(Some(&vault_name)).is_some() {
        return resume_vault_create(host, paths, &config, &vault_name);
    }

    let source = configured_vault(paths, &config, None)?;
    let passphrase = host.read_new_passphrase().map_err(map_host)?;
    let mut random_bytes = [0_u8; AUDITED_GENERATION_ZERO_RANDOM_BYTES];
    host.fill_entropy(&mut random_bytes).map_err(map_host)?;
    let (memory_kib, iterations, lanes) = host.generation_zero_kdf();
    let policy = GenerationZeroPolicyV1::new(
        memory_kib,
        iterations,
        lanes,
        host.now_ms().map_err(map_host)?,
    )
    .map_err(map_application)?;
    let prepared = prepare_audited_generation_zero(
        passphrase,
        policy,
        AuditedGenerationZeroRandomness::new(random_bytes),
    )
    .map_err(map_application)?;
    let locator = prepared.bootstrap_locator();
    let exact_prepared = prepared.owner_state().encode().map_err(map_application)?;
    let application_store = application_store(paths);

    // Every locator this configuration currently names is live and must be
    // left untouched; anything else already sitting in the local-state
    // namespace in `PreparedInit` is the unreachable remainder of an earlier
    // `vault create` that crashed before its own configuration write landed
    // (the same VLT-PM41 §8 gap `init` closes above). Reclaim it before this
    // attempt installs its own journal under a different random locator.
    let live_locators: BTreeSet<BootstrapLocator> = config
        .vaults()
        .values()
        .map(|vault| application_locator(vault.locator()))
        .collect();
    application_store
        .reclaim_orphaned_preparations(&live_locators)
        .map_err(map_local_state)?;

    // The exact encrypted creation trace and retry journal become durable
    // before the new random locator is made discoverable in configuration.
    application_store
        .compare_exchange(locator, None, &exact_prepared)
        .map_err(map_local_state)?;

    let target_root = target_object_root(paths, locator.as_bytes());
    let target_location = target_root.to_str().ok_or(CliFailure::Unsupported)?;
    let target_storage_name = target_storage_name(locator.as_bytes())?;
    let target_storage = StorageConfigV1::new(
        StorageKind::Filesystem,
        StorageLocation::new(target_location).map_err(|_| CliFailure::Unsupported)?,
        CredentialRef::none(),
    );
    let target = VaultConfigV1::new(
        ConfigVaultLocator::new(*locator.as_bytes()),
        target_storage_name.clone(),
        Vec::new(),
        source.auto_lock_seconds(),
        source.clipboard_clear_seconds(),
    )
    .map_err(|_| CliFailure::Internal)?;
    let mut vaults = config.vaults().clone();
    if vaults.insert(vault_name, target).is_some() {
        return Err(CliFailure::Conflict);
    }
    let mut storage = config.storage().clone();
    if storage
        .insert(target_storage_name, target_storage)
        .is_some()
    {
        return Err(CliFailure::Conflict);
    }
    let replacement = VaultPmConfigV1::new(config.default_vault().clone(), vaults, storage)
        .map_err(|_| CliFailure::Internal)?;
    let rendered = render_config(&replacement);
    crash::around_config_replace(|| {
        writer.compare_exchange_config(&exact_config, rendered.as_bytes())
    })
    .map_err(map_local_host)?;

    let repository_factory = repository_factory(&target_root);
    complete_generation_zero(
        prepared,
        &application_store,
        &application_store,
        &repository_factory,
    )
    .map_err(map_application)?;
    Ok(CliOutput::success("Vault target created.\n"))
}

fn resume_vault_create(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    config: &VaultPmConfigV1,
    vault_name: &ConfigName,
) -> Result<CliOutput, CliFailure> {
    let vault = configured_vault(paths, config, Some(vault_name))?;
    let locator = application_locator(vault.locator());
    let application_store = application_store(paths);
    let exact_state = application_store
        .load(locator)
        .map_err(map_local_state)?
        .ok_or(CliFailure::Integrity)?;
    let state = LocalVaultStateV1::decode(&exact_state).map_err(map_application)?;
    let LocalVaultStateV1::PreparedInit(_) = state else {
        return match state {
            LocalVaultStateV1::Active(_) => Err(CliFailure::AlreadyInitialized),
            LocalVaultStateV1::PendingPublication { .. }
            | LocalVaultStateV1::PendingRotation(_) => {
                resume_interrupted_write(host, config, vault, locator, &application_store)
            }
            LocalVaultStateV1::PreparedInit(_) => unreachable!(),
        };
    };
    let passphrase = host.read_existing_passphrase().map_err(map_host)?;
    let prepared = rehydrate_prepared_init(passphrase, state).map_err(map_application)?;
    let repository_factory = configured_repository_factory(config, vault)?;
    complete_generation_zero(
        prepared,
        &application_store,
        &application_store,
        &repository_factory,
    )
    .map_err(map_application)?;
    Ok(CliOutput::success("Vault target created.\n"))
}

fn status(
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    json: bool,
) -> Result<CliOutput, CliFailure> {
    let Some(exact_config) = writer.load_config().map_err(map_local_host)? else {
        return Ok(render_status_label("uninitialized", json));
    };
    let config = decode_config(&exact_config)?;
    let vault = configured_vault(paths, &config, selected_vault)?;
    let locator = application_locator(vault.locator());
    let application_store = application_store(paths);
    let access = VaultAccessV1::locked(locator);
    let report = access.status(&application_store).map_err(map_application)?;
    let label = match report.state() {
        VaultStatusStateV1::Absent => "uninitialized",
        VaultStatusStateV1::Prepared => "initializing",
        VaultStatusStateV1::Locked => "locked",
        VaultStatusStateV1::Unlocked => "unlocked",
        VaultStatusStateV1::RecoveryRequired => "recovery_required",
    };
    Ok(render_status_label(label, json))
}

/// Collect a new master passphrase and re-wrap the vault root key under it.
///
/// VLT-PM43. The order of the two prompts is the whole safety argument. The
/// *current* passphrase comes first, because it is the authentication, and
/// because a person who cannot produce it must be told so before being asked to
/// invent a replacement. The *new* one is collected and confirmed second,
/// against an already unlocked vault, so a typo is caught while the old
/// passphrase is still the only one that means anything.
///
/// Nothing durable happens until both are in hand and the next bootstrap is
/// built and signed. Every failure up to that point leaves a vault the current
/// passphrase still opens.
///
/// VLT-PM48 §6. Unlike every other authenticated command, this one never
/// asks a running agent for the current passphrase — it always prompts, the
/// same way it always has. `vault-pm shell` refuses `passphrase rotate`
/// outright for a closely related reason (VLT-PM43 §3.1): a retained
/// authenticator's whole premise is that it still opens the vault, and a
/// rotation is precisely the event that can make that false. The agent
/// cannot be refused the same way — it is a legitimate way to *reach* this
/// command, not a session it runs inside — so instead this is the one place
/// that always collects its own current passphrase fresh, rather than reuse
/// a cached one, however current that cache happens to be. A rotation is a
/// deliberate enough act that proving knowledge of the current passphrase
/// again is a feature, not friction.
fn passphrase_rotate(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<CliOutput, CliFailure> {
    let exact_config = writer
        .load_config()
        .map_err(map_local_host)?
        .ok_or(CliFailure::InvalidCommand)?;
    let config = decode_config(&exact_config)?;
    let vault = configured_vault(paths, &config, selected_vault)?;
    let locator = application_locator(vault.locator());
    let application_store = application_store(paths);
    let repository_factory = configured_repository_factory(&config, vault)?;

    // Reserved before authentication, exactly as `export` reserves its audit
    // inputs, so that a failure to collect the new passphrase can still be
    // recorded without asking the host for anything new at the worst moment.
    let (wall_time_ms, audit_randomness) = audited_access_inputs(host)?;
    let mut rotation_random = [0_u8; PASSPHRASE_ROTATION_RANDOM_BYTES];
    host.fill_entropy(&mut rotation_random).map_err(map_host)?;
    let (memory_kib, iterations, lanes) = host.generation_zero_kdf();
    let policy =
        PassphraseRotationPolicyV1::new(memory_kib, iterations, lanes).map_err(map_application)?;

    let rotate_vault_name = selected_vault
        .cloned()
        .unwrap_or_else(|| config.default_vault().clone());
    let current_passphrase = host.read_existing_passphrase().map_err(map_host)?;
    let mut access = VaultAccessV1::locked(locator);
    // VLT-PM42. A rotation must describe a settled vault: the bootstrap it
    // signs pins the state an interrupted publication may still be moving.
    access
        .unlock_recovering_pending_publication(
            Zeroizing::new(current_passphrase.to_vec()),
            &application_store,
            &application_store,
            &repository_factory,
        )
        .map_err(map_application)?;
    // Read after the recovering unlock, never before: a replay can advance the
    // durable bootstrap, and signing a successor to a stale one would be
    // refused by the store at the worst possible moment.
    let exact_bootstrap = application_store
        .load_latest(locator)
        .map_err(map_bootstrap_store)?
        .ok_or(CliFailure::Integrity)?;
    let audit_enabled = access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled();

    let new_passphrase = match host.read_new_passphrase() {
        Ok(passphrase) => passphrase,
        Err(error) => {
            if audit_enabled {
                access
                    .into_unlocked()
                    .map_err(map_application)?
                    .record_audited_passphrase_rotation_host_failure(
                        wall_time_ms,
                        audit_randomness,
                        &application_store,
                    )
                    .map_err(map_application)?;
            }
            return Err(map_host(error));
        }
    };
    let randomness = PassphraseRotationRandomnessV1::new(rotation_random);

    let unlocked = access.into_unlocked().map_err(map_application)?;
    if audit_enabled {
        unlocked
            .audited_rotate_passphrase(
                &exact_bootstrap,
                &current_passphrase,
                &new_passphrase,
                policy,
                randomness,
                wall_time_ms,
                audit_randomness,
                &application_store,
                &application_store,
            )
            .map_err(map_application)?;
    } else {
        unlocked
            .rotate_passphrase(
                &exact_bootstrap,
                &current_passphrase,
                &new_passphrase,
                policy,
                randomness,
                &application_store,
                &application_store,
            )
            .map_err(map_application)?;
    }
    // VLT-PM48. A successful rotation makes the agent's cached passphrase for
    // this vault wrong, immediately and for certain — unlike the general
    // `Locked`-triggered self-heal in `execute`, there is no ambiguity to
    // wait out here. Forgetting it now means the very next opportunistic
    // lookup falls back to a prompt instead of trying (and failing with) the
    // password that no longer opens this vault. Best effort: an agent that
    // is not running has nothing to forget.
    agent::forget_cached_passphrase_on_rejection(paths, &rotate_vault_name);
    Ok(CliOutput::success("Vault passphrase rotated.\n"))
}

fn audit_enable(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<CliOutput, CliFailure> {
    let (mut access, application_store) =
        authenticated_access(host, paths, writer, selected_vault)?;
    if access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled()
    {
        access.lock();
        return Ok(CliOutput::success("Audit: already enabled.\n"));
    }
    let (wall_time_ms, randomness) = audited_access_inputs(host)?;
    access
        .into_unlocked()
        .map_err(map_application)?
        .activate_audit_epoch(wall_time_ms, randomness, &application_store)
        .map_err(map_application)?;
    Ok(CliOutput::success("Audit: enabled.\n"))
}

fn audit_verify(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<CliOutput, CliFailure> {
    let exact_config = writer
        .load_config()
        .map_err(map_local_host)?
        .ok_or(CliFailure::InvalidCommand)?;
    let config = decode_config(&exact_config)?;
    let vault = configured_vault(paths, &config, selected_vault)?;
    let locator = application_locator(vault.locator());
    let application_store = application_store(paths);
    let repository_factory = configured_repository_factory(&config, vault)?;
    let mut access = VaultAccessV1::locked(locator);
    let audit_vault_name = selected_vault
        .cloned()
        .unwrap_or_else(|| config.default_vault().clone());
    let passphrase = agent::passphrase_for(host, paths, &audit_vault_name).map_err(map_host)?;
    // VLT-PM42. `audit verify` publishes an audit-only commit of its own
    // through the very path a crash interrupts, so it finishes an outstanding
    // publication before starting another.
    access
        .unlock_recovering_pending_publication(
            passphrase,
            &application_store,
            &application_store,
            &repository_factory,
        )
        .map_err(map_application)?;
    let result = if access
        .as_unlocked()
        .map_err(map_application)?
        .audit_enabled()
    {
        let (wall_time_ms, randomness) = audited_access_inputs(host)?;
        access
            .into_unlocked()
            .map_err(map_application)?
            .audited_verify(wall_time_ms, randomness, &application_store)
            .map_err(map_application)?
            .into_operation()
    } else {
        let result = access
            .as_unlocked()
            .and_then(|session| session.audit_verify());
        access.lock();
        result
    };
    let report = result.map_err(map_application)?;
    Ok(render_audit(report))
}

fn audit_list(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
) -> Result<CliOutput, CliFailure> {
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let (wall_time_ms, randomness) = audited_access_inputs(host)?;
    let events = access
        .into_unlocked()
        .map_err(map_application)?
        .audited_audit_history(
            DEFAULT_AUDIT_HISTORY_LIMIT,
            wall_time_ms,
            randomness,
            &application_store,
        )
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?;
    Ok(render_audit_events(events))
}

fn audit_show(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    trace_id: OperationId,
) -> Result<CliOutput, CliFailure> {
    let (access, application_store) = authenticated_access(host, paths, writer, selected_vault)?;
    let (wall_time_ms, randomness) = audited_access_inputs(host)?;
    let event = access
        .into_unlocked()
        .map_err(map_application)?
        .audited_audit_event(trace_id, wall_time_ms, randomness, &application_store)
        .map_err(map_application)?
        .into_operation()
        .map_err(map_application)?
        .ok_or(CliFailure::NotFound)?;
    Ok(render_audit_events(vec![event]))
}

fn doctor(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    unlock: bool,
) -> Result<CliOutput, CliFailure> {
    let Some(exact_config) = writer.load_config().map_err(map_local_host)? else {
        return Ok(doctor_output(
            "initialization_required",
            ExitCode::InvalidInput,
        ));
    };
    let config = decode_config(&exact_config)?;
    let vault = configured_vault(paths, &config, selected_vault)?;
    let locator = application_locator(vault.locator());
    let application_store = application_store(paths);
    let mut access = VaultAccessV1::locked(locator);
    // VLT-PM42. `doctor` is the one command that reports without repairing,
    // and `--unlock` does not change that: a person who wants to look at a
    // wedged vault before touching it must be able to. So an interrupted
    // publication short-circuits the authenticated half entirely — no
    // passphrase is collected, nothing is published, and the read-only
    // diagnostic answers `recovery_required` with exit class 5. Only the
    // *classification* changes: this case used to inherit the refused open's
    // misleading exit 2 `invalid command`.
    let unlock = unlock
        && !matches!(
            access
                .status(&application_store)
                .map_err(map_application)?
                .state(),
            VaultStatusStateV1::RecoveryRequired
        );
    if unlock {
        let repository_factory = configured_repository_factory(&config, vault)?;
        let doctor_vault_name = selected_vault
            .cloned()
            .unwrap_or_else(|| config.default_vault().clone());
        let passphrase =
            agent::passphrase_for(host, paths, &doctor_vault_name).map_err(map_host)?;
        access
            .unlock(
                passphrase,
                &application_store,
                &application_store,
                &repository_factory,
            )
            .map_err(map_application)?;
    }
    let report = if unlock
        && access
            .as_unlocked()
            .map_err(map_application)?
            .audit_enabled()
    {
        let (wall_time_ms, randomness) = audited_access_inputs(host)?;
        access
            .into_unlocked()
            .map_err(map_application)?
            .audited_doctor(
                &application_store,
                &application_store,
                wall_time_ms,
                randomness,
            )
            .map_err(map_application)?
            .into_operation()
            .map_err(map_application)?
    } else {
        let report = access.doctor(&application_store, &application_store);
        access.lock();
        report
    };
    let (label, code) = match report.state() {
        VaultDoctorStateV1::Healthy => ("healthy", ExitCode::Success),
        VaultDoctorStateV1::InitializationRequired => {
            ("initialization_required", ExitCode::InvalidInput)
        }
        VaultDoctorStateV1::RecoveryRequired => ("recovery_required", ExitCode::Conflict),
        VaultDoctorStateV1::LocalStateUnavailable
        | VaultDoctorStateV1::BootstrapUnavailable
        | VaultDoctorStateV1::RepositoryUnavailable => ("unavailable", ExitCode::Provider),
        VaultDoctorStateV1::UnsupportedCapability => ("unsupported", ExitCode::Unsupported),
        VaultDoctorStateV1::AuthenticationRequired => ("authentication_required", ExitCode::Locked),
        VaultDoctorStateV1::IntegrityFailure => ("integrity_failure", ExitCode::Integrity),
    };
    Ok(doctor_output(label, code))
}

fn render_audit(report: AuditVerificationV1) -> CliOutput {
    CliOutput::success(format!(
        "Audit: verified (announcements={} commits={} catalogs={} revisions={} items={} audit_events={})\n",
        report.announcement_count(),
        report.commit_count(),
        report.catalog_count(),
        report.revision_count(),
        report.item_count(),
        report.audit_event_count(),
    ))
}

fn render_audit_events(events: Vec<AuditEventViewV1>) -> CliOutput {
    let mut output = String::new();
    for event in events {
        output.push_str(&event.trace_id().to_user_string());
        output.push_str("\tcounter=");
        output.push_str(&event.device_counter().to_string());
        output.push_str("\taction=");
        output.push_str(event.action().label());
        output.push_str("\toutcome=");
        output.push_str(event.outcome().label());
        output.push_str("\ttime=");
        output.push_str(&event.timestamp_ms().to_string());
        if let Some(item_id) = event.item_id() {
            output.push_str("\titem=");
            output.push_str(&item_id.to_user_string());
        }
        if let Some(revision_id) = event.selected_revision() {
            output.push_str("\tselected=");
            output.push_str(&revision_id.to_user_string());
        }
        if let Some(revision_id) = event.result_revision() {
            output.push_str("\tresult=");
            output.push_str(&revision_id.to_user_string());
        }
        output.push('\n');
    }
    CliOutput::success(output)
}

fn render_status_label(label: &str, json: bool) -> CliOutput {
    if json {
        CliOutput::success(format!("{{\"state\":\"{label}\"}}\n"))
    } else {
        CliOutput::success(format!("Status: {label}\n"))
    }
}

fn doctor_output(label: &str, exit_code: ExitCode) -> CliOutput {
    CliOutput {
        exit_code,
        stdout: format!("Doctor: {label}\n"),
        stderr: String::new(),
    }
}

fn initial_config(
    paths: &LocalVaultPaths,
    locator: BootstrapLocator,
    vault_name: ConfigName,
    storage_name: ConfigName,
) -> Result<VaultPmConfigV1, CliFailure> {
    let location = paths
        .object_root()
        .to_str()
        .ok_or(CliFailure::Unsupported)?;
    let storage_config = StorageConfigV1::new(
        StorageKind::Filesystem,
        StorageLocation::new(location).map_err(|_| CliFailure::Unsupported)?,
        CredentialRef::none(),
    );
    let vault_config = VaultConfigV1::new(
        ConfigVaultLocator::new(*locator.as_bytes()),
        storage_name.clone(),
        Vec::new(),
        DEFAULT_AUTO_LOCK_SECONDS,
        DEFAULT_CLIPBOARD_CLEAR_SECONDS,
    )
    .map_err(|_| CliFailure::Internal)?;
    let mut vaults = BTreeMap::new();
    vaults.insert(vault_name.clone(), vault_config);
    let mut storage = BTreeMap::new();
    storage.insert(storage_name, storage_config);
    VaultPmConfigV1::new(vault_name, vaults, storage).map_err(|_| CliFailure::Internal)
}

fn decode_config(exact: &[u8]) -> Result<VaultPmConfigV1, CliFailure> {
    let text = core::str::from_utf8(exact).map_err(|_| CliFailure::Integrity)?;
    parse_config(text).map_err(|_| CliFailure::Integrity)
}

/// Resolve and validate one configured vault's storage.
///
/// Before `storage add`/`storage migrate` (§23 item 14) existed, a vault's
/// `local_store` could only ever be one of the two paths this composition
/// root itself created (`paths.object_root()` or its per-target-vault
/// subdirectory), so this function used to check the location string against
/// exactly those two values. That restriction is gone: any storage entry of
/// a local-directory kind (`filesystem` or `removable`, VLT-PM00 §12) is now
/// a legitimate `local_store`, because a person can register one at an
/// arbitrary path with `storage add` and switch to it with `storage
/// migrate`. Cloud kinds remain `Unsupported` — Phase 2's job.
///
/// `remote_stores` (VLT-PM07's replica list) is no longer rejected outright
/// either: every named remote must itself resolve to a local-directory-kind
/// storage entry with no credential, exactly like the primary. A cloud
/// mirror is `Unsupported` in Phase 1B for the same reason a cloud primary
/// is.
fn configured_vault<'a>(
    _paths: &LocalVaultPaths,
    config: &'a VaultPmConfigV1,
    selected_vault: Option<&ConfigName>,
) -> Result<&'a VaultConfigV1, CliFailure> {
    let vault = config.select_vault(selected_vault).ok_or_else(|| {
        if selected_vault.is_some() {
            CliFailure::NotFound
        } else {
            CliFailure::Integrity
        }
    })?;
    let storage = config
        .storage()
        .get(vault.local_store())
        .ok_or(CliFailure::Integrity)?;
    if config.vaults().values().any(|candidate| {
        candidate.locator() != vault.locator()
            && config
                .storage()
                .get(candidate.local_store())
                .is_some_and(|candidate_storage| {
                    candidate_storage.kind().is_local_directory()
                        && same_local_directory(candidate_storage.location(), storage.location())
                })
    }) {
        return Err(CliFailure::Unsupported);
    }
    if !storage.kind().is_local_directory() || storage.credential_ref().as_str() != "none" {
        return Err(CliFailure::Unsupported);
    }
    for remote_name in vault.remote_stores() {
        let remote_storage = config
            .storage()
            .get(remote_name)
            .ok_or(CliFailure::Integrity)?;
        if !remote_storage.kind().is_local_directory()
            || remote_storage.credential_ref().as_str() != "none"
        {
            return Err(CliFailure::Unsupported);
        }
    }
    Ok(vault)
}

/// Whether two configured local-directory storage locations name the same
/// physical directory.
///
/// An exact string match is checked first (the only comparison this
/// function used to make, before `storage add` let a location be any
/// registered path rather than one of two fixed ones this composition root
/// created for itself). When the strings differ, both are canonicalized
/// and compared as resolved paths, so a relative path, a trailing
/// separator, or a symlink cannot make two configured vaults silently
/// share one filesystem location behind two different-looking spellings.
/// A location that does not exist yet (`storage add` deliberately allows
/// registering one before it is created) fails to canonicalize and is
/// therefore compared as unequal to anything but its own exact spelling —
/// the safe direction, since the collision this check exists to prevent
/// cannot occur between two locations until at least one of them is real.
fn same_local_directory(a: &StorageLocation, b: &StorageLocation) -> bool {
    if a.as_str() == b.as_str() {
        return true;
    }
    match (
        std::fs::canonicalize(a.as_str()),
        std::fs::canonicalize(b.as_str()),
    ) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

fn application_locator(locator: ConfigVaultLocator) -> BootstrapLocator {
    BootstrapLocator::new(*locator.as_bytes())
}

fn application_store(paths: &LocalVaultPaths) -> StorageCoreApplicationStore<LocalBackend> {
    StorageCoreApplicationStore::new(crash::backend(paths.application_state_root()))
}

/// The concrete object store every repository in this composition root uses:
/// one primary filesystem-family backend, plus zero or more best-effort
/// mirror replicas (VLT-PM00 §11.5, §19.2, §23 item 14). With zero
/// configured mirrors — every vault before `storage migrate --mirror` ever
/// runs, and every vault today — [`ReplicaSetObjectStore::single`] is a
/// transparent pass-through, so this rewiring changes no existing behavior.
type LocalObjectStore = ReplicaSetObjectStore<StorageCoreObjectStore<LocalBackend>>;

fn repository_factory(object_root: &Path) -> V1ApplicationRepositoryFactory<LocalObjectStore> {
    V1ApplicationRepositoryFactory::new(ReplicaSetObjectStore::single(StorageCoreObjectStore::new(
        crash::backend(object_root),
    )))
}

fn configured_repository_factory(
    config: &VaultPmConfigV1,
    vault: &VaultConfigV1,
) -> Result<V1ApplicationRepositoryFactory<LocalObjectStore>, CliFailure> {
    let storage = config
        .storage()
        .get(vault.local_store())
        .ok_or(CliFailure::Integrity)?;
    let primary =
        StorageCoreObjectStore::new(crash::backend(Path::new(storage.location().as_str())));
    let mut mirrors = Vec::with_capacity(vault.remote_stores().len());
    for remote_name in vault.remote_stores() {
        let remote_storage = config
            .storage()
            .get(remote_name)
            .ok_or(CliFailure::Integrity)?;
        mirrors.push(StorageCoreObjectStore::new(crash::backend(Path::new(
            remote_storage.location().as_str(),
        ))));
    }
    Ok(V1ApplicationRepositoryFactory::new(
        ReplicaSetObjectStore::new(primary, mirrors),
    ))
}

/// Register one new named storage location (VLT-PM00 §23 item 14).
///
/// Touches only configuration -- it neither creates the target directory
/// (the filesystem-family backend does that lazily, on first
/// `initialize()`, exactly as it already does for the default storage `init`
/// creates) nor opens any vault. `gdrive`/`webdav`/`s3` still parse and are
/// rejected here with the `unsupported` exit class rather than at the
/// grammar layer, the same closed-grammar answer VLT-PM49 §8 gave `import
/// kdbx`: Phase 1B implements only the two local-directory kinds.
fn storage_add(
    writer: &LocalWriterGuard,
    name: ConfigName,
    kind: StorageKind,
    path: PathBuf,
) -> Result<CliOutput, CliFailure> {
    let exact_config = writer
        .load_config()
        .map_err(map_local_host)?
        .ok_or(CliFailure::InvalidCommand)?;
    let config = decode_config(&exact_config)?;
    if !kind.is_local_directory() {
        return Err(CliFailure::Unsupported);
    }
    if config.storage().contains_key(&name) {
        return Err(CliFailure::Conflict);
    }
    let location = path.to_str().ok_or(CliFailure::Unsupported)?;
    let storage_config = StorageConfigV1::new(
        kind,
        StorageLocation::new(location).map_err(|_| CliFailure::Unsupported)?,
        CredentialRef::none(),
    );
    let mut storage = config.storage().clone();
    storage.insert(name, storage_config);
    let replacement = VaultPmConfigV1::new(
        config.default_vault().clone(),
        config.vaults().clone(),
        storage,
    )
    .map_err(|_| CliFailure::Conflict)?;
    let rendered = render_config(&replacement);
    crash::around_config_replace(|| {
        writer.compare_exchange_config(&exact_config, rendered.as_bytes())
    })
    .map_err(map_local_host)?;
    Ok(CliOutput::success("Storage added.\n"))
}

/// List every configured named storage location, one per line as
/// `NAME<TAB>KIND<TAB>LOCATION`, in deterministic name order.
///
/// The location is the operator's own configured value (a local path today),
/// not attacker-controlled input, so unlike a scanned filename it is safe to
/// echo back to them -- the same reasoning `item list` already applies to a
/// person's own item titles.
fn storage_list(writer: &LocalWriterGuard) -> Result<CliOutput, CliFailure> {
    let exact_config = writer
        .load_config()
        .map_err(map_local_host)?
        .ok_or(CliFailure::InvalidCommand)?;
    let config = decode_config(&exact_config)?;
    let mut output = String::new();
    for (name, storage) in config.storage() {
        output.push_str(name.as_str());
        output.push('\t');
        output.push_str(storage.kind().as_str());
        output.push('\t');
        output.push_str(storage.location().as_str());
        output.push('\n');
    }
    Ok(CliOutput::success(output))
}

const INTERFERENCE_KINDS: [SyncInterferenceKind; 4] = [
    SyncInterferenceKind::ConflictCopy,
    SyncInterferenceKind::HiddenMetadata,
    SyncInterferenceKind::PartialTransfer,
    SyncInterferenceKind::Unknown,
];

fn interference_kind_label(kind: SyncInterferenceKind) -> &'static str {
    match kind {
        SyncInterferenceKind::ConflictCopy => "conflict_copy",
        SyncInterferenceKind::HiddenMetadata => "hidden_metadata",
        SyncInterferenceKind::PartialTransfer => "partial_transfer",
        SyncInterferenceKind::Unknown => "unknown",
    }
}

/// Report one named storage location's reachability, third-party
/// sync-interference scan, and -- for any vault using it as a primary -- its
/// configured mirrors' coarse health (VLT-PM00 §12, §19.2, §23 item 14).
///
/// A scanned filename never appears in the output (`vault-pm-storage-removable`'s
/// own closed contract); only bounded counts by classification do.
fn storage_check(writer: &LocalWriterGuard, name: ConfigName) -> Result<CliOutput, CliFailure> {
    let exact_config = writer
        .load_config()
        .map_err(map_local_host)?
        .ok_or(CliFailure::InvalidCommand)?;
    let config = decode_config(&exact_config)?;
    let storage = config.storage().get(&name).ok_or(CliFailure::NotFound)?;
    if !storage.kind().is_local_directory() {
        return Ok(CliOutput {
            exit_code: ExitCode::Unsupported,
            stdout: format!("Storage {}: unsupported\n", name.as_str()),
            stderr: String::new(),
        });
    }
    let scan = scan_object_root(Path::new(storage.location().as_str()));
    let (label, exit_code) = match &scan {
        Ok(report) if report.is_clean() => ("healthy", ExitCode::Success),
        Ok(_) => ("sync_interference_detected", ExitCode::Integrity),
        Err(_) => ("unreachable", ExitCode::Provider),
    };
    let mut output = format!("Storage {}: {label}\n", name.as_str());
    if let Ok(report) = &scan {
        for kind in INTERFERENCE_KINDS {
            let count = report.count_of(kind);
            if count > 0 {
                output.push_str(&format!("  {}: {count}\n", interference_kind_label(kind)));
            }
        }
    }
    output.push_str(&replica_health_lines(&config, &name));
    Ok(CliOutput {
        exit_code,
        stdout: output,
        stderr: String::new(),
    })
}

/// Render one `  replica NAME: STATUS` line per configured mirror of every
/// vault whose `local_store` is `primary_name`.
///
/// `STATUS` is a structural heuristic -- an object-file *count* comparison
/// between the primary's and the mirror's own directory scan -- not a
/// cryptographic guarantee. That is deliberately the whole of what this
/// slice promises (VLT-PM00 §23 item 14's documented deferral): the richer
/// `sync --wait` durability ceremony with a configurable `one`/`all`/quorum
/// target is future work built on top of the write-time propagation and
/// per-mirror `ReplicaHealth` this PR ships in `vault-pm-storage`.
fn replica_health_lines(config: &VaultPmConfigV1, primary_name: &ConfigName) -> String {
    let mut output = String::new();
    let Some(primary_storage) = config.storage().get(primary_name) else {
        return output;
    };
    let primary_objects = scan_object_root(Path::new(primary_storage.location().as_str()))
        .ok()
        .map(|report| report.ordinary_objects);
    for vault in config.vaults().values() {
        if vault.local_store() != primary_name {
            continue;
        }
        for remote_name in vault.remote_stores() {
            let status = replica_status(config, remote_name, primary_objects);
            output.push_str(&format!("  replica {}: {status}\n", remote_name.as_str()));
        }
    }
    output
}

fn replica_status(
    config: &VaultPmConfigV1,
    remote_name: &ConfigName,
    primary_objects: Option<usize>,
) -> String {
    let Some(remote_storage) = config.storage().get(remote_name) else {
        return "unconfigured".to_owned();
    };
    if !remote_storage.kind().is_local_directory() {
        return "unsupported".to_owned();
    }
    match scan_object_root(Path::new(remote_storage.location().as_str())) {
        Err(_) => "unreachable".to_owned(),
        Ok(report) => match primary_objects {
            Some(primary) if report.ordinary_objects < primary => {
                format!(
                    "behind_by_approximately_{}_objects",
                    primary - report.ordinary_objects
                )
            }
            _ => "in_sync".to_owned(),
        },
    }
}

fn map_copy_error(error: CopyError) -> CliFailure {
    match error {
        CopyError::SourceUnavailable | CopyError::TargetUnavailable | CopyError::IoFailed => {
            CliFailure::Provider
        }
        CopyError::Conflict => CliFailure::Conflict,
        CopyError::ObjectTooLarge | CopyError::TooManyEntries | CopyError::UnexpectedSymlink => {
            CliFailure::Integrity
        }
    }
}

/// `storage migrate SOURCE TARGET [--mirror]` (VLT-PM00 §19.1, §23 item 14).
///
/// Implements the filesystem-family slice of §19.1's seven steps: verifies
/// and copies every committed object (`copy_object_tree`, itself steps 2-4),
/// then proves the copy is real by independently unlocking `TARGET` under
/// the freshly collected passphrase over a repository factory pointed *only*
/// at `TARGET`'s objects (step 6) -- a wrong passphrase or a corrupt copy
/// both fail this exact step, before configuration is ever touched. Only
/// then does it switch `local_store` to `TARGET` (or, with `--mirror`, add
/// `TARGET` to `remote_stores` and leave `local_store` unchanged) and persist
/// that with the same compare-and-exchange every other configuration
/// mutation in this composition root uses (step 7). `SOURCE` is never
/// deleted or modified (step 8's default).
///
/// **Deferred**: the interactive confirmation prompt this step's "explicit
/// confirmation" language could also describe is not a separate ceremony --
/// successfully unlocking `TARGET` with the real passphrase *is* the
/// confirmation, matching every other authenticated command in this grammar
/// rather than inventing a second one.
#[allow(clippy::too_many_arguments)]
fn storage_migrate(
    host: &dyn CliHost,
    paths: &LocalVaultPaths,
    writer: &LocalWriterGuard,
    selected_vault: Option<&ConfigName>,
    source: ConfigName,
    target: ConfigName,
    mirror: bool,
) -> Result<CliOutput, CliFailure> {
    if source == target {
        return Err(CliFailure::InvalidCommand);
    }
    let exact_config = writer
        .load_config()
        .map_err(map_local_host)?
        .ok_or(CliFailure::InvalidCommand)?;
    let config = decode_config(&exact_config)?;
    let vault_name = selected_vault
        .cloned()
        .unwrap_or_else(|| config.default_vault().clone());
    let vault = configured_vault(paths, &config, Some(&vault_name))?;
    if vault.local_store() != &source {
        return Err(CliFailure::InvalidCommand);
    }
    let target_storage = config.storage().get(&target).ok_or(CliFailure::NotFound)?;
    if !target_storage.kind().is_local_directory()
        || target_storage.credential_ref().as_str() != "none"
    {
        return Err(CliFailure::Unsupported);
    }
    // `vault` (and therefore `source`) already passed `configured_vault`'s
    // local-directory check above.
    let source_storage = config.storage().get(&source).ok_or(CliFailure::Integrity)?;
    let source_path = Path::new(source_storage.location().as_str());
    let target_path = Path::new(target_storage.location().as_str());

    copy_object_tree(source_path, target_path).map_err(map_copy_error)?;

    let locator = application_locator(vault.locator());
    let application_store = application_store(paths);
    let passphrase = host.read_existing_passphrase().map_err(map_host)?;
    let target_repository_factory = repository_factory(target_path);
    let mut probe = VaultAccessV1::locked(locator);
    probe
        .unlock(
            passphrase,
            &application_store,
            &application_store,
            &target_repository_factory,
        )
        .map_err(map_application)?;
    probe.lock();

    let updated_vault = if mirror {
        let mut remotes = vault.remote_stores().to_vec();
        remotes.push(target.clone());
        VaultConfigV1::new(
            vault.locator(),
            vault.local_store().clone(),
            remotes,
            vault.auto_lock_seconds(),
            vault.clipboard_clear_seconds(),
        )
    } else {
        VaultConfigV1::new(
            vault.locator(),
            target.clone(),
            vault.remote_stores().to_vec(),
            vault.auto_lock_seconds(),
            vault.clipboard_clear_seconds(),
        )
    }
    .map_err(|_| CliFailure::Conflict)?;

    let mut vaults = config.vaults().clone();
    vaults.insert(vault_name, updated_vault);
    let replacement = VaultPmConfigV1::new(
        config.default_vault().clone(),
        vaults,
        config.storage().clone(),
    )
    .map_err(|_| CliFailure::Internal)?;
    let rendered = render_config(&replacement);
    crash::around_config_replace(|| {
        writer.compare_exchange_config(&exact_config, rendered.as_bytes())
    })
    .map_err(map_local_host)?;

    Ok(CliOutput::success(if mirror {
        "Storage mirrored.\n"
    } else {
        "Storage migrated.\n"
    }))
}

fn target_object_root(paths: &LocalVaultPaths, locator: &[u8; 32]) -> PathBuf {
    paths
        .object_root()
        .join("targets")
        .join(locator_hex(locator))
}

fn target_storage_name(locator: &[u8; 32]) -> Result<ConfigName, CliFailure> {
    let encoded = locator_hex(locator);
    ConfigName::new(format!("v{}", &encoded[..63])).map_err(|_| CliFailure::Internal)
}

fn locator_hex(locator: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(64);
    for byte in locator {
        encoded.push(char::from(HEX[usize::from(*byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(*byte & 0x0f)]));
    }
    encoded
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CliFailure {
    InvalidCommand,
    AlreadyInitialized,
    /// A `password generate` policy worth fewer than 80 bits (VLT-PM44 §4.3).
    ///
    /// This is an invalid request and carries the invalid exit class, but it
    /// gets its own fixed message. It is the one rejection in the grammar a
    /// person will hit while doing something entirely reasonable — asking for
    /// a shorter password, or narrowing the alphabet for a site that will not
    /// accept symbols — and "invalid command" would send them hunting for a
    /// typo that is not there. The message still names no length, alphabet, or
    /// bit count: it says which rule was broken, and the specification says
    /// what the rule is.
    WeakPasswordPolicy,
    Locked,
    NotFound,
    Conflict,
    Integrity,
    Provider,
    Unsupported,
    Internal,
    /// The local agent (VLT-PM48) could not be reached or refused a request.
    ///
    /// Carries the same `Provider` exit class as every other "a local
    /// dependency was unavailable" failure, but its own message: "storage
    /// unavailable" would misdescribe a socket problem that has nothing to do
    /// with the object store.
    #[cfg(unix)]
    AgentUnavailable,
}

impl CliFailure {
    const fn exit_code(self) -> ExitCode {
        match self {
            Self::InvalidCommand | Self::AlreadyInitialized | Self::WeakPasswordPolicy => {
                ExitCode::InvalidInput
            }
            Self::Locked => ExitCode::Locked,
            Self::NotFound => ExitCode::NotFound,
            Self::Conflict => ExitCode::Conflict,
            Self::Integrity => ExitCode::Integrity,
            Self::Provider => ExitCode::Provider,
            Self::Unsupported => ExitCode::Unsupported,
            Self::Internal => ExitCode::Internal,
            #[cfg(unix)]
            Self::AgentUnavailable => ExitCode::Provider,
        }
    }

    const fn message(self) -> &'static str {
        match self {
            Self::InvalidCommand => "vault-pm: invalid command",
            Self::AlreadyInitialized => "vault-pm: already initialized",
            Self::WeakPasswordPolicy => "vault-pm: password policy below the minimum entropy floor",
            Self::Locked => "vault-pm: authentication required",
            Self::NotFound => "vault-pm: not found",
            Self::Conflict => "vault-pm: recovery or conflict required",
            Self::Integrity => "vault-pm: integrity check failed",
            Self::Provider => "vault-pm: storage unavailable",
            Self::Unsupported => "vault-pm: unsupported capability",
            Self::Internal => "vault-pm: internal invariant failed",
            #[cfg(unix)]
            Self::AgentUnavailable => "vault-pm: agent unavailable",
        }
    }
}

impl Debug for CliFailure {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message())
    }
}

fn map_application(error: ApplicationError) -> CliFailure {
    match error {
        ApplicationError::NotInitialized
        | ApplicationError::AlreadyInitialized
        | ApplicationError::InvalidInput
        | ApplicationError::BoundExceeded => CliFailure::InvalidCommand,
        ApplicationError::Locked | ApplicationError::AuthenticationFailed => CliFailure::Locked,
        ApplicationError::NotFound => CliFailure::NotFound,
        ApplicationError::ConcurrentHost | ApplicationError::ConflictRequired => {
            CliFailure::Conflict
        }
        ApplicationError::IntegrityFailure => CliFailure::Integrity,
        ApplicationError::StorageUnavailable => CliFailure::Provider,
        ApplicationError::Unsupported => CliFailure::Unsupported,
        ApplicationError::InternalInvariant => CliFailure::Internal,
    }
}

/// Translate a password-policy failure into a process-visible class.
///
/// The two internal-looking arms are deliberate rather than defensive. A
/// randomness block of the wrong size means this crate and the policy crate
/// disagree about a number both of them compute — a code defect, not a
/// condition a person can cause or fix, so it is reported as an internal
/// invariant failure rather than dressed up as bad input. An exhausted reserve
/// is a genuine (if astronomically improbable) failure of the randomness path,
/// so it joins the other provider failures; what it must never do is fall back
/// to a biased draw, and the policy crate makes that impossible.
fn map_password_policy(error: PasswordPolicyError) -> CliFailure {
    match error {
        PasswordPolicyError::NoCharacterClass | PasswordPolicyError::LengthOutOfRange => {
            CliFailure::InvalidCommand
        }
        PasswordPolicyError::EntropyFloorNotMet => CliFailure::WeakPasswordPolicy,
        PasswordPolicyError::EntropyExhausted => CliFailure::Provider,
        PasswordPolicyError::EntropyBlockSizeMismatch => CliFailure::Internal,
    }
}

fn map_local_state(error: LocalStateStoreError) -> CliFailure {
    match error {
        LocalStateStoreError::Unavailable => CliFailure::Provider,
        LocalStateStoreError::ConcurrentHost => CliFailure::Conflict,
        LocalStateStoreError::Corruption => CliFailure::Integrity,
    }
}

fn map_local_host(error: LocalHostError) -> CliFailure {
    match error {
        LocalHostError::AlreadyLocked
        | LocalHostError::ConfigAlreadyExists
        | LocalHostError::ConfigConflict => CliFailure::Conflict,
        LocalHostError::InsecureOwner
        | LocalHostError::InsecurePermissions
        | LocalHostError::UnsafeObjectType => CliFailure::Integrity,
        LocalHostError::UnsupportedPlatform => CliFailure::Unsupported,
        LocalHostError::PlatformUnavailable
        | LocalHostError::ParentUnavailable
        | LocalHostError::AccessFailed => CliFailure::Provider,
        LocalHostError::InvalidPath | LocalHostError::InvalidConfigBytes => {
            CliFailure::InvalidCommand
        }
    }
}

fn map_host(error: HostError) -> CliFailure {
    match error {
        HostError::Invalid => CliFailure::InvalidCommand,
        HostError::Unavailable => CliFailure::Provider,
        HostError::Unsupported => CliFailure::Unsupported,
    }
}

fn map_native_cli_host(error: CliHostError) -> HostError {
    match error {
        CliHostError::EmptySecret
        | CliHostError::SecretTooLong
        | CliHostError::SecretMismatch
        | CliHostError::EmptyText
        | CliHostError::InvalidText
        | CliHostError::InvalidExportDestination
        | CliHostError::ExportDestinationExists
        | CliHostError::InvalidImportSource
        // A missing source, a directory, an empty file, or one over the
        // attachment ceiling are all "you named something this command cannot
        // take", which is exit 2 and not a provider failure. The destination
        // already existing is the same class: this product refuses to replace
        // a file it did not create.
        | CliHostError::InvalidAttachmentSource
        | CliHostError::InvalidAttachmentDestination
        | CliHostError::AttachmentDestinationExists
        | CliHostError::InvalidEntropyRequest => HostError::Invalid,
        CliHostError::InvalidClipboardClearRequest => HostError::Invalid,
        // A host with no clipboard session, and a value this adapter cannot
        // round-trip, are both absent *capabilities* rather than broken
        // providers: nothing failed, the thing was never there. Exit 8.
        CliHostError::UnsupportedPlatform
        | CliHostError::ClipboardUnavailable
        | CliHostError::ClipboardValueUnsupported => HostError::Unsupported,
        // A clipboard utility that was there and then failed, was killed, or
        // could not be spawned is a provider failure. Exit 7.
        CliHostError::ClipboardWriteFailed
        | CliHostError::ClipboardReadFailed
        | CliHostError::ClipboardClearScheduleFailed => HostError::Unavailable,
        CliHostError::TerminalUnavailable
        | CliHostError::TerminalAccessFailed
        | CliHostError::TerminalModeFailed
        | CliHostError::SecretInputFailed
        | CliHostError::TextInputFailed
        | CliHostError::ExportWriteFailed
        | CliHostError::ImportReadFailed
        | CliHostError::AttachmentReadFailed
        | CliHostError::AttachmentWriteFailed
        | CliHostError::EntropyUnavailable => HostError::Unavailable,
    }
}

fn map_bootstrap_store(error: BootstrapStoreError) -> CliFailure {
    match error {
        BootstrapStoreError::Unavailable => CliFailure::Provider,
        BootstrapStoreError::Conflict | BootstrapStoreError::Corruption => CliFailure::Integrity,
    }
}

fn map_native_local_host(error: LocalHostError) -> HostError {
    match error {
        LocalHostError::UnsupportedPlatform => HostError::Unsupported,
        LocalHostError::InvalidPath | LocalHostError::InvalidConfigBytes => HostError::Invalid,
        _ => HostError::Unavailable,
    }
}

#[cfg(test)]
mod tests;
