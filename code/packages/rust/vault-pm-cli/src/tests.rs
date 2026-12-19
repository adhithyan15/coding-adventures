use super::*;
use coding_adventures_vault_import_keepass::test_support::build_single_login_fixture;
use coding_adventures_vault_pm_application::{
    prepare_generation_zero, GenerationZeroRandomness, GENERATION_ZERO_RANDOM_BYTES,
};
use coding_adventures_vault_pm_domain::RedactedSecret;
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

// ─────────────────────────────────────────────────────────────────
// `record_title` / `render_item` rendering for a quarantined record
// (VLT-PM05 §13.3's schema-mismatch fix). Unlike the rest of this
// module's tests, these drive the two rendering functions directly
// rather than through a full CLI command, because producing a
// genuinely quarantined item requires peer-injecting a schema-broken
// record past this product's own encoder -- exercised end-to-end in
// `vault-pm-application`'s `open::tests` module, where the fixture
// machinery for that already lives. These tests instead pin what
// `item list` and `item show` do with the `RedactedRecordView` that
// layer hands back, independent of how it was produced.
fn quarantined_login_view() -> RedactedRecordView {
    RedactedRecordView::Quarantined {
        content_type: ContentType::new(LOGIN_V1).unwrap(),
        payload_bytes: 42,
        reason: "Login.password missing",
        payload: RedactedSecret,
    }
}

#[test]
fn record_title_falls_back_to_content_type_for_a_quarantined_record() {
    // Mirrors `Opaque`'s existing fallback: neither has a title field,
    // so both use the one thing they do have -- the declared content
    // type -- rather than leaving the `item list` title column blank.
    assert_eq!(record_title(&quarantined_login_view()), LOGIN_V1);
}

#[test]
fn render_item_shows_a_redacted_placeholder_for_a_quarantined_record_instead_of_erroring() {
    // Unlike `Opaque` (an ordinary content type this build has no
    // renderer for, and therefore declines with `Unsupported`), a
    // quarantined item's declared type IS recognised -- decode just
    // couldn't materialise it. `item show` must still succeed, with a
    // placeholder that says the item exists and is broken, not an
    // error that reads the same as "unsupported item kind."
    let item = RedactedItemView {
        item_id: ItemId::new([0x11; 16]),
        schema: ContentType::new(LOGIN_V1).unwrap(),
        record: quarantined_login_view(),
        favorite: false,
        collection_count: 0,
        tag_count: 0,
        attachment_count: 0,
        updated_at_ms: 900,
    };
    let output = render_item(item).unwrap();
    let text = output.stdout();
    assert!(
        text.contains("could not be read"),
        "expected a could-not-be-read placeholder, got: {text}"
    );
    assert!(
        text.contains("Login.password missing"),
        "expected the decode reason surfaced, got: {text}"
    );
    // The placeholder must never claim to be showing real field
    // values -- there are none to show.
    assert!(!text.contains("Username:"));
    assert!(!text.contains("Password:"));
}

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

struct TestRoot(PathBuf);

impl TestRoot {
    fn new() -> Self {
        let suffix = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("vault-pm-cli-{}-{suffix}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }

    fn paths(&self) -> LocalVaultPaths {
        LocalVaultPaths::from_roots(
            self.0.join("config"),
            self.0.join("data"),
            self.0.join("cache"),
        )
        .unwrap()
    }

    /// A fresh subdirectory path under this root, for a `storage add`
    /// location distinct from the default vault layout. Not created --
    /// the filesystem-family backend creates it lazily, exactly as it
    /// does for the storage `init` itself creates.
    fn child(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TestRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn first_storage_record_with_body_magic(
    root: &std::path::Path,
    body_magic: &[u8],
) -> Option<PathBuf> {
    for entry in fs::read_dir(root).ok()? {
        let entry = entry.ok()?;
        let path = entry.path();
        if entry.file_type().ok()?.is_dir() {
            if let Some(found) = first_storage_record_with_body_magic(&path, body_magic) {
                return Some(found);
            }
        } else if let Ok(bytes) = fs::read(&path) {
            let meta_len = bytes
                .get(5..9)
                .and_then(|exact| <[u8; 4]>::try_from(exact).ok())
                .map(u32::from_be_bytes)? as usize;
            let body_start = 9_usize.checked_add(meta_len)?;
            let magic_end = body_start.checked_add(body_magic.len())?;
            if bytes.get(body_start..magic_end) == Some(body_magic) {
                return Some(path);
            }
        }
    }
    None
}

/// Whether any file under `root` contains `needle` anywhere in its bytes.
///
/// Used to state the negative that matters about attachments: the store
/// holds ciphertext, so neither a distinctive run of the plaintext nor the
/// file's name appears anywhere beneath the data root.
fn tree_contains(root: &std::path::Path, needle: &[u8]) -> bool {
    let Ok(entries) = fs::read_dir(root) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let found = if path.is_dir() {
            tree_contains(&path, needle)
        } else {
            fs::read(&path)
                .map(|bytes| bytes.windows(needle.len()).any(|window| window == needle))
                .unwrap_or(false)
        };
        if found {
            return true;
        }
    }
    false
}

/// Advisory wall time reported by a [`TestHost`] whose clock never moves.
const FIXED_TEST_TIME_MS: u64 = 1_700_000_000_000;

struct TestHost {
    paths: LocalVaultPaths,
    secrets: Mutex<VecDeque<Vec<u8>>>,
    texts: Mutex<VecDeque<String>>,
    revealed: Mutex<Vec<Zeroizing<Vec<u8>>>>,
    entropy_seed: u8,
    entropy_available: bool,
    /// Wall time returned by the next [`CliHost::now_ms`] call.
    clock_ms: AtomicU64,
    /// Milliseconds the clock advances after each reading.
    ///
    /// Zero — the default every existing test uses — makes the clock a
    /// constant, so nothing that does not opt in can observe elapsed time.
    clock_step_ms: u64,
    /// Readings taken so far, so a test can fail a chosen one.
    clock_reads: AtomicU64,
    /// Readings that succeed before the clock starts failing.
    ///
    /// `None` — the default — is a clock that never fails. A value lets a
    /// test prove what a command does when the clock dies *partway
    /// through*, which is the only way to reach an ordering bug that a
    /// wholly-broken clock would hide behind an earlier failure.
    clock_reads_before_failure: Option<u64>,
    /// Whether this host claims to have a usable clipboard.
    ///
    /// Interior mutability so a test can take the clipboard away without a
    /// new constructor — which matters because "there is no clipboard" is
    /// exactly the CI runner's situation and has to be reachable from any
    /// scripted host.
    clipboard_available: AtomicBool,
    /// Every `(value, clear_after_seconds)` pair this host was asked to
    /// copy, in order.
    copied: Mutex<Vec<(Zeroizing<Vec<u8>>, u32)>>,
}

impl TestHost {
    fn new(paths: LocalVaultPaths, secrets: impl IntoIterator<Item = Vec<u8>>) -> Self {
        Self::build(paths, secrets, [], 1, true, 0)
    }

    fn with_entropy_seed(
        paths: LocalVaultPaths,
        secrets: impl IntoIterator<Item = Vec<u8>>,
        entropy_seed: u8,
    ) -> Self {
        Self::build(paths, secrets, [], entropy_seed, true, 0)
    }

    fn with_texts(
        paths: LocalVaultPaths,
        secrets: impl IntoIterator<Item = Vec<u8>>,
        texts: impl IntoIterator<Item = String>,
    ) -> Self {
        Self::build(paths, secrets, texts, 1, true, 0)
    }

    fn with_texts_and_entropy_seed(
        paths: LocalVaultPaths,
        secrets: impl IntoIterator<Item = Vec<u8>>,
        texts: impl IntoIterator<Item = String>,
        entropy_seed: u8,
    ) -> Self {
        Self::build(paths, secrets, texts, entropy_seed, true, 0)
    }

    fn without_entropy(
        paths: LocalVaultPaths,
        secrets: impl IntoIterator<Item = Vec<u8>>,
    ) -> Self {
        Self::build(paths, secrets, [], 1, false, 0)
    }

    /// A host that can answer prompts but whose CSPRNG has failed.
    ///
    /// `password generate` confirms before it draws, so proving it fails
    /// closed on an unavailable entropy source needs a scripted `yes` *and*
    /// a broken source at the same time.
    fn without_entropy_with_texts(
        paths: LocalVaultPaths,
        texts: impl IntoIterator<Item = String>,
    ) -> Self {
        Self::build(paths, [], texts, 1, false, 0)
    }

    /// Build a host whose clock advances by `clock_step_ms` per reading.
    fn with_clock_step(
        paths: LocalVaultPaths,
        secrets: impl IntoIterator<Item = Vec<u8>>,
        clock_step_ms: u64,
    ) -> Self {
        Self::build(paths, secrets, [], 1, true, clock_step_ms)
    }

    /// A host that can answer prompts *and* whose clock moves.
    ///
    /// `totp code` needs both at once: proving it computes from a second,
    /// fresher clock reading requires a scripted `yes` to get past the
    /// confirmation and a clock that has visibly moved by the time the
    /// second reading happens.
    fn with_texts_and_clock_step(
        paths: LocalVaultPaths,
        secrets: impl IntoIterator<Item = Vec<u8>>,
        texts: impl IntoIterator<Item = String>,
        clock_step_ms: u64,
    ) -> Self {
        Self::build(paths, secrets, texts, 1, true, clock_step_ms)
    }

    fn build(
        paths: LocalVaultPaths,
        secrets: impl IntoIterator<Item = Vec<u8>>,
        texts: impl IntoIterator<Item = String>,
        entropy_seed: u8,
        entropy_available: bool,
        clock_step_ms: u64,
    ) -> Self {
        Self {
            paths,
            secrets: Mutex::new(secrets.into_iter().collect()),
            texts: Mutex::new(texts.into_iter().collect()),
            revealed: Mutex::new(Vec::new()),
            entropy_seed,
            entropy_available,
            clock_ms: AtomicU64::new(FIXED_TEST_TIME_MS),
            clock_step_ms,
            clock_reads: AtomicU64::new(0),
            clock_reads_before_failure: None,
            clipboard_available: AtomicBool::new(true),
            copied: Mutex::new(Vec::new()),
        }
    }

    /// A host that can answer prompts and whose clock fails after
    /// `readings` successful readings.
    fn with_texts_and_failing_clock(
        paths: LocalVaultPaths,
        secrets: impl IntoIterator<Item = Vec<u8>>,
        texts: impl IntoIterator<Item = String>,
        readings: u64,
    ) -> Self {
        let mut host = Self::build(paths, secrets, texts, 1, true, 0);
        host.clock_reads_before_failure = Some(readings);
        host
    }

    /// How many clock readings this host has served.
    fn clock_reads(&self) -> u64 {
        self.clock_reads.load(Ordering::Relaxed)
    }

    /// Return how many scripted secrets remain unconsumed.
    fn remaining_secrets(&self) -> usize {
        self.secrets.lock().unwrap().len()
    }

    /// Move the advisory clock forward without reading it.
    ///
    /// This models wall time passing while the process is blocked on
    /// something other than a clock call — a terminal read, for instance.
    fn advance_clock(&self, milliseconds: u64) {
        self.clock_ms.fetch_add(milliseconds, Ordering::Relaxed);
    }

    /// Move the advisory clock backwards, as an NTP step or a manual
    /// correction can do to real wall time.
    fn rewind_clock(&self, milliseconds: u64) {
        self.clock_ms.fetch_sub(milliseconds, Ordering::Relaxed);
    }

    fn secret(&self) -> Result<Zeroizing<Vec<u8>>, HostError> {
        self.secrets
            .lock()
            .unwrap()
            .pop_front()
            .map(Zeroizing::new)
            .ok_or(HostError::Unavailable)
    }

    fn text(&self) -> Result<Zeroizing<String>, HostError> {
        self.texts
            .lock()
            .unwrap()
            .pop_front()
            .map(Zeroizing::new)
            .ok_or(HostError::Unavailable)
    }

    fn revealed_equals(&self, expected: &[u8]) -> bool {
        let revealed = self.revealed.lock().unwrap();
        matches!(revealed.as_slice(), [value] if value.as_slice() == expected)
    }

    fn revealed_count(&self) -> usize {
        self.revealed.lock().unwrap().len()
    }

    /// Copy out the single value this host was asked to reveal.
    ///
    /// Only a test may do this, and only because the "secret" a generator
    /// test inspects was minted by the test's own deterministic host rather
    /// than read out of a vault.
    fn revealed_only(&self) -> Vec<u8> {
        let revealed = self.revealed.lock().unwrap();
        assert_eq!(revealed.len(), 1, "expected exactly one revealed value");
        revealed[0].as_slice().to_vec()
    }

    /// Take this host's clipboard away, as a headless runner does.
    fn without_clipboard(self) -> Self {
        self.clipboard_available.store(false, Ordering::Relaxed);
        self
    }

    /// The one value this host was asked to copy, and its clear delay.
    fn copied_only(&self) -> (Vec<u8>, u32) {
        let copied = self.copied.lock().unwrap();
        assert_eq!(copied.len(), 1, "expected exactly one copied value");
        (copied[0].0.as_slice().to_vec(), copied[0].1)
    }

    fn copied_count(&self) -> usize {
        self.copied.lock().unwrap().len()
    }
}

impl CliHost for TestHost {
    fn paths(&self) -> Result<LocalVaultPaths, HostError> {
        Ok(self.paths.clone())
    }

    fn read_new_passphrase(&self) -> Result<Zeroizing<Vec<u8>>, HostError> {
        self.secret()
    }

    fn read_existing_passphrase(&self) -> Result<Zeroizing<Vec<u8>>, HostError> {
        self.secret()
    }

    fn read_login_title(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_login_username(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_login_url_count(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_login_url(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_login_password(&self) -> Result<Zeroizing<String>, HostError> {
        let value = self.secret()?;
        let text = core::str::from_utf8(&value).map_err(|_| HostError::Invalid)?;
        Ok(Zeroizing::new(text.to_owned()))
    }

    fn read_login_notes(&self) -> Result<Option<Zeroizing<String>>, HostError> {
        let value = self.secret()?;
        if value.is_empty() {
            return Ok(None);
        }
        let text = core::str::from_utf8(&value).map_err(|_| HostError::Invalid)?;
        Ok(Some(Zeroizing::new(text.to_owned())))
    }

    fn read_secure_note_title(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_secure_note_body(&self) -> Result<Zeroizing<String>, HostError> {
        let value = self.secret()?;
        let text = core::str::from_utf8(&value).map_err(|_| HostError::Invalid)?;
        Ok(Zeroizing::new(text.to_owned()))
    }

    fn read_card_title(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_card_holder(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_card_number(&self) -> Result<Zeroizing<String>, HostError> {
        let value = self.secret()?;
        let text = core::str::from_utf8(&value).map_err(|_| HostError::Invalid)?;
        Ok(Zeroizing::new(text.to_owned()))
    }

    fn read_card_expiry_month(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_card_expiry_year(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_card_cvv(&self) -> Result<Zeroizing<String>, HostError> {
        let value = self.secret()?;
        let text = core::str::from_utf8(&value).map_err(|_| HostError::Invalid)?;
        Ok(Zeroizing::new(text.to_owned()))
    }

    fn read_card_billing_postal_code(&self) -> Result<Option<Zeroizing<String>>, HostError> {
        self.text()
            .map(|value| (!value.is_empty()).then_some(value))
    }

    fn read_api_key_label(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_api_key_service(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_api_key_token(&self) -> Result<Zeroizing<String>, HostError> {
        let value = self.secret()?;
        let text = core::str::from_utf8(&value).map_err(|_| HostError::Invalid)?;
        Ok(Zeroizing::new(text.to_owned()))
    }

    fn read_api_key_scopes(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_api_key_expiry(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_database_label(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }
    fn read_database_engine(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }
    fn read_database_host(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }
    fn read_database_port(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }
    fn read_database_name(&self) -> Result<Option<Zeroizing<String>>, HostError> {
        self.text()
            .map(|value| (!value.is_empty()).then_some(value))
    }
    fn read_database_username(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }
    fn read_database_password(&self) -> Result<Zeroizing<String>, HostError> {
        let value = self.secret()?;
        let text = core::str::from_utf8(&value).map_err(|_| HostError::Invalid)?;
        Ok(Zeroizing::new(text.to_owned()))
    }

    fn read_totp_label(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }
    fn read_totp_issuer(&self) -> Result<Option<Zeroizing<String>>, HostError> {
        self.text()
            .map(|value| (!value.is_empty()).then_some(value))
    }
    fn read_totp_secret(&self) -> Result<Zeroizing<String>, HostError> {
        let value = self.secret()?;
        let text = core::str::from_utf8(&value).map_err(|_| HostError::Invalid)?;
        Ok(Zeroizing::new(text.to_owned()))
    }
    fn read_totp_algorithm(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }
    fn read_totp_digits(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }
    fn read_totp_period(&self) -> Result<Zeroizing<String>, HostError> {
        self.text()
    }

    fn read_opaque_payload(&self) -> Result<Zeroizing<String>, HostError> {
        let value = self.secret()?;
        let text = core::str::from_utf8(&value).map_err(|_| HostError::Invalid)?;
        Ok(Zeroizing::new(text.to_owned()))
    }

    fn confirm_secret_reveal(&self) -> Result<bool, HostError> {
        self.text().map(|answer| answer.as_str() == "yes")
    }

    fn confirm_secret_copy(&self) -> Result<bool, HostError> {
        self.text().map(|answer| answer.as_str() == "yes")
    }

    fn write_revealed_text(&self, value: &str) -> Result<(), HostError> {
        self.revealed
            .lock()
            .unwrap()
            .push(Zeroizing::new(value.as_bytes().to_vec()));
        Ok(())
    }

    fn ensure_clipboard_available(&self) -> Result<(), HostError> {
        if self.clipboard_available.load(Ordering::Relaxed) {
            Ok(())
        } else {
            Err(HostError::Unsupported)
        }
    }

    fn copy_revealed_text(
        &self,
        value: &str,
        clear_after_seconds: u32,
    ) -> Result<(), HostError> {
        if !self.clipboard_available.load(Ordering::Relaxed) {
            return Err(HostError::Unsupported);
        }
        self.copied.lock().unwrap().push((
            Zeroizing::new(value.as_bytes().to_vec()),
            clear_after_seconds,
        ));
        Ok(())
    }

    fn run_scheduled_clipboard_clear(&self) -> Result<(), HostError> {
        // No detached process in a unit test: the scheduled clear's own
        // behaviour is proved in `vault-pm-cli-host`, against a clipboard
        // test double, where it can be checked without a display server.
        Err(HostError::Invalid)
    }

    fn read_export_passphrase(&self) -> Result<Zeroizing<Vec<u8>>, HostError> {
        self.secret()
    }

    fn write_portable_export(
        &self,
        destination: &Path,
        artifact: &[u8],
    ) -> Result<(), HostError> {
        write_portable_export(destination, artifact).map_err(map_native_cli_host)
    }

    fn read_portable_export(&self, source: &Path) -> Result<Vec<u8>, HostError> {
        read_portable_export(source, MAX_PORTABLE_EXPORT_ARTIFACT_BYTES)
            .map_err(map_native_cli_host)
    }

    fn read_import_passphrase(&self) -> Result<Zeroizing<Vec<u8>>, HostError> {
        self.secret()
    }

    // Real filesystem, like the portable-export pair above: the point of
    // these tests is the ceremony around the write, and a fake that never
    // touched a disk could not show that a failed export leaves nothing
    // behind.
    fn read_attachment_source(&self, source: &Path) -> Result<Zeroizing<Vec<u8>>, HostError> {
        read_attachment_source(source, MAX_ATTACHMENT_BYTES).map_err(map_native_cli_host)
    }

    // Real filesystem, like the pair above: the point of this crate's
    // tests is the ceremony around the read, and a fake that never
    // touched a disk could not show that a malformed/oversize source is
    // refused before any vault is opened.
    fn read_external_import_source(
        &self,
        source: &Path,
    ) -> Result<Zeroizing<Vec<u8>>, HostError> {
        read_external_import_source(source, MAX_EXTERNAL_IMPORT_SOURCE_BYTES)
            .map_err(map_native_cli_host)
    }

    fn write_attachment_export(
        &self,
        destination: &Path,
        contents: &[u8],
    ) -> Result<(), HostError> {
        write_attachment_export(destination, contents).map_err(map_native_cli_host)
    }

    fn confirm_attachment_export(&self) -> Result<bool, HostError> {
        Ok(self.text()?.as_str() == "yes")
    }

    fn fill_entropy(&self, output: &mut [u8]) -> Result<(), HostError> {
        if !self.entropy_available {
            return Err(HostError::Unavailable);
        }
        for (index, byte) in output.iter_mut().enumerate() {
            *byte = u8::try_from(index % 251)
                .unwrap()
                .wrapping_add(self.entropy_seed);
        }
        Ok(())
    }

    fn now_ms(&self) -> Result<u64, HostError> {
        let taken = self.clock_reads.fetch_add(1, Ordering::Relaxed);
        if self
            .clock_reads_before_failure
            .is_some_and(|limit| taken >= limit)
        {
            return Err(HostError::Unavailable);
        }
        Ok(self
            .clock_ms
            .fetch_add(self.clock_step_ms, Ordering::Relaxed))
    }

    fn generation_zero_kdf(&self) -> (u32, u32, u8) {
        (8 * 1024, 1, 1)
    }
}

fn default_invocation(command: Command) -> Result<Invocation, CliFailure> {
    Ok(Invocation {
        selected_vault: None,
        command,
    })
}

fn activate_test_audit_epoch(paths: &LocalVaultPaths, passphrase: Vec<u8>) {
    let prepared = paths.prepare().unwrap();
    let writer = prepared.try_acquire_writer().unwrap();
    let host = TestHost::new(paths.clone(), [passphrase]);
    let (mut access, application_store) =
        authenticated_access(&host, paths, &writer, None).unwrap();
    if access.as_unlocked().unwrap().audit_enabled() {
        access.lock();
        return;
    }
    let (wall_time_ms, randomness) = audited_access_inputs(&host).unwrap();
    access
        .into_unlocked()
        .unwrap()
        .activate_audit_epoch(wall_time_ms, randomness, &application_store)
        .unwrap();
}

#[test]
fn parser_is_closed_and_never_accepts_secret_arguments() {
    let root = TestRoot::new();
    let host = TestHost::new(root.paths(), []);
    for arguments in [
        vec!["init", "--passphrase", "secret"],
        vec!["init", "--vault=personal"],
        vec!["vault"],
        vec!["vault", "create"],
        vec!["vault", "create", "work", "extra"],
        vec!["vault", "create", "bad.name"],
        vec!["--vault"],
        vec!["--vault", "work"],
        vec!["--vault", "work", "--vault", "personal", "status"],
        vec!["--vault", "work", "init"],
        vec!["--vault", "work", "vault", "create", "other"],
        vec!["--vault", "work", "help"],
        vec!["status", "--unsafe-include-secrets"],
        vec!["doctor", "extra"],
        vec!["doctor", "--unlock", "extra"],
        vec!["export"],
        vec!["export", "backup.vpm", "extra"],
        vec!["export", "--passphrase", "secret"],
        vec!["import"],
        vec!["import", "backup.vpm", "extra"],
        vec!["import", "--passphrase", "secret"],
        vec!["restore"],
        vec!["restore", "backup.vpm"],
        vec!["restore", "verify"],
        vec!["restore", "verify", "backup.vpm", "extra"],
        vec!["restore", "verify", "--passphrase", "secret"],
        vec!["audit"],
        vec!["audit", "enable", "extra"],
        vec!["audit", "verify", "extra"],
        vec!["audit", "list", "extra"],
        vec!["audit", "show", "not-a-trace"],
        vec!["audit", "show", "not-a-trace", "extra"],
        vec!["item", "add", "login", "--password", "secret"],
        vec!["item", "add", "secure-note", "--body", "secret"],
        vec!["item", "add", "card", "--number", "4242424242424242"],
        vec!["item", "edit", "not-an-item-id"],
        vec!["item", "delete", "not-an-item-id"],
        vec!["item", "list", "extra"],
        vec!["item", "show", "not-an-item-id"],
        vec!["item", "reveal", "not-an-item-id", "login-password"],
        vec!["item", "reveal", "not-an-item-id", "unknown-field"],
        vec!["search"],
        vec!["search", "portal", "extra"],
        vec!["search", "--query"],
        vec!["history"],
        vec!["history", "list", "not-an-item-id"],
        vec!["history", "list", "not-an-item-id", "extra"],
        vec!["history", "restore", "not-an-item-id", "not-a-revision"],
        vec!["conflict"],
        vec!["conflict", "list", "not-an-item-id"],
        vec![
            "conflict",
            "reveal",
            "not-an-item-id",
            "not-a-revision",
            "login-password",
        ],
        vec!["conflict", "choose", "not-an-item-id", "not-a-revision"],
        vec![
            "conflict",
            "merge",
            "login",
            "not-an-item-id",
            "not-a-revision",
        ],
        vec!["unlock"],
        // VLT-PM44 §2. Every one of these must fail before a prompt, a
        // reservation, or a single byte of randomness.
        vec!["password"],
        vec!["password", "make"],
        vec!["password", "generate"],
        vec!["password", "generate", "extra"],
        vec!["password", "generate", "--reveal", "extra"],
        vec!["password", "generate", "--reveal", "--copy"],
        vec!["password", "generate", "--copy", "--reveal"],
        vec!["password", "generate", "--reveal", "--reveal"],
        vec!["password", "generate", "--reveal", "--jumble"],
        vec!["password", "generate", "--reveal", "--length"],
        vec!["password", "generate", "--reveal", "--length=24"],
        vec![
            "password", "generate", "--reveal", "--length", "24", "--length", "32",
        ],
        vec!["password", "generate", "--reveal", "--length", "+24"],
        vec!["password", "generate", "--reveal", "--length", "-24"],
        vec!["password", "generate", "--reveal", "--length", "024"],
        vec!["password", "generate", "--reveal", "--length", "2_4"],
        vec!["password", "generate", "--reveal", "--length", "24 "],
        vec!["password", "generate", "--reveal", "--length", "twenty"],
        vec!["password", "generate", "--reveal", "--length", ""],
        vec!["password", "generate", "--reveal", "--length", "1024"],
        vec!["password", "generate", "--reveal", "--length", "129"],
        vec!["password", "generate", "--reveal", "--length", "0"],
        vec![
            "password",
            "generate",
            "--reveal",
            "--exclude-ambiguous",
            "--exclude-ambiguous",
        ],
        vec![
            "password",
            "generate",
            "--reveal",
            "--no-digits",
            "--no-digits",
        ],
        vec![
            "password",
            "generate",
            "--reveal",
            "--no-lowercase",
            "--no-uppercase",
            "--no-digits",
            "--no-symbols",
        ],
        // The selector names a target this command never opens.
        vec!["--vault", "work", "password", "generate", "--reveal"],
    ] {
        let output = run(arguments, &host);
        assert_eq!(output.exit_code(), ExitCode::InvalidInput);
        assert_eq!(output.stderr(), "vault-pm: invalid command\n");
    }
    assert!(!root.0.join("config").exists());
}

#[test]
fn search_parser_owns_and_redacts_exactly_one_query() {
    let parsed = parse(["search", "private portal metadata"]);
    assert_eq!(
        parsed,
        default_invocation(Command::Search {
            query: SearchQuery::new("private portal metadata".to_owned()),
        })
    );
    let diagnostic = format!("{parsed:?}");
    assert!(diagnostic.contains("SearchQuery(<redacted>)"));
    assert!(!diagnostic.contains("private portal metadata"));

    assert_eq!(
        parse(["--vault", "work", "search", "portal"]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::Search {
                query: SearchQuery::new("portal".to_owned()),
            },
        })
    );
    assert_eq!(
        parse(["search", ""]),
        default_invocation(Command::Search {
            query: SearchQuery::new(String::new()),
        })
    );
    assert_eq!(
        parse(["--vault", "bad.name", "search", "metadata"]),
        Err(CliFailure::InvalidCommand)
    );
}

#[cfg(unix)]
#[test]
fn search_parser_rejects_non_unicode_after_wiping_prior_owned_values() {
    use std::os::unix::ffi::OsStringExt;

    assert_eq!(
        parse([
            OsString::from("search"),
            OsString::from("metadata query"),
            OsString::from_vec(vec![0xff]),
        ]),
        Err(CliFailure::InvalidCommand)
    );
}

#[test]
fn parser_separates_named_creation_from_command_scoped_selection() {
    let work = ConfigName::new("work".to_owned()).unwrap();
    assert_eq!(
        parse(["vault", "create", "work"]),
        default_invocation(Command::VaultCreate {
            vault: work.clone(),
        })
    );
    assert_eq!(
        parse(["--vault", "work", "status", "--json"]),
        Ok(Invocation {
            selected_vault: Some(work),
            command: Command::Status { json: true },
        })
    );
}

#[test]
fn audit_enable_reports_audit_first_generation_zero_as_idempotently_enabled() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"audit migration passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let enable_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let enabled = run(["audit", "enable"], &enable_host);
    assert_eq!(enabled.exit_code(), ExitCode::Success, "{enabled:?}");
    assert_eq!(enabled.stdout(), "Audit: already enabled.\n");

    let repeated_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let repeated = run(["audit", "enable"], &repeated_host);
    assert_eq!(repeated.exit_code(), ExitCode::Success, "{repeated:?}");
    assert_eq!(repeated.stdout(), "Audit: already enabled.\n");

    let verify_host = TestHost::new(paths, [passphrase]);
    let verified = run(["audit", "verify"], &verify_host);
    assert_eq!(verified.exit_code(), ExitCode::Success, "{verified:?}");
    assert!(verified.stdout().contains("commits=1"), "{verified:?}");
    assert!(verified.stdout().contains("audit_events=1"), "{verified:?}");
}

#[test]
fn audit_history_is_trace_selectable_and_logs_missing_lookups() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"traceable audit passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    activate_test_audit_epoch(&paths, passphrase.clone());

    let list_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 2);
    let listed = run(["audit", "list"], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    let rows = listed.stdout().lines().collect::<Vec<_>>();
    assert_eq!(rows.len(), 2, "{listed:?}");
    assert!(rows[0].contains("\tcounter=2\taction=audit_read\toutcome=succeeded\t"));
    assert!(rows[1].contains("\tcounter=1\taction=vault_initialize\toutcome=succeeded\t"));
    let listed_trace = rows[0].split('\t').next().unwrap();
    assert!(OperationId::from_user_string(listed_trace).is_ok());
    assert!(!listed.stdout().contains("traceable audit passphrase"));
    assert!(!listed.stdout().contains("personal"));

    let show_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 3);
    let shown = run(["audit", "show", listed_trace], &show_host);
    assert_eq!(shown.exit_code(), ExitCode::Success, "{shown:?}");
    assert_eq!(shown.stdout(), format!("{}\n", rows[0]));

    let missing_trace = OperationId::new([0xff; 32]).to_user_string();
    let missing_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 4);
    let missing = run(["audit", "show", missing_trace.as_str()], &missing_host);
    assert_eq!(missing.exit_code(), ExitCode::NotFound, "{missing:?}");
    assert!(missing.stdout().is_empty());
    assert_eq!(missing.stderr(), "vault-pm: not found\n");

    let verify_host = TestHost::with_entropy_seed(paths, [passphrase], 5);
    let verified = run(["audit", "verify"], &verify_host);
    assert_eq!(verified.exit_code(), ExitCode::Success, "{verified:?}");
    assert!(verified.stdout().contains("audit_events=4"), "{verified:?}");
}

#[test]
fn item_identity_parsers_require_the_canonical_item_id() {
    let item_id = ItemId::new([0x5a; 16]);
    let canonical = item_id.to_user_string();
    assert_eq!(
        parse(["item", "show", canonical.as_str()]),
        default_invocation(Command::ItemShow { item_id })
    );
    assert_eq!(
        parse(["item", "show", canonical.to_lowercase().as_str()]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["item", "reveal", canonical.as_str(), "login-password",]),
        default_invocation(Command::ItemReveal {
            item_id,
            field: SecretFieldV1::LoginPassword,
        })
    );
    assert_eq!(
        parse([
            "--vault",
            "work",
            "item",
            "reveal",
            canonical.as_str(),
            "secure-note-body",
        ]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ItemReveal {
                item_id,
                field: SecretFieldV1::SecureNoteBody,
            },
        })
    );
    assert_eq!(
        parse([
            "item",
            "reveal",
            canonical.to_lowercase().as_str(),
            "login-password",
        ]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["item", "reveal", canonical.as_str(), "password"]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["item", "edit", canonical.as_str()]),
        default_invocation(Command::ItemEdit { item_id })
    );
    assert_eq!(
        parse(["item", "delete", canonical.as_str()]),
        default_invocation(Command::ItemDelete { item_id })
    );
    assert_eq!(
        parse(["history", "list", canonical.as_str()]),
        default_invocation(Command::HistoryList { item_id })
    );
    let revision_id = RevisionId::new([0x6b; 32]);
    let revision = revision_id.to_user_string();
    assert_eq!(
        parse(["history", "restore", canonical.as_str(), revision.as_str(),]),
        default_invocation(Command::HistoryRestore {
            item_id,
            revision_id,
        })
    );
    assert_eq!(
        parse([
            "history",
            "restore",
            canonical.as_str(),
            revision.to_lowercase().as_str(),
        ]),
        Err(CliFailure::InvalidCommand)
    );
}

#[test]
fn conflict_parsers_require_canonical_item_and_revision_selectors() {
    let item_id = ItemId::new([0x5c; 16]);
    let revision_id = RevisionId::new([0x6d; 32]);
    let item = item_id.to_user_string();
    let revision = revision_id.to_user_string();
    assert_eq!(
        parse(["conflict", "list", item.as_str()]),
        default_invocation(Command::ConflictList { item_id })
    );
    assert_eq!(
        parse([
            "conflict",
            "reveal",
            item.as_str(),
            revision.as_str(),
            "login-password",
        ]),
        default_invocation(Command::ConflictReveal {
            item_id,
            revision_id,
            field: SecretFieldV1::LoginPassword,
        })
    );
    assert_eq!(
        parse([
            "--vault",
            "work",
            "conflict",
            "choose",
            item.as_str(),
            revision.as_str(),
        ]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ConflictChoose {
                item_id,
                revision_id,
            },
        })
    );
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "login",
            item.as_str(),
            revision.as_str(),
        ]),
        default_invocation(Command::ConflictMergeLogin {
            item_id,
            base_revision: revision_id,
        })
    );
    assert_eq!(
        parse([
            "--vault",
            "work",
            "conflict",
            "merge",
            "login",
            item.as_str(),
            revision.as_str(),
        ]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ConflictMergeLogin {
                item_id,
                base_revision: revision_id,
            },
        })
    );
    assert_eq!(
        parse([
            "--vault",
            "work",
            "conflict",
            "reveal",
            item.as_str(),
            revision.as_str(),
            "secure-note-body",
        ]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ConflictReveal {
                item_id,
                revision_id,
                field: SecretFieldV1::SecureNoteBody,
            },
        })
    );
    assert_eq!(
        parse(["conflict", "list", item.to_lowercase().as_str()]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse([
            "conflict",
            "choose",
            item.as_str(),
            revision.to_lowercase().as_str(),
        ]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse([
            "conflict",
            "reveal",
            item.as_str(),
            revision.to_lowercase().as_str(),
            "login-password",
        ]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse([
            "conflict",
            "reveal",
            item.as_str(),
            revision.as_str(),
            "password",
        ]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "secure-note",
            item.as_str(),
            revision.as_str(),
        ]),
        default_invocation(Command::ConflictMergeSecureNote {
            item_id,
            base_revision: revision_id,
        })
    );
    assert_eq!(
        parse([
            "--vault",
            "work",
            "conflict",
            "merge",
            "secure-note",
            item.as_str(),
            revision.as_str(),
        ]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ConflictMergeSecureNote {
                item_id,
                base_revision: revision_id,
            },
        })
    );
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "card",
            item.as_str(),
            revision.as_str(),
        ]),
        default_invocation(Command::ConflictMergeCard {
            item_id,
            base_revision: revision_id,
        })
    );
    assert_eq!(
        parse([
            "--vault",
            "work",
            "conflict",
            "merge",
            "card",
            item.as_str(),
            revision.as_str(),
        ]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ConflictMergeCard {
                item_id,
                base_revision: revision_id,
            },
        })
    );
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "api-key",
            item.as_str(),
            revision.as_str(),
        ]),
        default_invocation(Command::ConflictMergeApiKey {
            item_id,
            base_revision: revision_id,
        })
    );
    assert_eq!(
        parse([
            "--vault",
            "work",
            "conflict",
            "merge",
            "api-key",
            item.as_str(),
            revision.as_str(),
        ]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ConflictMergeApiKey {
                item_id,
                base_revision: revision_id,
            },
        })
    );
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "database-credential",
            item.as_str(),
            revision.as_str(),
        ]),
        default_invocation(Command::ConflictMergeDatabaseCredential {
            item_id,
            base_revision: revision_id,
        })
    );
    assert_eq!(
        parse([
            "--vault",
            "work",
            "conflict",
            "merge",
            "database-credential",
            item.as_str(),
            revision.as_str(),
        ]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ConflictMergeDatabaseCredential {
                item_id,
                base_revision: revision_id,
            },
        })
    );
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "totp",
            item.as_str(),
            revision.as_str()
        ]),
        default_invocation(Command::ConflictMergeTotp {
            item_id,
            base_revision: revision_id,
        })
    );
    assert_eq!(
        parse([
            "--vault",
            "work",
            "conflict",
            "merge",
            "totp",
            item.as_str(),
            revision.as_str(),
        ]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ConflictMergeTotp {
                item_id,
                base_revision: revision_id,
            },
        })
    );
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "opaque",
            item.as_str(),
            revision.as_str()
        ]),
        default_invocation(Command::ConflictMergeOpaque {
            item_id,
            base_revision: revision_id,
        })
    );
    assert_eq!(
        parse([
            "--vault",
            "work",
            "conflict",
            "merge",
            "opaque",
            item.as_str(),
            revision.as_str(),
        ]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ConflictMergeOpaque {
                item_id,
                base_revision: revision_id,
            },
        })
    );
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "login",
            item.as_str(),
            revision.to_lowercase().as_str(),
        ]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "secure-note",
            item.as_str(),
            revision.to_lowercase().as_str(),
        ]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "api-key",
            item.as_str(),
            revision.to_lowercase().as_str(),
        ]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["conflict", "merge", "api-key", item.as_str()]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "database-credential",
            item.as_str(),
            revision.to_lowercase().as_str(),
        ]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["conflict", "merge", "database-credential", item.as_str()]),
        Err(CliFailure::InvalidCommand)
    );
    // The schema selector is closed: no abbreviation stands in for it.
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "database",
            item.as_str(),
            revision.as_str(),
        ]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "totp",
            item.as_str(),
            revision.to_lowercase().as_str(),
        ]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["conflict", "merge", "totp", item.as_str()]),
        Err(CliFailure::InvalidCommand)
    );
    // The TOTP selector is closed too: neither the record name nor a
    // longer spelling stands in for it.
    for alias in ["totp-seed", "otp", "TOTP"] {
        assert_eq!(
            parse(["conflict", "merge", alias, item.as_str(), revision.as_str()]),
            Err(CliFailure::InvalidCommand)
        );
    }
    assert_eq!(
        parse([
            "conflict",
            "merge",
            "opaque",
            item.as_str(),
            revision.to_lowercase().as_str(),
        ]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["conflict", "merge", "opaque", item.as_str()]),
        Err(CliFailure::InvalidCommand)
    );
    // So is the opaque selector. "custom" and "unknown" describe the same
    // records but are not the accepted spelling.
    for alias in ["custom", "unknown", "Opaque"] {
        assert_eq!(
            parse(["conflict", "merge", alias, item.as_str(), revision.as_str()]),
            Err(CliFailure::InvalidCommand)
        );
    }
}

#[test]
fn audit_show_parser_requires_the_canonical_trace_id() {
    let trace_id = OperationId::new([0x7c; 32]);
    let canonical = trace_id.to_user_string();
    assert_eq!(
        parse(["audit", "show", canonical.as_str()]),
        default_invocation(Command::AuditShow { trace_id })
    );
    assert_eq!(
        parse(["audit", "show", canonical.to_lowercase().as_str()]),
        Err(CliFailure::InvalidCommand)
    );
}

#[test]
fn portable_export_parser_accepts_exactly_one_explicit_destination() {
    assert_eq!(
        parse(["export", "backup.vpm"]),
        default_invocation(Command::PortableExport {
            destination: PathBuf::from("backup.vpm"),
            best_effort: false,
        })
    );
    assert_eq!(parse(["export"]), Err(CliFailure::InvalidCommand));
    assert_eq!(
        parse(["export", "backup.vpm", "extra"]),
        Err(CliFailure::InvalidCommand)
    );
}

#[test]
fn portable_export_parser_accepts_the_best_effort_flag_after_the_destination() {
    assert_eq!(
        parse(["export", "backup.vpm", "--best-effort"]),
        default_invocation(Command::PortableExport {
            destination: PathBuf::from("backup.vpm"),
            best_effort: true,
        })
    );
    // Closed to this one fixed position, matching every other
    // flags-after-positional grammar in this parser.
    assert_eq!(
        parse(["export", "--best-effort", "backup.vpm"]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["export", "backup.vpm", "--best-effort", "extra"]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["export", "backup.vpm", "--jumble"]),
        Err(CliFailure::InvalidCommand)
    );
    // The sole positional token, so it is a destination named
    // `--best-effort`, not the flag -- VLT-PM17 §2's existing rule that
    // a path beginning with `-` is a path value whenever it is the only
    // positional argument present.
    assert_eq!(
        parse(["export", "--best-effort"]),
        default_invocation(Command::PortableExport {
            destination: PathBuf::from("--best-effort"),
            best_effort: false,
        })
    );
    // `Strict`'s own failure carries no hint that this flag exists
    // (VLT-PM05 §13.9's error taxonomy stays static and context-free,
    // like every other command's), so `--help` is one of this flag's
    // few real discovery paths and must actually document it.
    assert!(USAGE.contains("vault-pm [--vault NAME] export FILE [--best-effort]\n"));
}

#[test]
fn excluded_items_report_lists_the_count_then_every_id_on_its_own_line() {
    // The mechanism that actually produces an exclusion (a real
    // peer-synced poisoned record, VLT-PM05 §13.9) is proven end to
    // end in `vault-pm-application`'s own test suite, which has the
    // low-level signing/sealing fixtures this crate does not; this
    // pins the CLI's own rendering of that outcome directly.
    let ids = [ItemId::new([0x11; 16]), ItemId::new([0x22; 16])];
    let output = CliOutput::success("Portable export written.\n").with_excluded_items(&ids);
    assert_eq!(
        output.stdout(),
        format!(
            "Portable export written.\nExcluded (too large to include): 2\n{}\n{}\n",
            ids[0].to_user_string(),
            ids[1].to_user_string(),
        )
    );
    assert_eq!(output.stderr(), "");
    assert_eq!(output.exit_code(), ExitCode::Success);

    // Zero excluded items never reaches this method in production
    // (`portable_export` only calls it when the list is non-empty),
    // but the method itself still degrades to just the count line
    // rather than an empty, confusing header with nothing under it.
    let none = CliOutput::success("Portable export written.\n").with_excluded_items(&[]);
    assert_eq!(
        none.stdout(),
        "Portable export written.\nExcluded (too large to include): 0\n"
    );
}

#[test]
fn portable_import_parser_accepts_exactly_one_explicit_source() {
    assert_eq!(
        parse(["import", "portable", "backup.vpm"]),
        default_invocation(Command::PortableImport {
            source: PathBuf::from("backup.vpm")
        })
    );
    assert_eq!(parse(["import"]), Err(CliFailure::InvalidCommand));
    assert_eq!(
        parse(["import", "portable"]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["import", "portable", "backup.vpm", "extra"]),
        Err(CliFailure::InvalidCommand)
    );
}

#[test]
fn external_import_parser_requires_an_explicit_format_keyword() {
    assert_eq!(
        parse(["import", "bitwarden", "export.json"]),
        default_invocation(Command::ImportBitwarden {
            source: PathBuf::from("export.json")
        })
    );
    assert_eq!(
        parse(["import", "csv", "export.csv"]),
        default_invocation(Command::ImportCsv {
            source: PathBuf::from("export.csv")
        })
    );
    assert_eq!(
        parse(["import", "kdbx", "export.kdbx"]),
        default_invocation(Command::ImportKdbx {
            source: PathBuf::from("export.kdbx")
        })
    );
    assert_eq!(
        parse(["import", "bitwarden"]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["import", "bitwarden", "export.json", "extra"]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["import", "1password", "export.1pux"]),
        Err(CliFailure::InvalidCommand)
    );
}

#[test]
fn portable_restore_verify_parser_accepts_exactly_one_explicit_source() {
    assert_eq!(
        parse(["restore", "verify", "backup.vpm"]),
        default_invocation(Command::PortableRestoreVerify {
            source: PathBuf::from("backup.vpm")
        })
    );
    assert_eq!(
        parse(["restore", "verify"]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["restore", "verify", "backup.vpm", "extra"]),
        Err(CliFailure::InvalidCommand)
    );
}

#[test]
fn portable_restore_parser_requires_an_explicit_named_target() {
    let work = ConfigName::new("work".to_owned()).unwrap();
    assert_eq!(
        parse(["--vault", "work", "restore", "backup.vpm"]),
        Ok(Invocation {
            selected_vault: Some(work),
            command: Command::PortableRestore {
                source: PathBuf::from("backup.vpm"),
            },
        })
    );
    assert_eq!(
        parse(["restore", "backup.vpm"]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["--vault", "work", "restore", "backup.vpm", "extra"]),
        Err(CliFailure::InvalidCommand)
    );
}

#[test]
fn init_survives_restart_and_locked_queries_are_redacted() {
    let root = TestRoot::new();
    let paths = root.paths();
    let init_host = TestHost::new(paths.clone(), [b"correct horse battery staple".to_vec()]);
    let initialized = run(["init"], &init_host);
    assert_eq!(
        initialized.exit_code(),
        ExitCode::Success,
        "{initialized:?}"
    );
    assert_eq!(initialized.stdout(), "Vault initialized.\n");
    assert!(initialized.stderr().is_empty());

    let restarted = TestHost::new(paths, []);
    let status = run(["status", "--json"], &restarted);
    assert_eq!(status.exit_code(), ExitCode::Success);
    assert_eq!(status.stdout(), "{\"state\":\"locked\"}\n");
    assert!(!status.stdout().contains("personal"));

    let doctor = run(["doctor"], &restarted);
    assert_eq!(doctor.exit_code(), ExitCode::Locked);
    assert_eq!(doctor.stdout(), "Doctor: authentication_required\n");
    assert!(doctor.stderr().is_empty());
}

#[test]
fn named_target_creation_preserves_default_and_selection_is_isolated() {
    let root = TestRoot::new();
    let paths = root.paths();
    let personal_passphrase = b"personal target passphrase".to_vec();
    let work_passphrase = b"work target passphrase".to_vec();
    let init_host =
        TestHost::with_entropy_seed(paths.clone(), [personal_passphrase.clone()], 1);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let layout = paths.prepare().unwrap();
    let writer = layout.try_acquire_writer().unwrap();
    let exact_before_failure = writer.load_config().unwrap().unwrap();
    drop(writer);
    drop(layout);
    let failed_host =
        TestHost::without_entropy(paths.clone(), [b"unused target passphrase".to_vec()]);
    let failed = run(["vault", "create", "failed"], &failed_host);
    assert_eq!(failed.exit_code(), ExitCode::Provider, "{failed:?}");
    let layout = paths.prepare().unwrap();
    let writer = layout.try_acquire_writer().unwrap();
    assert_eq!(writer.load_config().unwrap().unwrap(), exact_before_failure);
    drop(writer);
    drop(layout);

    let create_host = TestHost::with_entropy_seed(paths.clone(), [work_passphrase.clone()], 19);
    let created = run(["vault", "create", "work"], &create_host);
    assert_eq!(created.exit_code(), ExitCode::Success, "{created:?}");
    assert_eq!(created.stdout(), "Vault target created.\n");

    let layout = paths.prepare().unwrap();
    let writer = layout.try_acquire_writer().unwrap();
    let exact = writer.load_config().unwrap().unwrap();
    let config = decode_config(&exact).unwrap();
    let personal_name = ConfigName::new("personal".to_owned()).unwrap();
    let work_name = ConfigName::new("work".to_owned()).unwrap();
    assert_eq!(config.default_vault(), &personal_name);
    assert_eq!(config.vaults().len(), 2);
    let personal = config.select_vault(Some(&personal_name)).unwrap();
    let work = config.select_vault(Some(&work_name)).unwrap();
    assert_ne!(personal.locator(), work.locator());
    assert_ne!(personal.local_store(), work.local_store());
    let work_storage = config.storage().get(work.local_store()).unwrap();
    assert_eq!(work_storage.kind(), StorageKind::Filesystem);
    assert_eq!(
        Path::new(work_storage.location().as_str()),
        target_object_root(&paths, work.locator().as_bytes())
    );
    drop(writer);
    drop(layout);

    let locked = TestHost::new(paths.clone(), []);
    assert_eq!(
        run(["--vault", "work", "status"], &locked).stdout(),
        "Status: locked\n"
    );
    let unknown = run(["--vault", "missing", "status"], &locked);
    assert_eq!(unknown.exit_code(), ExitCode::NotFound, "{unknown:?}");

    let verify_work = TestHost::with_entropy_seed(paths.clone(), [work_passphrase.clone()], 20);
    let verified = run(["--vault", "work", "audit", "verify"], &verify_work);
    assert_eq!(verified.exit_code(), ExitCode::Success, "{verified:?}");
    assert!(verified.stdout().contains("audit_events=1"));

    let add_work = TestHost::with_texts(
        paths.clone(),
        [
            work_passphrase.clone(),
            b"work-only secret".to_vec(),
            Vec::new(),
        ],
        [
            "Work-only login".to_owned(),
            "work@example.test".to_owned(),
            "0".to_owned(),
        ],
    );
    let added = run(["--vault", "work", "item", "add", "login"], &add_work);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");

    let list_personal =
        TestHost::with_entropy_seed(paths.clone(), [personal_passphrase.clone()], 21);
    let personal_items = run(["item", "list"], &list_personal);
    assert_eq!(personal_items.stdout(), "No items.\n", "{personal_items:?}");

    let list_work = TestHost::with_entropy_seed(paths.clone(), [work_passphrase.clone()], 22);
    let work_items = run(["--vault", "work", "item", "list"], &list_work);
    assert_eq!(work_items.exit_code(), ExitCode::Success, "{work_items:?}");
    assert!(work_items.stdout().contains("Work-only login"));

    let search_personal =
        TestHost::with_entropy_seed(paths.clone(), [personal_passphrase.clone()], 24);
    let personal_matches = run(["search", "Work-only login"], &search_personal);
    assert_eq!(
        personal_matches.exit_code(),
        ExitCode::Success,
        "{personal_matches:?}"
    );
    assert_eq!(personal_matches.stdout(), "No matches.\n");

    let search_work = TestHost::with_entropy_seed(paths.clone(), [work_passphrase.clone()], 25);
    let work_matches = run(
        ["--vault", "work", "search", "Work-only login"],
        &search_work,
    );
    assert_eq!(
        work_matches.exit_code(),
        ExitCode::Success,
        "{work_matches:?}"
    );
    assert!(work_matches.stdout().contains("Work-only login"));

    let audit_work = TestHost::with_entropy_seed(paths.clone(), [work_passphrase.clone()], 23);
    let events = run(["--vault", "work", "audit", "list"], &audit_work);
    assert_eq!(events.exit_code(), ExitCode::Success, "{events:?}");
    assert!(events
        .stdout()
        .contains("\tcounter=1\taction=vault_initialize\toutcome=succeeded\t"));

    let duplicate = TestHost::new(paths, []);
    let repeated = run(["vault", "create", "work"], &duplicate);
    assert_eq!(repeated.exit_code(), ExitCode::InvalidInput);
    assert_eq!(repeated.stderr(), "vault-pm: already initialized\n");
}

#[test]
fn selected_uncomposed_provider_fails_closed_without_config_payloads() {
    let root = TestRoot::new();
    let paths = root.paths();
    let init_host = TestHost::new(paths.clone(), [b"provider test passphrase".to_vec()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let layout = paths.prepare().unwrap();
    let writer = layout.try_acquire_writer().unwrap();
    let exact = writer.load_config().unwrap().unwrap();
    let config = decode_config(&exact).unwrap();
    let remote_store = ConfigName::new("remote".to_owned()).unwrap();
    let mut storage = config.storage().clone();
    storage.insert(
        remote_store.clone(),
        StorageConfigV1::new(
            StorageKind::GoogleDrive,
            StorageLocation::new("private-provider-folder").unwrap(),
            CredentialRef::new("keychain:private-provider-token").unwrap(),
        ),
    );
    let mut vaults = config.vaults().clone();
    vaults.insert(
        ConfigName::new("remote".to_owned()).unwrap(),
        VaultConfigV1::new(
            ConfigVaultLocator::new([0x91; 32]),
            remote_store,
            Vec::new(),
            DEFAULT_AUTO_LOCK_SECONDS,
            DEFAULT_CLIPBOARD_CLEAR_SECONDS,
        )
        .unwrap(),
    );
    vaults.insert(
        ConfigName::new("shared".to_owned()).unwrap(),
        VaultConfigV1::new(
            ConfigVaultLocator::new([0x92; 32]),
            config.select_vault(None).unwrap().local_store().clone(),
            Vec::new(),
            DEFAULT_AUTO_LOCK_SECONDS,
            DEFAULT_CLIPBOARD_CLEAR_SECONDS,
        )
        .unwrap(),
    );
    let replacement =
        VaultPmConfigV1::new(config.default_vault().clone(), vaults, storage).unwrap();
    writer
        .compare_exchange_config(&exact, render_config(&replacement).as_bytes())
        .unwrap();
    drop(writer);
    drop(layout);

    let host = TestHost::new(paths, []);
    let output = run(["--vault", "remote", "status"], &host);
    assert_eq!(output.exit_code(), ExitCode::Unsupported, "{output:?}");
    assert_eq!(output.stderr(), "vault-pm: unsupported capability\n");
    assert!(!output.stderr().contains("private-provider"));
    assert!(!output.stderr().contains("keychain"));

    let shared = run(["--vault", "shared", "status"], &host);
    assert_eq!(shared.exit_code(), ExitCode::Unsupported, "{shared:?}");
    assert_eq!(shared.stderr(), "vault-pm: unsupported capability\n");
}

#[test]
fn authenticated_audit_and_doctor_unlock_for_one_operation() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"correct horse battery staple".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let audit_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let audit = run(["audit", "verify"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert_eq!(
        audit.stdout(),
        "Audit: verified (announcements=1 commits=1 catalogs=1 revisions=0 items=0 audit_events=1)\n"
    );
    assert!(audit.stderr().is_empty());

    let doctor_host = TestHost::new(paths.clone(), [passphrase]);
    let doctor = run(["doctor", "--unlock"], &doctor_host);
    assert_eq!(doctor.exit_code(), ExitCode::Success, "{doctor:?}");
    assert_eq!(doctor.stdout(), "Doctor: healthy\n");
    assert!(doctor.stderr().is_empty());

    let locked = TestHost::new(paths, []);
    assert_eq!(run(["status"], &locked).stdout(), "Status: locked\n");
}

#[test]
fn active_epoch_routes_direct_cli_reads_through_durable_audit_events() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"audited cli passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    let add_host = TestHost::with_texts(
        paths.clone(),
        [
            passphrase.clone(),
            b"audited item secret".to_vec(),
            Vec::new(),
        ],
        [
            "Audited CLI item".to_owned(),
            "user@example.test".to_owned(),
            "0".to_owned(),
        ],
    );
    assert_eq!(
        run(["item", "add", "login"], &add_host).exit_code(),
        ExitCode::Success
    );
    let item_id =
        ItemId::new([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]).to_user_string();
    activate_test_audit_epoch(&paths, passphrase.clone());

    for arguments in [
        vec!["item", "list"],
        vec!["item", "show", item_id.as_str()],
        vec!["history", "list", item_id.as_str()],
        vec!["search", "user@example.test"],
    ] {
        let host = TestHost::new(paths.clone(), [passphrase.clone()]);
        let output = run(arguments, &host);
        assert_eq!(output.exit_code(), ExitCode::Success, "{output:?}");
        assert!(!output.stdout().contains("audited item secret"));
    }

    for invalid_query in [String::new(), "line\nbreak".to_owned(), "x".repeat(257)] {
        let invalid_host = TestHost::new(paths.clone(), [passphrase.clone()]);
        let invalid = run(["search".to_owned(), invalid_query], &invalid_host);
        assert_eq!(invalid.exit_code(), ExitCode::InvalidInput, "{invalid:?}");
        assert!(invalid.stdout().is_empty());
    }

    let secret_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let secret = run(["search", "audited item secret"], &secret_host);
    assert_eq!(secret.exit_code(), ExitCode::Success, "{secret:?}");
    assert_eq!(secret.stdout(), "No matches.\n");
    assert!(!secret.stdout().contains("audited item secret"));

    let audit_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let audit = run(["audit", "verify"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert!(audit.stdout().contains("commits=10"), "{audit:?}");
    assert!(audit.stdout().contains("audit_events=10"), "{audit:?}");

    let list_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let listed = run(["audit", "list"], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert!(listed
        .stdout()
        .contains("action=item_search\toutcome=succeeded"));
    assert!(listed
        .stdout()
        .contains("action=item_search\toutcome=failed"));
    for forbidden in [
        "user@example.test",
        "audited item secret",
        "private portal metadata",
    ] {
        assert!(!listed.stdout().contains(forbidden), "{listed:?}");
    }

    let doctor_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let doctor = run(["doctor", "--unlock"], &doctor_host);
    assert_eq!(doctor.exit_code(), ExitCode::Success, "{doctor:?}");

    let final_host = TestHost::new(paths, [passphrase]);
    let final_audit = run(["audit", "verify"], &final_host);
    assert_eq!(
        final_audit.exit_code(),
        ExitCode::Success,
        "{final_audit:?}"
    );
    assert!(
        final_audit.stdout().contains("commits=13"),
        "{final_audit:?}"
    );
    assert!(
        final_audit.stdout().contains("audit_events=13"),
        "{final_audit:?}"
    );
}

#[test]
fn active_epoch_records_item_create_prompt_failure_before_returning() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"audited create failure passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    activate_test_audit_epoch(&paths, passphrase.clone());

    let failed_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let failed = run(["item", "add", "login"], &failed_host);
    assert_eq!(failed.exit_code(), ExitCode::Provider, "{failed:?}");
    assert!(failed.stdout().is_empty());

    let invalid_count_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.clone(), b"uncommitted secret".to_vec()],
        [
            "Invalid URL count".to_owned(),
            "invalid@example.test".to_owned(),
            "17".to_owned(),
        ],
    );
    let invalid_count = run(["item", "add", "login"], &invalid_count_host);
    assert_eq!(
        invalid_count.exit_code(),
        ExitCode::InvalidInput,
        "{invalid_count:?}"
    );
    assert!(invalid_count.stdout().is_empty());

    let list_host = TestHost::with_entropy_seed(paths, [passphrase], 2);
    let audit = run(["audit", "list"], &list_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    let expected_item =
        ItemId::new([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]).to_user_string();
    assert!(
        audit.stdout().contains(&format!(
            "action=item_create\toutcome=failed\ttime=1700000000000\titem={expected_item}"
        )),
        "{audit:?}"
    );
    assert_eq!(
        audit
            .stdout()
            .matches("action=item_create\toutcome=failed")
            .count(),
        2,
        "{audit:?}"
    );
    assert!(!audit.stdout().contains("audited create failure passphrase"));
    assert!(!audit.stdout().contains("uncommitted secret"));
}

#[test]
fn portable_export_is_encrypted_audited_and_never_overwrites() {
    let root = TestRoot::new();
    let paths = root.paths();
    let vault_passphrase = b"portable source passphrase".to_vec();
    let export_passphrase = b"distinct export passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [vault_passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    activate_test_audit_epoch(&paths, vault_passphrase.clone());

    let destination = root.0.join("backup.vpm");
    let export_host = TestHost::new(
        paths.clone(),
        [vault_passphrase.clone(), export_passphrase.clone()],
    );
    let exported = run(
        [
            "export",
            destination.to_str().expect("UTF-8 test destination"),
        ],
        &export_host,
    );
    assert_eq!(exported.exit_code(), ExitCode::Success, "{exported:?}");
    assert_eq!(exported.stdout(), "Portable export written.\n");
    let artifact = fs::read(&destination).unwrap();
    assert!(!artifact.is_empty());
    assert!(!artifact
        .windows(vault_passphrase.len())
        .any(|window| window == vault_passphrase));
    assert!(!artifact
        .windows(export_passphrase.len())
        .any(|window| window == export_passphrase));
    let opened = coding_adventures_vault_pm_application::open_portable_with_passphrase(
        &artifact,
        Zeroizing::new(export_passphrase.clone()),
        coding_adventures_vault_pm_application::PortableOpenPolicyV1::new(8 * 1024, 1, 1)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(opened.item_count(), 0);
    assert_eq!(opened.candidate_count(), 0);

    let repeated_host = TestHost::new(
        paths.clone(),
        [vault_passphrase.clone(), export_passphrase.clone()],
    );
    let repeated = run(
        [
            "export",
            destination.to_str().expect("UTF-8 test destination"),
        ],
        &repeated_host,
    );
    assert_eq!(repeated.exit_code(), ExitCode::InvalidInput, "{repeated:?}");
    assert_eq!(fs::read(&destination).unwrap(), artifact);

    let audit_host = TestHost::with_entropy_seed(paths, [vault_passphrase], 8);
    let audit = run(["audit", "list"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert_eq!(audit.stdout().matches("action=portable_export").count(), 2);
    assert_eq!(audit.stdout().matches("outcome=succeeded").count(), 4);
    assert!(!audit.stdout().contains("distinct export passphrase"));
    assert!(!audit.stdout().contains("backup.vpm"));
}

#[test]
fn active_epoch_records_export_prompt_failure_before_returning() {
    let root = TestRoot::new();
    let paths = root.paths();
    let vault_passphrase = b"portable failure passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [vault_passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    activate_test_audit_epoch(&paths, vault_passphrase.clone());

    let destination = root.0.join("never-written.vpm");
    let failed_host = TestHost::new(paths.clone(), [vault_passphrase.clone()]);
    let failed = run(
        [
            "export",
            destination.to_str().expect("UTF-8 test destination"),
        ],
        &failed_host,
    );
    assert_eq!(failed.exit_code(), ExitCode::Provider, "{failed:?}");
    assert!(!destination.exists());

    let audit_host = TestHost::with_entropy_seed(paths, [vault_passphrase], 9);
    let audit = run(["audit", "list"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert!(audit
        .stdout()
        .contains("action=portable_export\toutcome=failed"));
    assert!(!audit.stdout().contains("never-written.vpm"));
    assert!(!audit.stdout().contains("portable failure passphrase"));
}

// === VLT-PM49: Bitwarden JSON / browser CSV external import ============

#[test]
fn import_bitwarden_creates_a_login_item_and_leaks_no_secret() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"bitwarden import passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let source = root.0.join("bitwarden.json");
    fs::write(
        &source,
        br#"{"items":[{"type":1,"name":"GitHub Import","notes":null,
            "login":{"username":"alice","password":"hunter2-super-secret",
            "uris":[{"uri":"https://github.com"}]}}]}"#,
    )
    .unwrap();

    let import_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let imported = run(
        ["import", "bitwarden", source.to_str().unwrap()],
        &import_host,
    );
    assert_eq!(imported.exit_code(), ExitCode::Success, "{imported:?}");
    assert_eq!(
        imported.stdout(),
        "Import complete: created=1 skipped=0 failed=0\n"
    );
    assert!(!imported.stdout().contains("hunter2"));
    assert!(!imported.stdout().contains("GitHub"));

    let list_host = TestHost::new(paths, [passphrase]);
    let listed = run(["item", "list"], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert!(listed.stdout().contains("GitHub Import"));
    assert!(listed.stdout().contains(LOGIN_V1));
    assert!(!listed.stdout().contains("hunter2"));
}

/// A Bitwarden login carrying a TOTP seed becomes two `to_create`
/// entries, and the command attempts both through independent
/// authenticated sessions (VLT-PM49 §4). `mapping_login_with_totp_
/// produces_two_outcomes` above proves the actual splitting/mapping
/// logic in isolation; what this end-to-end test can additionally
/// prove without a real OS CSPRNG is that the command runs both
/// attempts to completion, reports a real outcome for each, and never
/// echoes the seed -- not that a fixed-pattern *test* entropy source
/// happens to avoid a same-length collision across the two attempts
/// the way a genuine CSPRNG always would.
#[test]
fn import_bitwarden_login_with_totp_attempts_both_items_and_leaks_no_seed() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"bitwarden totp import passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let source = root.0.join("bitwarden-totp.json");
    fs::write(
        &source,
        br#"{"items":[{"type":1,"name":"AWS Root",
            "login":{"username":"root","password":"pw",
            "totp":"JBSWY3DPEHPK3PXP","uris":[]}}]}"#,
    )
    .unwrap();

    let import_host = TestHost::new(paths, [passphrase.clone(), passphrase]);
    let imported = run(
        ["import", "bitwarden", source.to_str().unwrap()],
        &import_host,
    );
    assert_eq!(imported.exit_code(), ExitCode::Success, "{imported:?}");
    assert!(!imported.stdout().contains("JBSWY3DPEHPK3PXP"));
    let counts: Vec<u64> = imported
        .stdout()
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap())
        .collect();
    assert_eq!(counts.len(), 3, "{imported:?}");
    let [created, skipped, failed] = [counts[0], counts[1], counts[2]];
    assert_eq!(skipped, 0);
    // Both attempts ran (nothing was silently dropped from the count):
    // created + failed accounts for both the login and the derived
    // TOTP item.
    assert_eq!(created + failed, 2, "{imported:?}");
    assert!(created >= 1, "the login half must succeed: {imported:?}");
}

#[test]
fn import_csv_creates_a_login_item_and_leaks_no_secret() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"csv import passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let source = root.0.join("chrome-export.csv");
    fs::write(
        &source,
        "name,url,username,password\nExample Site,https://example.test,carol,csv-secret-pw\n",
    )
    .unwrap();

    let import_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let imported = run(["import", "csv", source.to_str().unwrap()], &import_host);
    assert_eq!(imported.exit_code(), ExitCode::Success, "{imported:?}");
    assert_eq!(
        imported.stdout(),
        "Import complete: created=1 skipped=0 failed=0\n"
    );
    assert!(!imported.stdout().contains("csv-secret-pw"));

    let list_host = TestHost::new(paths, [passphrase]);
    let listed = run(["item", "list"], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert!(listed.stdout().contains("Example Site"));
    assert!(!listed.stdout().contains("csv-secret-pw"));
}

/// A file whose every record is an unsupported kind must never
/// authenticate a vault (VLT-PM49 §9 gate 4): an empty secrets queue
/// would turn any attempted prompt into a `Provider` failure, not
/// `Success`.
#[test]
fn import_bitwarden_with_only_unsupported_items_opens_no_vault() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"unsupported only passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let source = root.0.join("identity-only.json");
    fs::write(&source, br#"{"items":[{"type":4,"name":"My Passport"}]}"#).unwrap();

    let import_host = TestHost::new(paths, []);
    let imported = run(
        ["import", "bitwarden", source.to_str().unwrap()],
        &import_host,
    );
    assert_eq!(imported.exit_code(), ExitCode::Success, "{imported:?}");
    assert_eq!(
        imported.stdout(),
        "Import complete: created=0 skipped=1 failed=0\n"
    );
}

/// One supported and one unsupported record in the same file: the
/// unsupported one is skipped without ever calling `fill_entropy`, so
/// this stays within one entropy draw and exercises the mixed count.
#[test]
fn import_bitwarden_mixed_supported_and_unsupported_reports_both_counts() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"mixed import passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let source = root.0.join("mixed.json");
    fs::write(
        &source,
        br#"{"items":[
            {"type":4,"name":"Skipped Identity"},
            {"type":2,"name":"Kept Note","notes":"body"}
        ]}"#,
    )
    .unwrap();

    let import_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let imported = run(
        ["import", "bitwarden", source.to_str().unwrap()],
        &import_host,
    );
    assert_eq!(imported.exit_code(), ExitCode::Success, "{imported:?}");
    assert_eq!(
        imported.stdout(),
        "Import complete: created=1 skipped=1 failed=0\n"
    );

    let list_host = TestHost::new(paths, [passphrase]);
    let listed = run(["item", "list"], &list_host);
    assert!(listed.stdout().contains("Kept Note"));
    assert!(!listed.stdout().contains("Skipped Identity"));
}

/// A well-formed KDBX4 database (built by `vault-import-keepass`'s own
/// test-only encoder, VLT-PM49 §8.9/§10 gate 10) decrypts and creates
/// the expected login item, and neither the KDBX master password nor
/// the entry's own secret ever reaches stdout.
#[test]
fn import_kdbx_creates_a_login_item_and_leaks_no_secret() {
    let root = TestRoot::new();
    let paths = root.paths();
    let vault_passphrase = b"kdbx import vault passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [vault_passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let kdbx_password = b"correct horse battery staple".to_vec();
    let fixture = build_single_login_fixture(
        &kdbx_password,
        "Imported From KeePass",
        "keepass-alice",
        "kdbx-super-secret-pw",
    );
    let source = root.0.join("vault.kdbx");
    fs::write(&source, &fixture).unwrap();

    // First secret answers `read_import_passphrase` (the KDBX
    // database's own master password); the second answers the target
    // vault-pm vault's own unlock prompt inside `prepare_item_create`.
    let import_host = TestHost::new(
        paths.clone(),
        [kdbx_password.clone(), vault_passphrase.clone()],
    );
    let imported = run(["import", "kdbx", source.to_str().unwrap()], &import_host);
    assert_eq!(imported.exit_code(), ExitCode::Success, "{imported:?}");
    assert_eq!(
        imported.stdout(),
        "Import complete: created=1 skipped=0 failed=0\n"
    );
    assert!(!imported.stdout().contains("kdbx-super-secret-pw"));
    assert!(!imported.stdout().contains("Imported From KeePass"));
    assert!(!imported.stdout().contains("correct horse battery staple"));

    let list_host = TestHost::new(paths, [vault_passphrase]);
    let listed = run(["item", "list"], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert!(listed.stdout().contains("Imported From KeePass"));
    assert!(listed.stdout().contains(LOGIN_V1));
    assert!(!listed.stdout().contains("kdbx-super-secret-pw"));
}

/// A wrong KDBX master password is refused with the invalid exit
/// class, before the target vault-pm vault is ever opened (VLT-PM49
/// §8.3/§8.8/§10 gate 11): a `TestHost` with only one scripted secret
/// (the wrong password) would panic on a second, unexpected
/// authentication prompt, so success here proves the target vault was
/// never authenticated.
#[test]
fn import_kdbx_wrong_password_is_rejected_before_any_vault_access() {
    let root = TestRoot::new();
    let paths = root.paths();
    let vault_passphrase = b"kdbx wrong password vault passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [vault_passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let fixture = build_single_login_fixture(
        b"correct horse battery staple",
        "Title",
        "user",
        "pw",
    );
    let source = root.0.join("vault.kdbx");
    fs::write(&source, &fixture).unwrap();

    let host = TestHost::new(paths, [b"not the right password".to_vec()]);
    let result = run(["import", "kdbx", source.to_str().unwrap()], &host);
    assert_eq!(result.exit_code(), ExitCode::InvalidInput, "{result:?}");
    assert!(result.stdout().is_empty());
}

/// A structurally malformed (not even a KDBX file) source is refused
/// the identical way a wrong password is (VLT-PM49 §8.3: the two are
/// indistinguishable by construction), before any vault access.
#[test]
fn import_kdbx_rejects_a_malformed_source_before_any_vault_access() {
    let root = TestRoot::new();
    let paths = root.paths();
    let vault_passphrase = b"kdbx malformed source vault passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [vault_passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let source = root.0.join("not-a-kdbx-file.kdbx");
    fs::write(&source, b"this is not a KDBX container at all").unwrap();

    let host = TestHost::new(paths, [b"any password".to_vec()]);
    let result = run(["import", "kdbx", source.to_str().unwrap()], &host);
    assert_eq!(result.exit_code(), ExitCode::InvalidInput, "{result:?}");
    assert!(result.stdout().is_empty());
}

#[test]
fn import_kdbx_grammar_accepts_exactly_one_source() {
    assert_eq!(
        parse(["import", "kdbx", "vault.kdbx"]),
        default_invocation(Command::ImportKdbx {
            source: PathBuf::from("vault.kdbx")
        })
    );
}

// === VLT-PM49 §5.5: standalone otpauth://totp/... URI import =========

#[test]
fn import_otpauth_uri_grammar_accepts_exactly_one_source() {
    assert_eq!(
        parse(["import", "otpauth-uri", "seed.txt"]),
        default_invocation(Command::ImportOtpauthUri {
            source: PathBuf::from("seed.txt")
        })
    );
    assert_eq!(
        parse(["import", "otpauth-uri"]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["import", "otpauth-uri", "seed.txt", "extra"]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse(["import", "otpauth-uri", ""]),
        Err(CliFailure::InvalidCommand)
    );
}

/// The full URI's query parameters (issuer/algorithm/digits/period)
/// survive the whole pipeline unchanged: `vault-import-otpauth` only
/// extracts the label for the title and passes the URI through
/// untouched, and `decode_external_totp_field` /
/// `parse_otpauth_totp_uri` (VLT-PM49 §5.3, unmodified by this slice)
/// decode the rest -- proving the two layers are wired correctly
/// together, not re-proving either layer's own already-tested logic.
#[test]
fn import_otpauth_uri_creates_a_totp_item_with_every_field_and_leaks_no_secret() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"otpauth uri import passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let source = root.0.join("github-totp.txt");
    fs::write(
        &source,
        b"otpauth://totp/GitHub:alice@example.com?secret=JBSWY3DPEHPK3PXP&\
          issuer=GitHub&algorithm=SHA256&digits=8&period=60",
    )
    .unwrap();

    let import_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let imported = run(
        ["import", "otpauth-uri", source.to_str().unwrap()],
        &import_host,
    );
    assert_eq!(imported.exit_code(), ExitCode::Success, "{imported:?}");
    assert_eq!(
        imported.stdout(),
        "Import complete: created=1 skipped=0 failed=0\n"
    );
    assert!(!imported.stdout().contains("JBSWY3DPEHPK3PXP"));
    assert!(!imported.stdout().contains("GitHub"));

    let list_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let listed = run(["item", "list"], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    let item = listed.stdout().split('\t').next().unwrap().to_owned();
    assert_eq!(
        listed.stdout(),
        format!("{item}\t{TOTP_SEED_V1}\t\"GitHub:alice@example.com\"\n")
    );

    let show_host = TestHost::new(paths, [passphrase]);
    let shown = run(["item", "show", &item], &show_host);
    assert_eq!(shown.exit_code(), ExitCode::Success, "{shown:?}");
    for field in [
        "Label: \"GitHub:alice@example.com\"",
        "Issuer: \"GitHub\"",
        "Algorithm: SHA256",
        "Digits: 8",
        "Period: 60",
        "Secret: <redacted>",
    ] {
        assert!(shown.stdout().contains(field), "{}", shown.stdout());
    }
    assert!(!shown.stdout().contains("JBSWY3DPEHPK3PXP"));
}

/// Absent `issuer`/`algorithm`/`digits`/`period` fall back to VLT-PM29's
/// existing defaults (`none`/SHA1/6/30) -- the same defaults a Bitwarden
/// or CSV `otpauth://` field already gets (VLT-PM49 §5.3), proven here
/// rather than assumed for the new command surface.
#[test]
fn import_otpauth_uri_applies_default_algorithm_digits_period_when_absent() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"otpauth uri defaults passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let source = root.0.join("minimal-totp.txt");
    fs::write(
        &source,
        b"otpauth://totp/Example:bob?secret=JBSWY3DPEHPK3PXP",
    )
    .unwrap();

    let import_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let imported = run(
        ["import", "otpauth-uri", source.to_str().unwrap()],
        &import_host,
    );
    assert_eq!(imported.exit_code(), ExitCode::Success, "{imported:?}");
    assert_eq!(
        imported.stdout(),
        "Import complete: created=1 skipped=0 failed=0\n"
    );

    let list_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let listed = run(["item", "list"], &list_host);
    let item = listed.stdout().split('\t').next().unwrap().to_owned();

    let show_host = TestHost::new(paths, [passphrase]);
    let shown = run(["item", "show", &item], &show_host);
    assert_eq!(shown.exit_code(), ExitCode::Success, "{shown:?}");
    for field in [
        "Label: \"Example:bob\"",
        "Issuer: none",
        "Algorithm: SHA1",
        "Digits: 6",
        "Period: 30",
    ] {
        assert!(shown.stdout().contains(field), "{}", shown.stdout());
    }
}

/// A `hotp://` URI, or any other malformed source, is refused before
/// any vault is opened (mirroring `import_bitwarden_with_only_
/// unsupported_items_opens_no_vault`'s proof for the sibling formats):
/// a `TestHost` with an empty secrets queue would panic on an
/// unexpected authentication prompt, so success here proves none was
/// attempted.
#[test]
fn import_otpauth_uri_rejects_a_malformed_source_without_opening_a_vault() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"otpauth uri malformed passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    for (name, contents) in [
        (
            "hotp.txt",
            &b"otpauth://hotp/Example:bob?secret=JBSWY3DPEHPK3PXP&counter=0"[..],
        ),
        ("not-a-uri.txt", &b"just some plain text"[..]),
        ("empty.txt", &b""[..]),
    ] {
        let source = root.0.join(name);
        fs::write(&source, contents).unwrap();
        let host = TestHost::new(paths.clone(), []);
        let result = run(["import", "otpauth-uri", source.to_str().unwrap()], &host);
        assert_eq!(
            result.exit_code(),
            ExitCode::InvalidInput,
            "{name}: {result:?}"
        );
        assert!(result.stdout().is_empty(), "{name}");
    }
}

/// otpauth QR-image decoding always fails closed with the
/// `unsupported` exit class, before `source` is ever opened (VLT-PM49
/// §11, explicitly deferred): a nonexistent path must fail the *same*
/// way a real one would, proving no filesystem access was attempted --
/// the identical proof `import_kdbx_always_fails_closed_without_
/// opening_source` gives for KDBX (§8).
#[test]
fn import_otpauth_qr_always_fails_closed_without_opening_source() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"otpauth qr unsupported passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let absent_source = root.0.join("does-not-exist.png");
    let host = TestHost::new(paths, []);
    let result = run(
        ["import", "otpauth-qr", absent_source.to_str().unwrap()],
        &host,
    );
    assert_eq!(result.exit_code(), ExitCode::Unsupported, "{result:?}");
    assert!(result.stdout().is_empty());
}

#[test]
fn import_otpauth_qr_grammar_accepts_exactly_one_source() {
    assert_eq!(
        parse(["import", "otpauth-qr", "code.png"]),
        default_invocation(Command::ImportOtpauthQr {
            source: PathBuf::from("code.png")
        })
    );
}

#[test]
fn import_bitwarden_rejects_malformed_source_before_any_vault_access() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"malformed bitwarden passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    for (name, bytes) in [
        ("not-json.json", b"{not json".as_slice()),
        ("wrong-root.json", b"[1,2,3]".as_slice()),
        ("missing-items.json", br#"{"folders":[]}"#.as_slice()),
        ("item-not-object.json", br#"{"items":[42]}"#.as_slice()),
    ] {
        let source = root.0.join(name);
        fs::write(&source, bytes).unwrap();
        let host = TestHost::new(paths.clone(), []);
        let result = run(["import", "bitwarden", source.to_str().unwrap()], &host);
        assert_eq!(
            result.exit_code(),
            ExitCode::InvalidInput,
            "{name}: {result:?}"
        );
        assert!(result.stdout().is_empty());
    }
}

#[test]
fn import_csv_rejects_malformed_source_before_any_vault_access() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"malformed csv passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let source = root.0.join("unclosed.csv");
    fs::write(&source, "name,url\n\"unterminated,https://x.example\n").unwrap();
    let host = TestHost::new(paths, []);
    let result = run(["import", "csv", source.to_str().unwrap()], &host);
    assert_eq!(result.exit_code(), ExitCode::InvalidInput, "{result:?}");
    assert!(result.stdout().is_empty());
}

// --- Pure mapping/decoding logic (no I/O, no entropy) ---

fn portable_login(title: &str, username: &str, password: &str, url: &str) -> PortableRecord {
    PortableRecord {
        kind: PortableRecordKind::Login,
        title: title.to_owned(),
        username: Some(username.to_owned()),
        password: Some(Zeroizing::new(password.to_owned())),
        url: Some(url.to_owned()),
        notes: None,
        totp_seed: None,
        tags: Vec::new(),
        custom_fields: BTreeMap::new(),
    }
}

#[test]
fn mapping_login_produces_one_outcome_without_totp() {
    let record = portable_login("Site", "user", "pw", "https://x.example");
    let outcomes = map_portable_record(&record).expect("login must be mapped");
    assert_eq!(outcomes.len(), 1);
    let (content_type, item) = outcomes[0].as_ref().unwrap();
    assert_eq!(*content_type, LOGIN_V1);
    match item {
        AnyRecord::Login(login) => {
            assert_eq!(login.title, "Site");
            assert_eq!(login.username, "user");
            assert_eq!(login.password, "pw");
            assert_eq!(login.urls, vec!["https://x.example".to_string()]);
        }
        _ => panic!("expected a Login record"),
    }
}

#[test]
fn mapping_login_with_totp_produces_two_outcomes() {
    let mut record = portable_login("Site", "user", "pw", "https://x.example");
    record.totp_seed = Some(Zeroizing::new("JBSWY3DPEHPK3PXP".to_owned()));
    let outcomes = map_portable_record(&record).expect("login must be mapped");
    assert_eq!(outcomes.len(), 2);
    assert!(outcomes[1].is_ok());
    let (content_type, item) = outcomes[1].as_ref().unwrap();
    assert_eq!(*content_type, TOTP_SEED_V1);
    assert!(matches!(item, AnyRecord::TotpSeed(_)));
}

#[test]
fn mapping_login_with_malformed_totp_field_fails_only_the_totp_outcome() {
    let mut record = portable_login("Site", "user", "pw", "https://x.example");
    record.totp_seed = Some(Zeroizing::new("not valid base32!!".to_owned()));
    let outcomes = map_portable_record(&record).expect("login must be mapped");
    assert_eq!(outcomes.len(), 2);
    assert!(outcomes[0].is_ok(), "the login half must still succeed");
    assert!(outcomes[1].is_err(), "the malformed totp half must fail");
}

#[test]
fn mapping_secure_note_and_unsupported_kinds() {
    let note = PortableRecord {
        kind: PortableRecordKind::SecureNote,
        title: "Note".to_owned(),
        username: None,
        password: None,
        url: None,
        notes: Some("body".to_owned()),
        totp_seed: None,
        tags: Vec::new(),
        custom_fields: BTreeMap::new(),
    };
    let outcomes = map_portable_record(&note).expect("secure note must be mapped");
    assert_eq!(outcomes.len(), 1);
    assert!(matches!(
        outcomes[0].as_ref().unwrap().1,
        AnyRecord::SecureNote(_)
    ));

    let ssh = PortableRecord {
        kind: PortableRecordKind::SshKey,
        title: "key".to_owned(),
        username: None,
        password: None,
        url: None,
        notes: None,
        totp_seed: None,
        tags: Vec::new(),
        custom_fields: BTreeMap::new(),
    };
    assert!(map_portable_record(&ssh).is_none());

    let custom = PortableRecord {
        kind: PortableRecordKind::Custom("bitwarden-type-4".to_owned()),
        title: "x".to_owned(),
        username: None,
        password: None,
        url: None,
        notes: None,
        totp_seed: None,
        tags: Vec::new(),
        custom_fields: BTreeMap::new(),
    };
    assert!(map_portable_record(&custom).is_none());
}

fn card_fields(omit: Option<&str>) -> BTreeMap<String, Zeroizing<String>> {
    let mut fields = BTreeMap::new();
    for (key, value) in [
        ("holder", "Ada"),
        ("number", "41111111"),
        ("expiry_month", "12"),
        ("expiry_year", "2030"),
        ("cvv", "123"),
    ] {
        if Some(key) == omit {
            continue;
        }
        fields.insert(key.to_owned(), Zeroizing::new(value.to_owned()));
    }
    fields
}

fn card_record(custom_fields: BTreeMap<String, Zeroizing<String>>) -> PortableRecord {
    PortableRecord {
        kind: PortableRecordKind::Card,
        title: "Amex".to_owned(),
        username: None,
        password: None,
        url: None,
        notes: None,
        totp_seed: None,
        tags: Vec::new(),
        custom_fields,
    }
}

#[test]
fn mapping_card_requires_every_field_present_and_valid() {
    let complete = card_record(card_fields(None));
    let outcomes = map_portable_record(&complete).expect("card must be mapped");
    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].is_ok());

    let incomplete = card_record(card_fields(Some("cvv")));
    let outcomes = map_portable_record(&incomplete).expect("card must still be mapped");
    assert!(outcomes[0].is_err(), "a missing required field must fail");
}

#[test]
fn decode_external_totp_field_accepts_padded_lowercase_base32() {
    let totp = decode_external_totp_field("Label", "jbswy3dpehpk3pxp===")
        .expect("padded lowercase base32 must decode");
    assert_eq!(totp.algorithm, "SHA1");
    assert_eq!(totp.digits, 6);
    assert_eq!(totp.period, 30);
    assert!(!totp.secret.is_empty());
}

#[test]
fn decode_external_totp_field_accepts_otpauth_uri_with_all_parameters() {
    let uri = "otpauth://totp/GitHub:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub&\
                algorithm=SHA256&digits=8&period=60";
    let totp = decode_external_totp_field("Label", uri).expect("otpauth URI must decode");
    assert_eq!(totp.issuer.as_deref(), Some("GitHub"));
    assert_eq!(totp.algorithm, "SHA256");
    assert_eq!(totp.digits, 8);
    assert_eq!(totp.period, 60);
}

#[test]
fn decode_external_totp_field_rejects_hotp_and_missing_secret() {
    assert!(decode_external_totp_field("L", "otpauth://hotp/x?secret=JBSWY3DP").is_err());
    assert!(decode_external_totp_field("L", "otpauth://totp/x?issuer=Y").is_err());
    assert!(decode_external_totp_field("L", "").is_err());
    assert!(decode_external_totp_field("L", "not-base32-or-a-uri!!").is_err());
}

/// A multi-byte UTF-8 character straddling the fixed byte offset this
/// prefix check compares against must be refused, not panic. Direct
/// `&s[..10]` indexing panics when the boundary falls inside a
/// character; a crafted TOTP field in an imported file is exactly the
/// untrusted input that can put one there (VLT-PM00 §7.1 adversary 6).
#[test]
fn decode_external_totp_field_does_not_panic_on_a_boundary_splitting_character() {
    // "123456789" is 9 ASCII bytes; "é" is 2 bytes starting at byte 9,
    // so byte offset 10 lands on its second byte -- not a boundary.
    assert!(decode_external_totp_field("L", "123456789\u{e9}").is_err());
    // Same shape, deliberately resembling the otpauth prefix so the
    // check is actually exercised rather than short-circuited.
    assert!(decode_external_totp_field("L", "otpauth:/\u{e9}").is_err());
}

/// Same class of bug, one level deeper: `parse_otpauth_totp_uri`'s own
/// fixed-prefix check must not panic either, once a caller has passed
/// the first ten bytes.
#[test]
fn parse_otpauth_totp_uri_does_not_panic_on_a_boundary_splitting_character() {
    // "otpauth://" (10 ASCII bytes) + "abcd" (4 ASCII bytes, total 14)
    // + "é" (2 bytes starting at byte 14) puts byte offset 15 --
    // `"otpauth://totp/".len()` -- on the character's second byte.
    assert!(parse_otpauth_totp_uri("L", "otpauth://abcd\u{e9}").is_err());
}

#[test]
fn percent_decode_handles_plus_as_space_and_hex_escapes() {
    assert_eq!(percent_decode("a+b%20c").unwrap(), "a b c");
    assert_eq!(percent_decode("plain").unwrap(), "plain");
    assert!(percent_decode("bad%2").is_err());
    assert!(percent_decode("bad%zz").is_err());
}

#[test]
fn portable_import_logs_failure_then_restores_audit_first_target_independently() {
    let source_root = TestRoot::new();
    let source_paths = source_root.paths();
    let source_passphrase = b"portable source vault passphrase".to_vec();
    let export_passphrase = b"portable artifact passphrase".to_vec();
    let init_source = TestHost::new(source_paths.clone(), [source_passphrase.clone()]);
    assert_eq!(run(["init"], &init_source).exit_code(), ExitCode::Success);
    let add_source = TestHost::with_texts(
        source_paths.clone(),
        [
            source_passphrase.clone(),
            b"restored secure note body".to_vec(),
        ],
        ["Restored secure note".to_owned()],
    );
    assert_eq!(
        run(["item", "add", "secure-note"], &add_source).exit_code(),
        ExitCode::Success
    );
    activate_test_audit_epoch(&source_paths, source_passphrase.clone());
    let artifact_path = source_root.0.join("restore-source.vpm");
    let export_host = TestHost::new(
        source_paths.clone(),
        [source_passphrase.clone(), export_passphrase.clone()],
    );
    assert_eq!(
        run(
            [
                "export",
                artifact_path.to_str().expect("UTF-8 test artifact path"),
            ],
            &export_host,
        )
        .exit_code(),
        ExitCode::Success
    );

    let target_root = TestRoot::new();
    let target_paths = target_root.paths();
    let target_passphrase = b"independent target passphrase".to_vec();
    let init_target =
        TestHost::with_entropy_seed(target_paths.clone(), [target_passphrase.clone()], 23);
    assert_eq!(run(["init"], &init_target).exit_code(), ExitCode::Success);

    let mismatched_target_host = TestHost::with_entropy_seed(
        target_paths.clone(),
        [target_passphrase.clone(), export_passphrase.clone()],
        33,
    );
    let mismatched_target = run(
        [
            "restore",
            "verify",
            artifact_path.to_str().expect("UTF-8 test artifact path"),
        ],
        &mismatched_target_host,
    );
    assert_eq!(
        mismatched_target.exit_code(),
        ExitCode::Integrity,
        "{mismatched_target:?}"
    );
    assert!(mismatched_target.stdout().is_empty());

    let wrong_host = TestHost::new(
        target_paths.clone(),
        [
            target_passphrase.clone(),
            b"wrong artifact passphrase".to_vec(),
        ],
    );
    let wrong = run(
        [
            "import",
            "portable",
            artifact_path.to_str().expect("UTF-8 test artifact path"),
        ],
        &wrong_host,
    );
    assert_eq!(wrong.exit_code(), ExitCode::Locked, "{wrong:?}");
    assert!(wrong.stdout().is_empty());

    let import_host = TestHost::with_entropy_seed(
        target_paths.clone(),
        [target_passphrase.clone(), export_passphrase.clone()],
        41,
    );
    let imported = run(
        [
            "import",
            "portable",
            artifact_path.to_str().expect("UTF-8 test artifact path"),
        ],
        &import_host,
    );
    assert_eq!(imported.exit_code(), ExitCode::Success, "{imported:?}");
    assert_eq!(
        imported.stdout(),
        "Portable import complete: items=1 candidates=1.\n"
    );

    let wrong_verify_host = TestHost::with_entropy_seed(
        target_paths.clone(),
        [
            target_passphrase.clone(),
            b"wrong verification passphrase".to_vec(),
        ],
        51,
    );
    let wrong_verify = run(
        [
            "restore",
            "verify",
            artifact_path.to_str().expect("UTF-8 test artifact path"),
        ],
        &wrong_verify_host,
    );
    assert_eq!(
        wrong_verify.exit_code(),
        ExitCode::Locked,
        "{wrong_verify:?}"
    );
    assert!(wrong_verify.stdout().is_empty());

    let verify_host = TestHost::with_entropy_seed(
        target_paths.clone(),
        [target_passphrase.clone(), export_passphrase.clone()],
        61,
    );
    let verified = run(
        [
            "restore",
            "verify",
            artifact_path.to_str().expect("UTF-8 test artifact path"),
        ],
        &verify_host,
    );
    assert_eq!(verified.exit_code(), ExitCode::Success, "{verified:?}");
    assert_eq!(
        verified.stdout(),
        "Portable restore verified: items=1 candidates=1 conflicts=0.\n"
    );

    let list_host = TestHost::new(target_paths.clone(), [target_passphrase.clone()]);
    let listed = run(["item", "list"], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert!(listed
        .stdout()
        .contains("vault/note/v1\t\"Restored secure note\""));
    assert!(!listed.stdout().contains("restored secure note body"));

    let audit_host = TestHost::with_entropy_seed(target_paths, [target_passphrase], 71);
    let audit = run(["audit", "list"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert!(audit
        .stdout()
        .contains("action=portable_import\toutcome=failed"));
    assert!(audit
        .stdout()
        .contains("action=portable_import\toutcome=succeeded"));
    assert!(audit
        .stdout()
        .contains("action=portable_restore_verify\toutcome=failed"));
    assert!(audit
        .stdout()
        .contains("action=portable_restore_verify\toutcome=succeeded"));
    assert!(!audit.stdout().contains("restore-source.vpm"));
    assert!(!audit.stdout().contains("portable artifact passphrase"));
    assert!(!audit.stdout().contains("wrong verification passphrase"));

    let source_list = TestHost::new(source_paths, [source_passphrase]);
    let source_items = run(["item", "list"], &source_list);
    assert_eq!(
        source_items.exit_code(),
        ExitCode::Success,
        "{source_items:?}"
    );
    assert!(source_items.stdout().contains("Restored secure note"));
}

#[test]
fn portable_restore_composes_import_and_independent_verification_on_named_target() {
    let root = TestRoot::new();
    let paths = root.paths();
    let source_passphrase = b"composed restore source passphrase".to_vec();
    let target_passphrase = b"composed restore target passphrase".to_vec();
    let artifact_passphrase = b"composed restore artifact passphrase".to_vec();
    let init_source = TestHost::new(paths.clone(), [source_passphrase.clone()]);
    assert_eq!(run(["init"], &init_source).exit_code(), ExitCode::Success);
    let add_source = TestHost::with_texts(
        paths.clone(),
        [
            source_passphrase.clone(),
            b"composed restore note body".to_vec(),
        ],
        ["Composed restore note".to_owned()],
    );
    assert_eq!(
        run(["item", "add", "secure-note"], &add_source).exit_code(),
        ExitCode::Success
    );
    let artifact_path = root.0.join("composed-restore.vpm");
    let export_host = TestHost::new(
        paths.clone(),
        [source_passphrase.clone(), artifact_passphrase.clone()],
    );
    assert_eq!(
        run(
            [
                "export",
                artifact_path.to_str().expect("UTF-8 test artifact path"),
            ],
            &export_host,
        )
        .exit_code(),
        ExitCode::Success
    );
    let exact_artifact = fs::read(&artifact_path).unwrap();

    let create_target =
        TestHost::with_entropy_seed(paths.clone(), [target_passphrase.clone()], 79);
    let created = run(["vault", "create", "restore"], &create_target);
    assert_eq!(created.exit_code(), ExitCode::Success, "{created:?}");

    let selected_default = TestHost::new(
        paths.clone(),
        [
            source_passphrase.clone(),
            artifact_passphrase.clone(),
            source_passphrase.clone(),
        ],
    );
    let rejected = run(
        [
            "--vault",
            "personal",
            "restore",
            artifact_path.to_str().expect("UTF-8 test artifact path"),
        ],
        &selected_default,
    );
    assert_eq!(rejected.exit_code(), ExitCode::InvalidInput, "{rejected:?}");

    let unused_secret = b"must remain unused".to_vec();
    let restore_host = TestHost::with_entropy_seed(
        paths.clone(),
        [
            target_passphrase.clone(),
            artifact_passphrase.clone(),
            target_passphrase.clone(),
            unused_secret.clone(),
        ],
        83,
    );
    let restored = run(
        [
            "--vault",
            "restore",
            "restore",
            artifact_path.to_str().expect("UTF-8 test artifact path"),
        ],
        &restore_host,
    );
    assert_eq!(restored.exit_code(), ExitCode::Success, "{restored:?}");
    assert_eq!(
        restored.stdout(),
        "Portable restore completed and verified: items=1 candidates=1 conflicts=0.\n"
    );
    assert_eq!(&*restore_host.secret().unwrap(), unused_secret.as_slice());
    assert_eq!(fs::read(&artifact_path).unwrap(), exact_artifact);

    let target_list = TestHost::new(paths.clone(), [target_passphrase.clone()]);
    let listed = run(["--vault", "restore", "item", "list"], &target_list);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert!(listed.stdout().contains("Composed restore note"));
    assert!(!listed.stdout().contains("composed restore note body"));

    let target_audit = TestHost::with_entropy_seed(paths.clone(), [target_passphrase], 89);
    let audit = run(["--vault", "restore", "audit", "list"], &target_audit);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert!(audit
        .stdout()
        .contains("action=portable_import\toutcome=succeeded"));
    assert!(audit
        .stdout()
        .contains("action=portable_restore_verify\toutcome=succeeded"));
    assert!(!audit.stdout().contains("composed-restore.vpm"));
    assert!(!audit
        .stdout()
        .contains("composed restore artifact passphrase"));
    assert!(!audit
        .stdout()
        .contains("composed restore target passphrase"));

    let source_list = TestHost::new(paths, [source_passphrase]);
    let source_items = run(["item", "list"], &source_list);
    assert_eq!(
        source_items.exit_code(),
        ExitCode::Success,
        "{source_items:?}"
    );
    assert!(source_items.stdout().contains("Composed restore note"));
}

#[test]
fn portable_restore_interruption_after_import_uses_standalone_verification_retry() {
    let root = TestRoot::new();
    let paths = root.paths();
    let source_passphrase = b"retry source passphrase".to_vec();
    let target_passphrase = b"retry target passphrase".to_vec();
    let artifact_passphrase = b"retry artifact passphrase".to_vec();
    let init_source = TestHost::new(paths.clone(), [source_passphrase.clone()]);
    assert_eq!(run(["init"], &init_source).exit_code(), ExitCode::Success);
    let add_source = TestHost::with_texts(
        paths.clone(),
        [source_passphrase.clone(), b"retry note body".to_vec()],
        ["Retry note".to_owned()],
    );
    assert_eq!(
        run(["item", "add", "secure-note"], &add_source).exit_code(),
        ExitCode::Success
    );
    let artifact_path = root.0.join("retry-restore.vpm");
    let export_host = TestHost::new(
        paths.clone(),
        [source_passphrase, artifact_passphrase.clone()],
    );
    assert_eq!(
        run(
            [
                "export",
                artifact_path.to_str().expect("UTF-8 test artifact path"),
            ],
            &export_host,
        )
        .exit_code(),
        ExitCode::Success
    );
    let create_target =
        TestHost::with_entropy_seed(paths.clone(), [target_passphrase.clone()], 97);
    assert_eq!(
        run(["vault", "create", "retry"], &create_target).exit_code(),
        ExitCode::Success
    );

    let interrupted_host = TestHost::with_entropy_seed(
        paths.clone(),
        [
            target_passphrase.clone(),
            artifact_passphrase.clone(),
            b"wrong second unlock".to_vec(),
        ],
        101,
    );
    let interrupted = run(
        [
            "--vault",
            "retry",
            "restore",
            artifact_path.to_str().expect("UTF-8 test artifact path"),
        ],
        &interrupted_host,
    );
    assert_eq!(interrupted.exit_code(), ExitCode::Locked, "{interrupted:?}");
    assert!(interrupted.stdout().is_empty());

    let repeated_import = TestHost::with_entropy_seed(
        paths.clone(),
        [target_passphrase.clone(), artifact_passphrase.clone()],
        103,
    );
    let repeated = run(
        [
            "--vault",
            "retry",
            "import",
            "portable",
            artifact_path.to_str().expect("UTF-8 test artifact path"),
        ],
        &repeated_import,
    );
    assert_eq!(repeated.exit_code(), ExitCode::InvalidInput, "{repeated:?}");
    assert!(repeated.stdout().is_empty());

    let retry_host = TestHost::with_entropy_seed(
        paths.clone(),
        [target_passphrase.clone(), artifact_passphrase],
        107,
    );
    let verified = run(
        [
            "--vault",
            "retry",
            "restore",
            "verify",
            artifact_path.to_str().expect("UTF-8 test artifact path"),
        ],
        &retry_host,
    );
    assert_eq!(verified.exit_code(), ExitCode::Success, "{verified:?}");
    assert_eq!(
        verified.stdout(),
        "Portable restore verified: items=1 candidates=1 conflicts=0.\n"
    );

    let audit_host = TestHost::with_entropy_seed(paths, [target_passphrase], 109);
    let audit = run(["--vault", "retry", "audit", "list"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert_eq!(
        audit
            .stdout()
            .matches("action=portable_import\toutcome=succeeded")
            .count(),
        1
    );
    assert!(audit
        .stdout()
        .contains("action=portable_import\toutcome=failed"));
    assert!(audit
        .stdout()
        .contains("action=portable_restore_verify\toutcome=succeeded"));
}

#[test]
fn active_epoch_delete_keeps_revision_capability_inside_one_mutation() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"audited delete passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    let add_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.clone(), b"delete secret".to_vec(), Vec::new()],
        [
            "Delete me".to_owned(),
            "user@example.test".to_owned(),
            "0".to_owned(),
        ],
    );
    assert_eq!(
        run(["item", "add", "login"], &add_host).exit_code(),
        ExitCode::Success
    );
    let item_id =
        ItemId::new([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]).to_user_string();
    activate_test_audit_epoch(&paths, passphrase.clone());

    let delete_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let deleted = run(["item", "delete", item_id.as_str()], &delete_host);
    assert_eq!(deleted.exit_code(), ExitCode::Success, "{deleted:?}");
    assert_eq!(deleted.stdout(), format!("Item deleted: {item_id}\n"));

    let repeated_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let repeated = run(["item", "delete", item_id.as_str()], &repeated_host);
    assert_eq!(repeated.exit_code(), ExitCode::NotFound, "{repeated:?}");
    assert_eq!(repeated.stderr(), "vault-pm: not found\n");

    let audit_host = TestHost::new(paths, [passphrase]);
    let audit = run(["audit", "verify"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert!(audit.stdout().contains("commits=4"), "{audit:?}");
    assert!(audit.stdout().contains("audit_events=4"), "{audit:?}");
}

#[test]
fn active_epoch_restore_binds_item_and_revision_inside_one_mutation() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"audited restore passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    let add_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.clone(), b"restore secret".to_vec(), Vec::new()],
        [
            "Restore me".to_owned(),
            "user@example.test".to_owned(),
            "0".to_owned(),
        ],
    );
    assert_eq!(
        run(["item", "add", "login"], &add_host).exit_code(),
        ExitCode::Success
    );
    let item_id =
        ItemId::new([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]).to_user_string();
    let history_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let history = run(["history", "list", item_id.as_str()], &history_host);
    assert_eq!(history.exit_code(), ExitCode::Success, "{history:?}");
    let original_revision = history
        .stdout()
        .lines()
        .next()
        .unwrap()
        .split('\t')
        .next()
        .unwrap()
        .to_owned();
    let delete_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(
        run(["item", "delete", item_id.as_str()], &delete_host).exit_code(),
        ExitCode::Success
    );
    let deleted_history_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let deleted_history = run(["history", "list", item_id.as_str()], &deleted_history_host);
    assert_eq!(deleted_history.exit_code(), ExitCode::Success);
    let tombstone_revision = deleted_history
        .stdout()
        .lines()
        .next()
        .unwrap()
        .split('\t')
        .next()
        .unwrap()
        .to_owned();
    activate_test_audit_epoch(&paths, passphrase.clone());

    let tombstone_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let tombstone = run(
        [
            "history",
            "restore",
            item_id.as_str(),
            tombstone_revision.as_str(),
        ],
        &tombstone_host,
    );
    assert_eq!(
        tombstone.exit_code(),
        ExitCode::InvalidInput,
        "{tombstone:?}"
    );

    let restore_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let restored = run(
        [
            "history",
            "restore",
            item_id.as_str(),
            original_revision.as_str(),
        ],
        &restore_host,
    );
    assert_eq!(restored.exit_code(), ExitCode::Success, "{restored:?}");
    assert_eq!(restored.stdout(), format!("Item restored: {item_id}\n"));

    let audit_host = TestHost::new(paths, [passphrase]);
    let audit = run(["audit", "verify"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert!(audit.stdout().contains("commits=7"), "{audit:?}");
    assert!(audit.stdout().contains("audit_events=7"), "{audit:?}");
}

#[test]
fn active_epoch_edit_records_prompt_failure_before_success() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"audited edit passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    let add_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.clone(), b"original secret".to_vec(), Vec::new()],
        [
            "Edit me".to_owned(),
            "original@example.test".to_owned(),
            "0".to_owned(),
        ],
    );
    assert_eq!(
        run(["item", "add", "login"], &add_host).exit_code(),
        ExitCode::Success
    );
    let item_id =
        ItemId::new([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]).to_user_string();
    activate_test_audit_epoch(&paths, passphrase.clone());

    let failed_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let failed = run(["item", "edit", item_id.as_str()], &failed_host);
    assert_eq!(failed.exit_code(), ExitCode::Provider, "{failed:?}");
    assert!(failed.stdout().is_empty());

    let invalid_count_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.clone(), b"uncommitted replacement".to_vec()],
        [
            "Invalid edit".to_owned(),
            "invalid-edit@example.test".to_owned(),
            "17".to_owned(),
        ],
    );
    let invalid_count = run(["item", "edit", item_id.as_str()], &invalid_count_host);
    assert_eq!(
        invalid_count.exit_code(),
        ExitCode::InvalidInput,
        "{invalid_count:?}"
    );
    assert!(invalid_count.stdout().is_empty());

    let replacement = b"replacement secret".to_vec();
    let edit_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.clone(), replacement, Vec::new()],
        [
            "Edited".to_owned(),
            "edited@example.test".to_owned(),
            "0".to_owned(),
        ],
    );
    let edited = run(["item", "edit", item_id.as_str()], &edit_host);
    assert_eq!(edited.exit_code(), ExitCode::Success, "{edited:?}");
    assert_eq!(edited.stdout(), format!("Item updated: {item_id}\n"));
    assert!(!edited.stdout().contains("replacement secret"));

    let audit_host = TestHost::new(paths, [passphrase]);
    let audit = run(["audit", "verify"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert!(audit.stdout().contains("commits=5"), "{audit:?}");
    assert!(audit.stdout().contains("audit_events=5"), "{audit:?}");
    assert!(!audit.stdout().contains("uncommitted replacement"));
}

#[test]
fn login_url_count_accepts_only_canonical_values_within_the_bound() {
    for value in ["0", "1", "9", "10", "16"] {
        assert_eq!(parse_login_url_count(value), Ok(value.parse().unwrap()));
    }
    for value in ["", "00", "01", "+1", "-1", " 1", "1 ", "17", "999"] {
        assert_eq!(
            parse_login_url_count(value),
            Err(CliFailure::InvalidCommand),
            "unexpected URL count result for {value:?}"
        );
    }
}

#[test]
fn login_add_list_and_show_survive_restart_without_rendering_password() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"correct horse battery staple".to_vec();
    let password = b"item password must stay secret".to_vec();
    let notes = b"private recovery details stay secret".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let add_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.clone(), password.clone(), notes.clone()],
        [
            "Example account".to_string(),
            "ada@example.test".to_string(),
            "2".to_string(),
            "https://example.test".to_string(),
            "https://accounts.example.test/login".to_string(),
        ],
    );
    let added = run(["item", "add", "login"], &add_host);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    let expected_id =
        ItemId::new([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]).to_user_string();
    assert_eq!(added.stdout(), format!("Item added: {expected_id}\n"));
    assert!(!added.stdout().contains("item password"));

    let list_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let listed = run(["item", "list"], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert_eq!(
        listed.stdout(),
        format!("{expected_id}\t{LOGIN_V1}\t\"Example account\"\n")
    );
    assert!(!listed.stdout().contains("item password"));

    let show_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let shown = run(["item", "show", expected_id.as_str()], &show_host);
    assert_eq!(shown.exit_code(), ExitCode::Success, "{shown:?}");
    assert_eq!(
        shown.stdout(),
        format!(
            "Item: {expected_id}\nType: {LOGIN_V1}\nTitle: \"Example account\"\nUsername: \"ada@example.test\"\nURL: \"https://example.test\"\nURL: \"https://accounts.example.test/login\"\nPassword: <redacted>\nNotes: present\nFavorite: no\nUpdated: 1700000000000\n"
        )
    );
    assert!(!shown
        .stdout()
        .contains(core::str::from_utf8(&password).unwrap()));
    assert!(!shown
        .stdout()
        .contains(core::str::from_utf8(&notes).unwrap()));

    let updated_password = b"replacement password stays secret".to_vec();
    let edit_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.clone(), updated_password.clone(), Vec::new()],
        [
            "Updated account".to_string(),
            "grace@example.test".to_string(),
            "0".to_string(),
        ],
    );
    let edited = run(["item", "edit", expected_id.as_str()], &edit_host);
    assert_eq!(edited.exit_code(), ExitCode::Success, "{edited:?}");
    assert_eq!(edited.stdout(), format!("Item updated: {expected_id}\n"));
    assert!(!edited.stdout().contains("replacement password"));

    let updated_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let updated = run(["item", "show", expected_id.as_str()], &updated_host);
    assert_eq!(updated.exit_code(), ExitCode::Success, "{updated:?}");
    assert_eq!(
        updated.stdout(),
        format!(
            "Item: {expected_id}\nType: {LOGIN_V1}\nTitle: \"Updated account\"\nUsername: \"grace@example.test\"\nURL: none\nPassword: <redacted>\nNotes: absent\nFavorite: no\nUpdated: 1700000000000\n"
        )
    );
    assert!(!updated
        .stdout()
        .contains(core::str::from_utf8(&updated_password).unwrap()));

    let history_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let history = run(["history", "list", expected_id.as_str()], &history_host);
    assert_eq!(history.exit_code(), ExitCode::Success, "{history:?}");
    let lines = history.stdout().lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("\tlive\tparents=1\tupdated=1700000000000\t"));
    assert!(lines[0].ends_with("vault/login/v1\t\"Updated account\""));
    assert!(lines[1].contains("\tlive\tparents=0\tupdated=1700000000000\t"));
    assert!(lines[1].ends_with("vault/login/v1\t\"Example account\""));
    let original_revision = lines[1].split('\t').next().unwrap().to_owned();
    for line in lines {
        let revision = line.split('\t').next().unwrap();
        assert!(RevisionId::from_user_string(revision).is_ok());
    }
    for secret in [&password, &updated_password, &notes] {
        assert!(!history
            .stdout()
            .contains(core::str::from_utf8(secret).unwrap()));
    }

    let delete_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let deleted = run(["item", "delete", expected_id.as_str()], &delete_host);
    assert_eq!(deleted.exit_code(), ExitCode::Success, "{deleted:?}");
    assert_eq!(deleted.stdout(), format!("Item deleted: {expected_id}\n"));

    let deleted_show_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let deleted_show = run(["item", "show", expected_id.as_str()], &deleted_show_host);
    assert_eq!(deleted_show.exit_code(), ExitCode::NotFound);

    let repeated_delete_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let repeated_delete = run(
        ["item", "delete", expected_id.as_str()],
        &repeated_delete_host,
    );
    assert_eq!(repeated_delete.exit_code(), ExitCode::NotFound);
    assert!(repeated_delete.stdout().is_empty());

    let deleted_history_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let deleted_history = run(
        ["history", "list", expected_id.as_str()],
        &deleted_history_host,
    );
    assert_eq!(deleted_history.exit_code(), ExitCode::Success);
    let deleted_lines = deleted_history.stdout().lines().collect::<Vec<_>>();
    assert_eq!(deleted_lines.len(), 3);
    assert!(deleted_lines[0].contains("\tdeleted\tparents=1\tdeleted="));
    let tombstone_revision = deleted_lines[0].split('\t').next().unwrap();

    let tombstone_restore_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let tombstone_restore = run(
        [
            "history",
            "restore",
            expected_id.as_str(),
            tombstone_revision,
        ],
        &tombstone_restore_host,
    );
    assert_eq!(tombstone_restore.exit_code(), ExitCode::InvalidInput);
    assert!(tombstone_restore.stdout().is_empty());

    let restore_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let restored = run(
        [
            "history",
            "restore",
            expected_id.as_str(),
            original_revision.as_str(),
        ],
        &restore_host,
    );
    assert_eq!(restored.exit_code(), ExitCode::Success, "{restored:?}");
    assert_eq!(restored.stdout(), format!("Item restored: {expected_id}\n"));

    let restored_show_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let restored_show = run(["item", "show", expected_id.as_str()], &restored_show_host);
    assert_eq!(restored_show.exit_code(), ExitCode::Success);
    assert!(restored_show
        .stdout()
        .contains("Title: \"Example account\""));
    assert!(restored_show.stdout().contains("Password: <redacted>"));
    for secret in [&password, &updated_password, &notes] {
        assert!(!restored_show
            .stdout()
            .contains(core::str::from_utf8(secret).unwrap()));
    }

    let audit_host = TestHost::new(paths, [passphrase]);
    let audit = run(["audit", "verify"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert!(audit.stdout().contains("revisions=4 items=1"));
}

#[test]
fn secure_note_create_list_show_and_audit_never_render_the_body() {
    assert_eq!(
        parse(["item", "add", "secure-note"]),
        default_invocation(Command::ItemAddSecureNote)
    );
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"secure note passphrase".to_vec();
    let body = b"recovery phrase that must remain hidden".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    activate_test_audit_epoch(&paths, passphrase.clone());

    let add_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.clone(), body.clone()],
        ["Recovery note".to_owned()],
    );
    let added = run(["item", "add", "secure-note"], &add_host);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    let item_id =
        ItemId::new([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]).to_user_string();
    assert_eq!(added.stdout(), format!("Item added: {item_id}\n"));
    assert!(!added.stdout().contains("recovery phrase"));

    let list_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let listed = run(["item", "list"], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert_eq!(
        listed.stdout(),
        format!("{item_id}\t{SECURE_NOTE_V1}\t\"Recovery note\"\n")
    );

    let show_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let shown = run(["item", "show", item_id.as_str()], &show_host);
    assert_eq!(shown.exit_code(), ExitCode::Success, "{shown:?}");
    assert_eq!(
        shown.stdout(),
        format!(
            "Item: {item_id}\nType: {SECURE_NOTE_V1}\nTitle: \"Recovery note\"\nBody: <redacted>\nFavorite: no\nUpdated: 1700000000000\n"
        )
    );
    assert!(!shown
        .stdout()
        .contains(core::str::from_utf8(&body).unwrap()));

    let audit_host = TestHost::with_entropy_seed(paths, [passphrase], 2);
    let audit = run(["audit", "list"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert!(
        audit.stdout().contains(&format!(
            "action=item_create\toutcome=succeeded\ttime=1700000000000\titem={item_id}"
        )),
        "{audit:?}"
    );
    assert!(!audit.stdout().contains("Recovery note"));
    assert!(!audit
        .stdout()
        .contains(core::str::from_utf8(&body).unwrap()));
}

#[test]
fn card_create_failures_and_success_are_audited_without_secret_rendering() {
    assert_eq!(
        parse(["item", "add", "card"]),
        default_invocation(Command::ItemAddCard)
    );
    assert_eq!(
        parse(["--vault", "work", "item", "add", "card"]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ItemAddCard,
        })
    );
    assert_eq!(parse_card_expiry_month("1"), Ok(1));
    assert_eq!(parse_card_expiry_month("12"), Ok(12));
    assert_eq!(
        parse_card_expiry_month("01"),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(parse_card_expiry_year("2030"), Ok(2030));
    assert_eq!(
        parse_card_expiry_year("0000"),
        Err(CliFailure::InvalidCommand)
    );

    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"card create passphrase".to_vec();
    let number = b"4242424242424242".to_vec();
    let cvv = b"123".to_vec();
    let postal_code = "94107";
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let unavailable_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 11);
    let unavailable = run(["item", "add", "card"], &unavailable_host);
    assert_eq!(
        unavailable.exit_code(),
        ExitCode::Provider,
        "{unavailable:?}"
    );
    assert!(unavailable.stdout().is_empty());

    let invalid_utf8_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone(), vec![0xff]],
        ["Personal Visa".to_owned(), "Ada Lovelace".to_owned()],
        19,
    );
    let invalid_utf8 = run(["item", "add", "card"], &invalid_utf8_host);
    assert_eq!(
        invalid_utf8.exit_code(),
        ExitCode::InvalidInput,
        "{invalid_utf8:?}"
    );
    assert!(invalid_utf8.stdout().is_empty());

    let invalid_attempt =
        |seed, attempted_number: &[u8], attempted_cvv: &[u8], month: &str, year: &str| {
            let host = TestHost::with_texts_and_entropy_seed(
                paths.clone(),
                [
                    passphrase.clone(),
                    attempted_number.to_vec(),
                    attempted_cvv.to_vec(),
                ],
                [
                    "Personal Visa".to_owned(),
                    "Ada Lovelace".to_owned(),
                    month.to_owned(),
                    year.to_owned(),
                    postal_code.to_owned(),
                ],
                seed,
            );
            let output = run(["item", "add", "card"], &host);
            assert_eq!(output.exit_code(), ExitCode::InvalidInput, "{output:?}");
            assert!(output.stdout().is_empty());
        };
    invalid_attempt(23, b"42", &cvv, "12", "2030");
    invalid_attempt(31, &number, b"12", "12", "2030");
    invalid_attempt(43, &number, &cvv, "01", "2030");
    invalid_attempt(47, &number, &cvv, "12", "0000");

    let add_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone(), number.clone(), cvv.clone()],
        [
            "Personal Visa".to_owned(),
            "Ada Lovelace".to_owned(),
            "12".to_owned(),
            "2030".to_owned(),
            postal_code.to_owned(),
        ],
        59,
    );
    let added = run(["item", "add", "card"], &add_host);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    let item = added
        .stdout()
        .strip_prefix("Item added: ")
        .and_then(|value| value.strip_suffix('\n'))
        .unwrap();
    assert!(ItemId::from_user_string(item).is_ok());

    let list_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let listed = run(["item", "list"], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert_eq!(
        listed.stdout(),
        format!("{item}\t{CARD_V1}\t\"Personal Visa\"\n")
    );

    let show_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let shown = run(["item", "show", item], &show_host);
    assert_eq!(shown.exit_code(), ExitCode::Success, "{shown:?}");
    assert_eq!(
        shown.stdout(),
        format!(
            "Item: {item}\nType: {CARD_V1}\nTitle: \"Personal Visa\"\nCardholder: \"Ada Lovelace\"\nLast four: \"4242\"\nExpiry: 12/2030\nCard number: <redacted>\nCVV: <redacted>\nBilling postal code: present\nFavorite: no\nUpdated: 1700000000000\n"
        )
    );
    for secret in [&number, &cvv] {
        assert!(!shown
            .stdout()
            .contains(core::str::from_utf8(secret).unwrap()));
    }
    assert!(!shown.stdout().contains(postal_code));

    let number_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        61,
    );
    let revealed_number = run(["item", "reveal", item, "card-number"], &number_host);
    assert_eq!(
        revealed_number.exit_code(),
        ExitCode::Success,
        "{revealed_number:?}"
    );
    assert!(revealed_number.stdout().is_empty());
    assert!(number_host.revealed_equals(&number));

    let cvv_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        67,
    );
    let revealed_cvv = run(["item", "reveal", item, "card-cvv"], &cvv_host);
    assert_eq!(
        revealed_cvv.exit_code(),
        ExitCode::Success,
        "{revealed_cvv:?}"
    );
    assert!(revealed_cvv.stdout().is_empty());
    assert!(cvv_host.revealed_equals(&cvv));

    let audit_host = TestHost::with_entropy_seed(paths, [passphrase], 71);
    let audit = run(["audit", "list"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert_eq!(
        audit
            .stdout()
            .lines()
            .filter(|line| line.contains("action=item_create\toutcome=failed"))
            .count(),
        6,
        "{audit:?}"
    );
    assert!(audit.stdout().lines().any(|line| {
        line.contains("action=item_create\toutcome=succeeded")
            && line.contains(&format!("\titem={item}"))
    }));
    for value in [
        "Personal Visa",
        "Ada Lovelace",
        core::str::from_utf8(&number).unwrap(),
        core::str::from_utf8(&cvv).unwrap(),
        postal_code,
    ] {
        assert!(!audit.stdout().contains(value));
    }
}

#[test]
fn api_key_create_failures_and_success_are_audited_without_token_rendering() {
    assert_eq!(
        parse(["item", "add", "api-key"]),
        default_invocation(Command::ItemAddApiKey)
    );
    assert_eq!(
        parse(["--vault", "work", "item", "add", "api-key"]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ItemAddApiKey,
        })
    );
    assert_eq!(
        parse(["item", "add", "api-key", "secret-in-argv"]),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(parse_api_key_scopes(""), Ok(Vec::new()));
    assert_eq!(
        parse_api_key_scopes("read:issues,write:comments"),
        Ok(vec!["read:issues".to_owned(), "write:comments".to_owned()])
    );
    for invalid in [
        "read:issues, read:users",
        "read:issues,read:issues",
        ",read",
    ] {
        assert_eq!(
            parse_api_key_scopes(invalid),
            Err(CliFailure::InvalidCommand)
        );
    }
    assert_eq!(
        parse_api_key_scopes(&"x".repeat(257)),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(
        parse_api_key_scopes(&vec!["scope"; 65].join(",")),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(parse_optional_unix_seconds(""), Ok(None));
    assert_eq!(
        parse_optional_unix_seconds("1893456000"),
        Ok(Some(1_893_456_000))
    );
    for invalid in ["0", "01", "+1", "1.0", "18446744073709551616"] {
        assert_eq!(
            parse_optional_unix_seconds(invalid),
            Err(CliFailure::InvalidCommand)
        );
    }

    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"api key create passphrase".to_vec();
    let token = b"vlt_e2e_4d0a6b7335c9f428f00b8f75265f19d7".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let unavailable_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 11);
    let unavailable = run(["item", "add", "api-key"], &unavailable_host);
    assert_eq!(
        unavailable.exit_code(),
        ExitCode::Provider,
        "{unavailable:?}"
    );
    assert!(unavailable.stdout().is_empty());

    let invalid_utf8_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone(), vec![0xff]],
        ["Automation key".to_owned(), "api.example.test".to_owned()],
        19,
    );
    let invalid_utf8 = run(["item", "add", "api-key"], &invalid_utf8_host);
    assert_eq!(
        invalid_utf8.exit_code(),
        ExitCode::InvalidInput,
        "{invalid_utf8:?}"
    );
    assert!(invalid_utf8.stdout().is_empty());

    let invalid_attempt = |seed, scopes: &str, expiry: &str| {
        let host = TestHost::with_texts_and_entropy_seed(
            paths.clone(),
            [passphrase.clone(), token.clone()],
            [
                "Automation key".to_owned(),
                "api.example.test".to_owned(),
                scopes.to_owned(),
                expiry.to_owned(),
            ],
            seed,
        );
        let output = run(["item", "add", "api-key"], &host);
        assert_eq!(output.exit_code(), ExitCode::InvalidInput, "{output:?}");
        assert!(output.stdout().is_empty());
    };
    invalid_attempt(23, "read:issues, read:users", "1893456000");
    invalid_attempt(31, "read:issues", "01");

    let add_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone(), token.clone()],
        [
            "Automation key".to_owned(),
            "api.example.test".to_owned(),
            "read:issues,write:comments".to_owned(),
            "1893456000".to_owned(),
        ],
        43,
    );
    let added = run(["item", "add", "api-key"], &add_host);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    let item = added
        .stdout()
        .strip_prefix("Item added: ")
        .and_then(|value| value.strip_suffix('\n'))
        .unwrap();
    assert!(ItemId::from_user_string(item).is_ok());

    let list_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let listed = run(["item", "list"], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert_eq!(
        listed.stdout(),
        format!("{item}\t{API_KEY_V1}\t\"Automation key\"\n")
    );
    assert!(!listed
        .stdout()
        .contains(core::str::from_utf8(&token).unwrap()));

    let show_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let shown = run(["item", "show", item], &show_host);
    assert_eq!(shown.exit_code(), ExitCode::Success, "{shown:?}");
    assert_eq!(
        shown.stdout(),
        format!(
            "Item: {item}\nType: {API_KEY_V1}\nLabel: \"Automation key\"\nService: \"api.example.test\"\nScope: \"read:issues\"\nScope: \"write:comments\"\nExpiry: 1893456000\nToken: <redacted>\nFavorite: no\nUpdated: 1700000000000\n"
        )
    );
    assert!(!shown
        .stdout()
        .contains(core::str::from_utf8(&token).unwrap()));

    let reveal_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        47,
    );
    let revealed = run(["item", "reveal", item, "api-key-token"], &reveal_host);
    assert_eq!(revealed.exit_code(), ExitCode::Success, "{revealed:?}");
    assert!(revealed.stdout().is_empty());
    assert!(reveal_host.revealed_equals(&token));

    let audit_host = TestHost::with_entropy_seed(paths, [passphrase], 59);
    let audit = run(["audit", "list"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert_eq!(
        audit
            .stdout()
            .lines()
            .filter(|line| line.contains("action=item_create\toutcome=failed"))
            .count(),
        4,
        "{audit:?}"
    );
    assert!(audit.stdout().lines().any(|line| {
        line.contains("action=item_create\toutcome=succeeded")
            && line.contains(&format!("\titem={item}"))
    }));
    for value in [
        "Automation key",
        "api.example.test",
        "read:issues",
        "write:comments",
        "1893456000",
        core::str::from_utf8(&token).unwrap(),
    ] {
        assert!(!audit.stdout().contains(value));
    }
}

#[test]
fn database_create_failures_and_success_are_audited_without_password_rendering() {
    assert_eq!(
        parse(["item", "add", "database-credential"]),
        default_invocation(Command::ItemAddDatabaseCredential)
    );
    assert_eq!(
        parse(["--vault", "work", "item", "add", "database-credential"]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ItemAddDatabaseCredential,
        })
    );
    assert_eq!(
        parse(["item", "add", "database-credential", "password"]),
        Err(CliFailure::InvalidCommand)
    );
    for valid in ["postgres", "mysql8", "cockroach-db", "sql_server"] {
        assert_eq!(validate_database_engine(valid), Ok(()));
    }
    for invalid in ["", "Postgres", "9postgres", "postgres.db"] {
        assert_eq!(
            validate_database_engine(invalid),
            Err(CliFailure::InvalidCommand)
        );
    }
    assert_eq!(
        validate_database_engine(&"p".repeat(33)),
        Err(CliFailure::InvalidCommand)
    );
    assert_eq!(parse_database_port("5432"), Ok(5432));
    for invalid in ["", "0", "05432", "+5432", "65536"] {
        assert_eq!(
            parse_database_port(invalid),
            Err(CliFailure::InvalidCommand)
        );
    }

    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"database create passphrase".to_vec();
    let password = b"db_e2e_9f82ac14d76943ffac06b43a7d9c58de".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let unavailable_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 11);
    assert_eq!(
        run(["item", "add", "database-credential"], &unavailable_host).exit_code(),
        ExitCode::Provider
    );

    let texts = || {
        [
            "Production reporting".to_owned(),
            "postgres".to_owned(),
            "db.internal.example".to_owned(),
            "5432".to_owned(),
            "analytics".to_owned(),
            "reporter".to_owned(),
        ]
    };
    let invalid_utf8_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone(), vec![0xff]],
        texts(),
        19,
    );
    assert_eq!(
        run(["item", "add", "database-credential"], &invalid_utf8_host).exit_code(),
        ExitCode::InvalidInput
    );

    let invalid_attempt = |seed, engine: &str, port: &str| {
        let mut values = texts();
        values[1] = engine.to_owned();
        values[3] = port.to_owned();
        let host = TestHost::with_texts_and_entropy_seed(
            paths.clone(),
            [passphrase.clone(), password.clone()],
            values,
            seed,
        );
        let output = run(["item", "add", "database-credential"], &host);
        assert_eq!(output.exit_code(), ExitCode::InvalidInput, "{output:?}");
        assert!(output.stdout().is_empty());
    };
    invalid_attempt(23, "Postgres", "5432");
    invalid_attempt(31, "postgres", "05432");

    let add_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone(), password.clone(), Vec::new()],
        texts(),
        43,
    );
    let added = run(["item", "add", "database-credential"], &add_host);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    let item = added
        .stdout()
        .strip_prefix("Item added: ")
        .and_then(|value| value.strip_suffix('\n'))
        .unwrap();

    let listed = run(
        ["item", "list"],
        &TestHost::new(paths.clone(), [passphrase.clone()]),
    );
    assert_eq!(
        listed.stdout(),
        format!("{item}\t{DATABASE_CREDENTIAL_V1}\t\"Production reporting\"\n")
    );

    let shown = run(
        ["item", "show", item],
        &TestHost::new(paths.clone(), [passphrase.clone()]),
    );
    assert_eq!(shown.exit_code(), ExitCode::Success, "{shown:?}");
    assert_eq!(
        shown.stdout(),
        format!(
            "Item: {item}\nType: {DATABASE_CREDENTIAL_V1}\nLabel: \"Production reporting\"\nEngine: \"postgres\"\nHost: \"db.internal.example\"\nPort: 5432\nDatabase: \"analytics\"\nUsername: \"reporter\"\nLease: absent\nExpiry: none\nPassword: <redacted>\nFavorite: no\nUpdated: 1700000000000\n"
        )
    );
    assert!(!shown
        .stdout()
        .contains(core::str::from_utf8(&password).unwrap()));

    let reveal_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        47,
    );
    let revealed = run(["item", "reveal", item, "database-password"], &reveal_host);
    assert_eq!(revealed.exit_code(), ExitCode::Success, "{revealed:?}");
    assert!(revealed.stdout().is_empty());
    assert!(reveal_host.revealed_equals(&password));

    let audit = run(
        ["audit", "list"],
        &TestHost::with_entropy_seed(paths, [passphrase], 59),
    );
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert_eq!(
        audit
            .stdout()
            .lines()
            .filter(|line| line.contains("action=item_create\toutcome=failed"))
            .count(),
        4,
        "{audit:?}"
    );
    for value in [
        "Production reporting",
        "postgres",
        "db.internal.example",
        "analytics",
        "reporter",
        core::str::from_utf8(&password).unwrap(),
    ] {
        assert!(!audit.stdout().contains(value));
    }
}

#[test]
fn totp_create_failures_and_success_are_audited_without_seed_rendering() {
    assert_eq!(
        parse(["item", "add", "totp"]),
        default_invocation(Command::ItemAddTotp)
    );
    assert_eq!(
        parse(["--vault", "work", "item", "add", "totp"]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::ItemAddTotp,
        })
    );
    assert_eq!(
        parse(["item", "add", "totp", "SECRET"]),
        Err(CliFailure::InvalidCommand)
    );
    for (encoded, decoded) in [
        ("MY", &b"f"[..]),
        ("MZXQ", &b"fo"[..]),
        ("MZXW6", &b"foo"[..]),
        ("MZXW6YQ", &b"foob"[..]),
        ("MZXW6YTB", &b"fooba"[..]),
        ("MZXW6YTBOI", &b"foobar"[..]),
    ] {
        let value = decode_totp_base32(encoded).unwrap();
        assert_eq!(value.as_slice(), decoded);
        assert_eq!(encode_totp_base32(&value).as_str(), encoded);
    }
    for invalid in ["", "A", "AAA", "AB", "my", "MY=", "M1"] {
        assert!(matches!(
            decode_totp_base32(invalid),
            Err(CliFailure::InvalidCommand)
        ));
    }
    assert!(matches!(
        decode_totp_base32(&"A".repeat(257)),
        Err(CliFailure::InvalidCommand)
    ));
    assert_eq!(parse_totp_period("30"), Ok(30));
    for invalid in ["", "0", "030", "+30", "3601"] {
        assert_eq!(parse_totp_period(invalid), Err(CliFailure::InvalidCommand));
    }

    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"totp create passphrase".to_vec();
    let seed = b"GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let unavailable_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 11);
    assert_eq!(
        run(["item", "add", "totp"], &unavailable_host).exit_code(),
        ExitCode::Provider
    );

    let texts = || {
        [
            "GitHub ada@example.com".to_owned(),
            "GitHub".to_owned(),
            "SHA1".to_owned(),
            "6".to_owned(),
            "30".to_owned(),
        ]
    };
    let invalid_utf8_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone(), vec![0xff]],
        texts(),
        19,
    );
    assert_eq!(
        run(["item", "add", "totp"], &invalid_utf8_host).exit_code(),
        ExitCode::InvalidInput
    );

    let invalid_attempt =
        |seed_value, secret_value: &[u8], algorithm: &str, digits: &str, period: &str| {
            let mut values = texts();
            values[2] = algorithm.to_owned();
            values[3] = digits.to_owned();
            values[4] = period.to_owned();
            let host = TestHost::with_texts_and_entropy_seed(
                paths.clone(),
                [passphrase.clone(), secret_value.to_vec()],
                values,
                seed_value,
            );
            let output = run(["item", "add", "totp"], &host);
            assert_eq!(output.exit_code(), ExitCode::InvalidInput, "{output:?}");
            assert!(output.stdout().is_empty());
        };
    invalid_attempt(23, b"my", "SHA1", "6", "30");
    invalid_attempt(29, &seed, "sha1", "6", "30");
    invalid_attempt(31, &seed, "SHA1", "7", "30");
    invalid_attempt(37, &seed, "SHA1", "6", "030");

    let add_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone(), seed.clone()],
        texts(),
        43,
    );
    let added = run(["item", "add", "totp"], &add_host);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    let item = added
        .stdout()
        .strip_prefix("Item added: ")
        .and_then(|value| value.strip_suffix('\n'))
        .unwrap();

    let listed = run(
        ["item", "list"],
        &TestHost::new(paths.clone(), [passphrase.clone()]),
    );
    assert_eq!(
        listed.stdout(),
        format!("{item}\t{TOTP_SEED_V1}\t\"GitHub ada@example.com\"\n")
    );

    let shown = run(
        ["item", "show", item],
        &TestHost::new(paths.clone(), [passphrase.clone()]),
    );
    assert_eq!(shown.exit_code(), ExitCode::Success, "{shown:?}");
    assert_eq!(
        shown.stdout(),
        format!(
            "Item: {item}\nType: {TOTP_SEED_V1}\nLabel: \"GitHub ada@example.com\"\nIssuer: \"GitHub\"\nAlgorithm: SHA1\nDigits: 6\nPeriod: 30\nSecret: <redacted>\nFavorite: no\nUpdated: 1700000000000\n"
        )
    );
    assert!(!shown
        .stdout()
        .contains(core::str::from_utf8(&seed).unwrap()));

    let reveal_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        47,
    );
    let revealed = run(["item", "reveal", item, "totp-secret"], &reveal_host);
    assert_eq!(revealed.exit_code(), ExitCode::Success, "{revealed:?}");
    assert!(revealed.stdout().is_empty());
    assert!(reveal_host.revealed_equals(&seed));

    let audit = run(
        ["audit", "list"],
        &TestHost::with_entropy_seed(paths, [passphrase], 59),
    );
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert_eq!(
        audit
            .stdout()
            .lines()
            .filter(|line| line.contains("action=item_create\toutcome=failed"))
            .count(),
        6,
        "{audit:?}"
    );
    for value in [
        "GitHub ada@example.com",
        "GitHub",
        "SHA1",
        core::str::from_utf8(&seed).unwrap(),
        "12345678901234567890",
    ] {
        assert!(!audit.stdout().contains(value));
    }
}

#[test]
fn interactive_secret_reveal_audits_before_direct_terminal_delivery() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"secret reveal passphrase".to_vec();
    let password = b"line one\n\"terminal-safe\"".to_vec();
    let notes = b"private login note 8c54d782".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let add_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone(), password.clone(), notes.clone()],
        [
            "Revealable login".to_owned(),
            "ada@example.test".to_owned(),
            "0".to_owned(),
        ],
        41,
    );
    let added = run(["item", "add", "login"], &add_host);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    let item = added
        .stdout()
        .strip_prefix("Item added: ")
        .and_then(|value| value.strip_suffix('\n'))
        .unwrap();
    let item_id = ItemId::from_user_string(item).unwrap();

    let denied_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["no".to_owned()],
        53,
    );
    let denied = run(["item", "reveal", item, "login-password"], &denied_host);
    assert_eq!(denied.exit_code(), ExitCode::InvalidInput, "{denied:?}");
    assert!(denied.stdout().is_empty());
    assert_eq!(denied_host.revealed_count(), 0);

    let unavailable_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 67);
    let unavailable = run(
        ["item", "reveal", item, "login-password"],
        &unavailable_host,
    );
    assert_eq!(
        unavailable.exit_code(),
        ExitCode::Provider,
        "{unavailable:?}"
    );
    assert!(unavailable.stdout().is_empty());
    assert_eq!(unavailable_host.revealed_count(), 0);

    let wrong_field_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        79,
    );
    let wrong_field = run(
        ["item", "reveal", item, "secure-note-body"],
        &wrong_field_host,
    );
    assert_eq!(
        wrong_field.exit_code(),
        ExitCode::InvalidInput,
        "{wrong_field:?}"
    );
    assert!(wrong_field.stdout().is_empty());
    assert_eq!(wrong_field_host.revealed_count(), 0);

    let reveal_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        89,
    );
    let revealed = run(["item", "reveal", item, "login-password"], &reveal_host);
    assert_eq!(revealed.exit_code(), ExitCode::Success, "{revealed:?}");
    assert!(revealed.stdout().is_empty());
    assert!(revealed.stderr().is_empty());
    assert!(reveal_host.revealed_equals(&password));

    let notes_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        93,
    );
    let revealed_notes = run(["item", "reveal", item, "login-notes"], &notes_host);
    assert_eq!(
        revealed_notes.exit_code(),
        ExitCode::Success,
        "{revealed_notes:?}"
    );
    assert!(revealed_notes.stdout().is_empty());
    assert!(notes_host.revealed_equals(&notes));

    let locked_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [b"wrong passphrase".to_vec()],
        ["yes".to_owned()],
        97,
    );
    let locked = run(["item", "reveal", item, "login-password"], &locked_host);
    assert_eq!(locked.exit_code(), ExitCode::Locked, "{locked:?}");
    assert_eq!(locked_host.revealed_count(), 0);

    let audit_host = TestHost::with_entropy_seed(paths, [passphrase], 101);
    let audit = run(["audit", "list"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert_eq!(
        audit
            .stdout()
            .lines()
            .filter(|line| {
                line.contains("action=item_read\toutcome=denied")
                    && line.contains(&format!("\titem={}", item_id.to_user_string()))
            })
            .count(),
        2,
        "{audit:?}"
    );
    assert!(audit.stdout().lines().any(|line| {
        line.contains("action=item_read\toutcome=failed")
            && line.contains(&format!("\titem={}", item_id.to_user_string()))
    }));
    assert!(audit.stdout().lines().any(|line| {
        line.contains("action=item_read\toutcome=succeeded")
            && line.contains(&format!("\titem={}", item_id.to_user_string()))
            && line.contains("\tselected=")
    }));
    assert!(!audit.stdout().contains("Revealable login"));
    assert!(!audit
        .stdout()
        .contains(core::str::from_utf8(&password).unwrap()));
    assert!(!audit
        .stdout()
        .contains(core::str::from_utf8(&notes).unwrap()));
    assert!(!audit.stdout().contains("secret reveal passphrase"));
}

#[test]
fn item_reads_fail_closed_for_missing_items_and_wrong_passphrases() {
    let root = TestRoot::new();
    let paths = root.paths();
    let init_host = TestHost::new(paths.clone(), [b"correct passphrase".to_vec()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let empty = TestHost::new(paths.clone(), [b"correct passphrase".to_vec()]);
    let list = run(["item", "list"], &empty);
    assert_eq!(list.exit_code(), ExitCode::Success);
    assert_eq!(list.stdout(), "No items.\n");

    let wrong = TestHost::new(paths.clone(), [b"wrong passphrase".to_vec()]);
    let list = run(["item", "list"], &wrong);
    assert_eq!(list.exit_code(), ExitCode::Locked);
    assert!(list.stdout().is_empty());

    let missing_id = ItemId::new([0x55; 16]).to_user_string();
    let wrong = TestHost::new(paths.clone(), [b"wrong passphrase".to_vec()]);
    let edit = run(["item", "edit", missing_id.as_str()], &wrong);
    assert_eq!(edit.exit_code(), ExitCode::Locked);
    assert!(edit.stdout().is_empty());

    let wrong = TestHost::new(paths.clone(), [b"wrong passphrase".to_vec()]);
    let history = run(["history", "list", missing_id.as_str()], &wrong);
    assert_eq!(history.exit_code(), ExitCode::Locked);
    assert!(history.stdout().is_empty());

    let wrong = TestHost::new(paths.clone(), [b"wrong passphrase".to_vec()]);
    let delete = run(["item", "delete", missing_id.as_str()], &wrong);
    assert_eq!(delete.exit_code(), ExitCode::Locked);
    assert!(delete.stdout().is_empty());

    let missing_revision = RevisionId::new([0x56; 32]).to_user_string();
    let wrong = TestHost::new(paths.clone(), [b"wrong passphrase".to_vec()]);
    let restore = run(
        [
            "history",
            "restore",
            missing_id.as_str(),
            missing_revision.as_str(),
        ],
        &wrong,
    );
    assert_eq!(restore.exit_code(), ExitCode::Locked);
    assert!(restore.stdout().is_empty());

    let correct = TestHost::new(paths, [b"correct passphrase".to_vec()]);
    let show = run(["item", "show", missing_id.as_str()], &correct);
    assert_eq!(show.exit_code(), ExitCode::NotFound);
    assert_eq!(show.stderr(), "vault-pm: not found\n");

    let correct = TestHost::new(root.paths(), [b"correct passphrase".to_vec()]);
    let edit = run(["item", "edit", missing_id.as_str()], &correct);
    assert_eq!(edit.exit_code(), ExitCode::NotFound);
    assert_eq!(edit.stderr(), "vault-pm: not found\n");

    let correct = TestHost::new(root.paths(), [b"correct passphrase".to_vec()]);
    let history = run(["history", "list", missing_id.as_str()], &correct);
    assert_eq!(history.exit_code(), ExitCode::NotFound);
    assert_eq!(history.stderr(), "vault-pm: not found\n");

    let correct = TestHost::new(root.paths(), [b"correct passphrase".to_vec()]);
    let delete = run(["item", "delete", missing_id.as_str()], &correct);
    assert_eq!(delete.exit_code(), ExitCode::NotFound);
    assert_eq!(delete.stderr(), "vault-pm: not found\n");

    let correct = TestHost::new(root.paths(), [b"correct passphrase".to_vec()]);
    let restore = run(
        [
            "history",
            "restore",
            missing_id.as_str(),
            missing_revision.as_str(),
        ],
        &correct,
    );
    assert_eq!(restore.exit_code(), ExitCode::NotFound);
    assert_eq!(restore.stderr(), "vault-pm: not found\n");
}

#[test]
fn conflict_commands_audit_unconflicted_and_missing_candidate_failures() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"conflict command passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    let add_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.clone(), b"conflict-safe note body".to_vec()],
        ["Conflict-safe note".to_owned()],
    );
    let added = run(["item", "add", "secure-note"], &add_host);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    let item = added
        .stdout()
        .strip_prefix("Item added: ")
        .and_then(|value| value.strip_suffix('\n'))
        .unwrap();
    let item_id = ItemId::from_user_string(item).unwrap();
    let revision_id = RevisionId::new([0x77; 32]);

    let list_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 113);
    let listed = run(["conflict", "list", item], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Conflict, "{listed:?}");
    assert!(listed.stdout().is_empty());

    let revision = revision_id.to_user_string();
    let denied_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["no".to_owned()],
        119,
    );
    let denied = run(
        [
            "conflict",
            "reveal",
            item,
            revision.as_str(),
            "secure-note-body",
        ],
        &denied_host,
    );
    assert_eq!(denied.exit_code(), ExitCode::InvalidInput, "{denied:?}");
    assert!(denied.stdout().is_empty());
    assert_eq!(denied_host.revealed_count(), 0);

    let reveal_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        123,
    );
    let revealed = run(
        [
            "conflict",
            "reveal",
            item,
            revision.as_str(),
            "secure-note-body",
        ],
        &reveal_host,
    );
    assert_eq!(revealed.exit_code(), ExitCode::Conflict, "{revealed:?}");
    assert!(revealed.stdout().is_empty());
    assert_eq!(reveal_host.revealed_count(), 0);

    let merge_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 125);
    let merged = run(
        ["conflict", "merge", "login", item, revision.as_str()],
        &merge_host,
    );
    assert_eq!(merged.exit_code(), ExitCode::Conflict, "{merged:?}");
    assert!(merged.stdout().is_empty());

    let note_merge_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 126);
    let note_merged = run(
        ["conflict", "merge", "secure-note", item, revision.as_str()],
        &note_merge_host,
    );
    assert_eq!(
        note_merged.exit_code(),
        ExitCode::Conflict,
        "{note_merged:?}"
    );
    assert!(note_merged.stdout().is_empty());

    // The authored API-key merge must also stop at the unconflicted
    // precondition, before any label, token, scope, or expiry is asked for.
    let api_key_merge_host =
        TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 128);
    let api_key_merged = run(
        ["conflict", "merge", "api-key", item, revision.as_str()],
        &api_key_merge_host,
    );
    assert_eq!(
        api_key_merged.exit_code(),
        ExitCode::Conflict,
        "{api_key_merged:?}"
    );
    assert!(api_key_merged.stdout().is_empty());

    // The authored database-credential merge must also stop at the
    // unconflicted precondition, before any connection field or password
    // is asked for.
    let database_merge_host =
        TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 129);
    let database_merged = run(
        [
            "conflict",
            "merge",
            "database-credential",
            item,
            revision.as_str(),
        ],
        &database_merge_host,
    );
    assert_eq!(
        database_merged.exit_code(),
        ExitCode::Conflict,
        "{database_merged:?}"
    );
    assert!(database_merged.stdout().is_empty());

    // The authored TOTP merge must also stop at the unconflicted
    // precondition, before any parameter or Base32 seed is asked for.
    let totp_merge_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 130);
    let totp_merged = run(
        ["conflict", "merge", "totp", item, revision.as_str()],
        &totp_merge_host,
    );
    assert_eq!(
        totp_merged.exit_code(),
        ExitCode::Conflict,
        "{totp_merged:?}"
    );
    assert!(totp_merged.stdout().is_empty());

    // So must the authored opaque-record merge, before its hidden payload
    // prompt. Nothing about the ceremony changes because the record has no
    // schema: the precondition is checked first either way.
    let opaque_merge_host =
        TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 131);
    let opaque_merged = run(
        ["conflict", "merge", "opaque", item, revision.as_str()],
        &opaque_merge_host,
    );
    assert_eq!(
        opaque_merged.exit_code(),
        ExitCode::Conflict,
        "{opaque_merged:?}"
    );
    assert!(opaque_merged.stdout().is_empty());

    let choose_host = TestHost::with_entropy_seed(paths.clone(), [passphrase.clone()], 127);
    let chosen = run(
        [
            "conflict",
            "choose",
            item,
            revision_id.to_user_string().as_str(),
        ],
        &choose_host,
    );
    assert_eq!(chosen.exit_code(), ExitCode::Conflict, "{chosen:?}");
    assert!(chosen.stdout().is_empty());

    let audit_host = TestHost::with_entropy_seed(paths, [passphrase], 131);
    let audit = run(["audit", "list"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert!(audit.stdout().lines().any(|line| {
        line.contains("action=item_history_read\toutcome=failed")
            && line.contains(&format!("\titem={}", item_id.to_user_string()))
    }));
    assert!(audit.stdout().lines().any(|line| {
        line.contains("action=item_conflict_resolve\toutcome=failed")
            && line.contains(&format!("\titem={}", item_id.to_user_string()))
    }));
    assert!(audit.stdout().lines().any(|line| {
        line.contains("action=item_read\toutcome=denied")
            && line.contains(&format!("\titem={}", item_id.to_user_string()))
    }));
    assert!(audit.stdout().lines().any(|line| {
        line.contains("action=item_read\toutcome=failed")
            && line.contains(&format!("\titem={}", item_id.to_user_string()))
    }));
    assert!(audit.stdout().lines().any(|line| {
        line.contains("action=item_conflict_merge\toutcome=failed")
            && line.contains(&format!("\titem={}", item_id.to_user_string()))
    }));
    assert!(!audit.stdout().contains("Conflict-safe note"));
    assert!(!audit.stdout().contains("conflict-safe note body"));
    assert!(!audit.stdout().contains("conflict command passphrase"));
    assert!(!audit.stdout().contains("secure-note-body"));
    assert!(!audit.stdout().contains(revision.as_str()));
}

#[test]
fn authenticated_verification_rejects_the_wrong_passphrase() {
    let root = TestRoot::new();
    let paths = root.paths();
    let init_host = TestHost::new(paths.clone(), [b"correct passphrase".to_vec()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let wrong = TestHost::new(paths, [b"wrong passphrase".to_vec()]);
    let output = run(["audit", "verify"], &wrong);
    assert_eq!(output.exit_code(), ExitCode::Locked);
    assert!(output.stdout().is_empty());
    assert_eq!(output.stderr(), "vault-pm: authentication required\n");
}

#[test]
fn authenticated_verification_fails_closed_on_repository_tampering() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"correct passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let object = first_storage_record_with_body_magic(paths.object_root(), b"VPO1")
        .expect("generation zero encrypted repository object");
    let mut bytes = fs::read(&object).unwrap();
    let last = bytes.last_mut().expect("non-empty storage record");
    *last ^= 0x01;
    fs::write(object, bytes).unwrap();

    let audit_host = TestHost::new(paths, [passphrase]);
    let output = run(["audit", "verify"], &audit_host);
    assert_eq!(output.exit_code(), ExitCode::Integrity, "{output:?}");
    assert!(output.stdout().is_empty());
    assert_eq!(output.stderr(), "vault-pm: integrity check failed\n");
}

#[test]
fn audit_history_fails_closed_without_output_on_repository_tampering() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"audit history tamper passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    activate_test_audit_epoch(&paths, passphrase.clone());

    let object = first_storage_record_with_body_magic(paths.object_root(), b"VPO1")
        .expect("encrypted repository object after audit activation");
    let mut bytes = fs::read(&object).unwrap();
    let last = bytes.last_mut().expect("non-empty storage record");
    *last ^= 0x01;
    fs::write(object, bytes).unwrap();

    let audit_host = TestHost::new(paths, [passphrase]);
    let output = run(["audit", "list"], &audit_host);
    assert_eq!(output.exit_code(), ExitCode::Integrity, "{output:?}");
    assert!(output.stdout().is_empty());
    assert_eq!(output.stderr(), "vault-pm: integrity check failed\n");
}

#[test]
fn repeated_init_does_not_prompt_or_replace_active_state() {
    let root = TestRoot::new();
    let paths = root.paths();
    let first = TestHost::new(paths.clone(), [b"first passphrase".to_vec()]);
    let initialized = run(["init"], &first);
    assert_eq!(
        initialized.exit_code(),
        ExitCode::Success,
        "{initialized:?}"
    );

    let second = TestHost::new(paths, []);
    let output = run(["init"], &second);
    assert_eq!(output.exit_code(), ExitCode::InvalidInput);
    assert_eq!(output.stderr(), "vault-pm: already initialized\n");
}

#[test]
fn prepared_init_is_rehydrated_without_new_randomness() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"resumable passphrase".to_vec();
    let mut random_bytes = [0_u8; GENERATION_ZERO_RANDOM_BYTES];
    for (index, byte) in random_bytes.iter_mut().enumerate() {
        *byte = u8::try_from(index % 251).unwrap().wrapping_add(1);
    }
    let prepared = prepare_generation_zero(
        Zeroizing::new(passphrase.clone()),
        GenerationZeroPolicyV1::new(8 * 1024, 1, 1, 1_700_000_000_000).unwrap(),
        GenerationZeroRandomness::new(random_bytes),
    )
    .unwrap();
    let locator = prepared.bootstrap_locator();
    let exact_prepared = prepared.owner_state().encode().unwrap();
    let layout = paths.prepare().unwrap();
    let writer = layout.try_acquire_writer().unwrap();
    let store = application_store(&paths);
    store
        .compare_exchange(locator, None, &exact_prepared)
        .unwrap();
    let config = initial_config(
        &paths,
        locator,
        ConfigName::new(DEFAULT_VAULT_NAME).unwrap(),
        ConfigName::new(DEFAULT_STORAGE_NAME).unwrap(),
    )
    .unwrap();
    writer
        .create_config(render_config(&config).as_bytes())
        .unwrap();
    drop(writer);
    drop(layout);
    drop(prepared);

    let host = TestHost::new(paths.clone(), [passphrase]);
    let resumed = run(["init"], &host);
    assert_eq!(resumed.exit_code(), ExitCode::Success, "{resumed:?}");
    assert_eq!(run(["status"], &host).stdout(), "Status: locked\n");
}

#[test]
fn named_target_retry_rehydrates_the_original_audited_journal_without_entropy() {
    let root = TestRoot::new();
    let paths = root.paths();
    let personal_passphrase = b"existing personal passphrase".to_vec();
    let target_passphrase = b"resumable target passphrase".to_vec();
    let init_host = TestHost::new(paths.clone(), [personal_passphrase]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let mut random = [0_u8; AUDITED_GENERATION_ZERO_RANDOM_BYTES];
    for (index, byte) in random.iter_mut().enumerate() {
        *byte = u8::try_from(index % 251).unwrap().wrapping_add(31);
    }
    let prepared = prepare_audited_generation_zero(
        Zeroizing::new(target_passphrase.clone()),
        GenerationZeroPolicyV1::new(8 * 1024, 1, 1, 1_700_000_000_000).unwrap(),
        AuditedGenerationZeroRandomness::new(random),
    )
    .unwrap();
    let locator = prepared.bootstrap_locator();
    let exact_prepared = prepared.owner_state().encode().unwrap();

    let layout = paths.prepare().unwrap();
    let writer = layout.try_acquire_writer().unwrap();
    let application_store = application_store(&paths);
    application_store
        .compare_exchange(locator, None, &exact_prepared)
        .unwrap();
    let exact_config = writer.load_config().unwrap().unwrap();
    let config = decode_config(&exact_config).unwrap();
    let source = configured_vault(&paths, &config, None).unwrap();
    let target_root = target_object_root(&paths, locator.as_bytes());
    let target_storage_name = target_storage_name(locator.as_bytes()).unwrap();
    let target = VaultConfigV1::new(
        ConfigVaultLocator::new(*locator.as_bytes()),
        target_storage_name.clone(),
        Vec::new(),
        source.auto_lock_seconds(),
        source.clipboard_clear_seconds(),
    )
    .unwrap();
    let mut vaults = config.vaults().clone();
    vaults.insert(ConfigName::new("work".to_owned()).unwrap(), target);
    let mut storage = config.storage().clone();
    storage.insert(
        target_storage_name,
        StorageConfigV1::new(
            StorageKind::Filesystem,
            StorageLocation::new(target_root.to_str().unwrap()).unwrap(),
            CredentialRef::none(),
        ),
    );
    let replacement =
        VaultPmConfigV1::new(config.default_vault().clone(), vaults, storage).unwrap();
    writer
        .compare_exchange_config(&exact_config, render_config(&replacement).as_bytes())
        .unwrap();
    drop(writer);
    drop(layout);
    drop(prepared);

    let resume_host = TestHost::without_entropy(paths.clone(), [target_passphrase.clone()]);
    let resumed = run(["vault", "create", "work"], &resume_host);
    assert_eq!(resumed.exit_code(), ExitCode::Success, "{resumed:?}");
    assert_eq!(resumed.stdout(), "Vault target created.\n");

    let verify_host = TestHost::with_entropy_seed(paths, [target_passphrase], 41);
    let verified = run(["--vault", "work", "audit", "verify"], &verify_host);
    assert_eq!(verified.exit_code(), ExitCode::Success, "{verified:?}");
    assert!(verified.stdout().contains("audit_events=1"));
}

// -----------------------------------------------------------------------
// VLT-PM41 §8 / backlog item #16 — reclaiming a generation zero stranded
// before its locator ever reached configuration
//
// `begin_init` and `vault_create` both install a `PreparedInit` journal
// under a freshly drawn random locator before writing the configuration
// record that makes that locator discoverable again (VLT-PM41 §4.2, §8).
// A crash strictly between those two writes leaves the journal durable
// forever under a locator nothing will ever name again: not a
// correctness or availability defect — no configured vault is ever
// affected — but a permanent storage leak absent a sweep.
// `StorageCoreApplicationStore::reclaim_orphaned_preparations` closes it;
// these tests drive it through the CLI surface that calls it.
// -----------------------------------------------------------------------

#[test]
fn init_reclaims_a_generation_zero_orphaned_before_any_configuration_existed() {
    let root = TestRoot::new();
    let paths = root.paths();

    // Simulate a crash strictly between `begin_init`'s `PreparedInit`
    // write and its configuration write: install the journal and never
    // touch configuration at all, exactly as a `SIGKILL` in that window
    // would leave things.
    let mut random_bytes = [0_u8; AUDITED_GENERATION_ZERO_RANDOM_BYTES];
    for (index, byte) in random_bytes.iter_mut().enumerate() {
        *byte = u8::try_from(index % 251).unwrap().wrapping_add(61);
    }
    let orphaned = prepare_audited_generation_zero(
        Zeroizing::new(b"never reaches configuration".to_vec()),
        GenerationZeroPolicyV1::new(8 * 1024, 1, 1, 1_700_000_000_000).unwrap(),
        AuditedGenerationZeroRandomness::new(random_bytes),
    )
    .unwrap();
    let orphaned_locator = orphaned.bootstrap_locator();
    let exact_orphaned = orphaned.owner_state().encode().unwrap();
    let layout = paths.prepare().unwrap();
    let writer = layout.try_acquire_writer().unwrap();
    let store = application_store(&paths);
    store
        .compare_exchange(orphaned_locator, None, &exact_orphaned)
        .unwrap();
    drop(writer);
    drop(layout);
    drop(orphaned);
    assert_eq!(
        store.load(orphaned_locator).unwrap(),
        Some(exact_orphaned),
        "the leak: durable bytes under a locator no configuration names"
    );

    // A person retrying after a crash they may not even know happened
    // runs an entirely ordinary `init`.
    let host = TestHost::new(paths.clone(), [b"real vault passphrase".to_vec()]);
    let output = run(["init"], &host);
    assert_eq!(output.exit_code(), ExitCode::Success, "{output:?}");
    assert_eq!(run(["status"], &host).stdout(), "Status: locked\n");

    // The stranded journal from before the real vault ever existed is
    // gone; the real vault `init` just created is unaffected by it.
    assert_eq!(store.load(orphaned_locator).unwrap(), None);
}

#[test]
fn vault_create_reclaims_an_orphaned_target_attempt_left_by_an_earlier_crash() {
    let root = TestRoot::new();
    let paths = root.paths();
    let personal_passphrase = b"personal passphrase for reclaim test".to_vec();
    let init_host =
        TestHost::with_entropy_seed(paths.clone(), [personal_passphrase.clone()], 5);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    // Simulate an earlier `vault create abandoned` that crashed strictly
    // between its `PreparedInit` write and its configuration
    // compare-exchange: install the journal, never touch configuration.
    let mut random_bytes = [0_u8; AUDITED_GENERATION_ZERO_RANDOM_BYTES];
    for (index, byte) in random_bytes.iter_mut().enumerate() {
        *byte = u8::try_from(index % 251).unwrap().wrapping_add(97);
    }
    let orphaned = prepare_audited_generation_zero(
        Zeroizing::new(b"abandoned target passphrase".to_vec()),
        GenerationZeroPolicyV1::new(8 * 1024, 1, 1, 1_700_000_000_000).unwrap(),
        AuditedGenerationZeroRandomness::new(random_bytes),
    )
    .unwrap();
    let orphaned_locator = orphaned.bootstrap_locator();
    let exact_orphaned = orphaned.owner_state().encode().unwrap();
    let layout = paths.prepare().unwrap();
    let writer = layout.try_acquire_writer().unwrap();
    let store = application_store(&paths);
    store
        .compare_exchange(orphaned_locator, None, &exact_orphaned)
        .unwrap();
    drop(writer);
    drop(layout);
    drop(orphaned);
    assert_eq!(store.load(orphaned_locator).unwrap(), Some(exact_orphaned));

    // A completely unrelated new target, exactly as a person would
    // create one, with no idea the earlier attempt ever existed.
    let create_host =
        TestHost::with_entropy_seed(paths.clone(), [b"work passphrase".to_vec()], 23);
    let created = run(["vault", "create", "work"], &create_host);
    assert_eq!(created.exit_code(), ExitCode::Success, "{created:?}");
    assert_eq!(created.stdout(), "Vault target created.\n");

    // The orphan from the earlier crash is gone...
    assert_eq!(store.load(orphaned_locator).unwrap(), None);
    // ...and the personal vault `init` created is completely unaffected.
    assert_eq!(
        run(["status"], &TestHost::new(paths, [])).stdout(),
        "Status: locked\n"
    );
}

#[test]
fn unconfigured_status_and_doctor_are_stable() {
    let root = TestRoot::new();
    let host = TestHost::new(root.paths(), []);
    let status = run(["status"], &host);
    assert_eq!(status.stdout(), "Status: uninitialized\n", "{status:?}");
    let doctor = run(["doctor"], &host);
    assert_eq!(doctor.exit_code(), ExitCode::InvalidInput);
    assert_eq!(doctor.stdout(), "Doctor: initialization_required\n");
    let full_doctor = run(["doctor", "--unlock"], &host);
    assert_eq!(full_doctor.exit_code(), ExitCode::InvalidInput);
    assert_eq!(full_doctor.stdout(), "Doctor: initialization_required\n");
    let audit = run(["audit", "verify"], &host);
    assert_eq!(audit.exit_code(), ExitCode::InvalidInput);
    assert_eq!(audit.stderr(), "vault-pm: invalid command\n");
}

// -----------------------------------------------------------------------
// VLT-PM42 — a vault wedged by an interrupted publication
//
// VLT-PM41 proved with a real killed process that a crash inside the shared
// mutation publication path leaves an exact, replayable journal, and that
// nothing in the product ever replayed it. These tests wedge a real on-disk
// vault the same way — by letting the write-ahead journal become durable
// and then taking the provider away — and then drive the ordinary command
// surface across it.
// -----------------------------------------------------------------------

/// Leave the default vault's durable owner state as an exact
/// `PendingPublication`.
///
/// The session is opened through the ordinary application boundary over a
/// *faulting view of the very same object root* the CLI itself uses, so
/// everything on disk afterwards is what a crash leaves: the journal is
/// real, its signed bytes are real, and the objects it names are the ones
/// the real repository is missing.
fn wedge_by_an_interrupted_publication(paths: &LocalVaultPaths, passphrase: &[u8]) {
    use coding_adventures_vault_pm_application::open_active_vault;
    use coding_adventures_vault_pm_storage::{
        FaultAction, FaultEffect, FaultInjectingObjectStore, StoreOperation,
    };
    use std::sync::Arc;

    let (locator, object_root) = configured_vault_location(paths);
    let application_store = application_store(paths);
    let faulting = Arc::new(FaultInjectingObjectStore::new(StorageCoreObjectStore::new(
        crash::backend(&object_root),
    )));
    let factory = V1ApplicationRepositoryFactory::from_shared(Arc::clone(&faulting));
    let session = open_active_vault(
        Zeroizing::new(passphrase.to_vec()),
        locator,
        &application_store,
        &application_store,
        &factory,
    )
    .expect("the fixture vault must open");
    // The commit reaches the provider and the provider then stops
    // answering — the ambiguity a kill between the journal write and the
    // owner-state advance produces.
    faulting
        .enqueue(FaultAction {
            operation: StoreOperation::PutImmutable,
            effect: FaultEffect::CommitPutThenNetwork,
        })
        .unwrap();
    let interrupted = session.audited_list_items(
        FIXED_TEST_TIME_MS,
        AuditedAccessRandomnessV1::new([0x5c; AUDITED_ACCESS_RANDOM_BYTES]),
        &application_store,
    );
    assert!(
        matches!(interrupted, Err(ApplicationError::StorageUnavailable)),
        "the fixture must interrupt a publication, not complete it",
    );
}

/// Resolve the default vault's application locator and object root.
///
/// The writer lock is acquired and released inside this function, because
/// every command the tests run afterwards acquires it for itself.
fn configured_vault_location(paths: &LocalVaultPaths) -> (BootstrapLocator, PathBuf) {
    let prepared = paths.prepare().unwrap();
    let writer = prepared.try_acquire_writer().unwrap();
    let exact_config = writer.load_config().unwrap().unwrap();
    let config = decode_config(&exact_config).unwrap();
    let vault = configured_vault(prepared.paths(), &config, None).unwrap();
    let location = config
        .storage()
        .get(vault.local_store())
        .unwrap()
        .location()
        .as_str()
        .to_owned();
    (
        application_locator(vault.locator()),
        PathBuf::from(location),
    )
}

/// One initialized vault holding one login, and its item identifier.
fn vault_with_one_login(paths: &LocalVaultPaths, passphrase: &[u8]) -> String {
    let init_host = TestHost::new(paths.clone(), [passphrase.to_vec()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    let add_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.to_vec(), b"first note body".to_vec()],
        ["First note".to_owned()],
    );
    let added = run(["item", "add", "secure-note"], &add_host);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    added
        .stdout()
        .lines()
        .find_map(|line| line.strip_prefix("Item added: "))
        .expect("item-add identifier")
        .to_owned()
}

#[test]
fn a_repair_is_announced_only_when_both_observations_prove_one() {
    use VaultStatusStateV1::{Absent, Locked, Prepared, RecoveryRequired, Unlocked};

    // The one row that speaks: wedged before, `Active` on disk after,
    // which a fresh locked handle reports as `Locked`.
    assert!(observed_a_repair(Some(RecoveryRequired), Some(Locked)));

    // Still wedged, so nothing was finished.
    assert!(!observed_a_repair(
        Some(RecoveryRequired),
        Some(RecoveryRequired)
    ));

    // An observation that could not be taken proves nothing, and
    // "not `RecoveryRequired`" is exactly the true-but-meaningless claim
    // that would otherwise announce a repair on a still-wedged vault.
    assert!(!observed_a_repair(Some(RecoveryRequired), None));

    // Owner state that went missing or backwards is the opposite of a
    // repair, and `Unlocked` cannot come from a freshly locked handle.
    for after in [Absent, Prepared, Unlocked] {
        assert!(
            !observed_a_repair(Some(RecoveryRequired), Some(after)),
            "{after:?}"
        );
    }

    // Nothing to repair in the first place — every remaining `before`,
    // against every possible `after`, so the table above is total.
    for before in [
        None,
        Some(Absent),
        Some(Prepared),
        Some(Locked),
        Some(Unlocked),
    ] {
        for after in [
            None,
            Some(Absent),
            Some(Prepared),
            Some(Locked),
            Some(Unlocked),
            Some(RecoveryRequired),
        ] {
            assert!(!observed_a_repair(before, after), "{before:?} {after:?}");
        }
    }
}

#[test]
fn an_ordinary_command_finishes_an_interrupted_publication_and_says_so() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"recovery correct horse battery staple".to_vec();
    let item = vault_with_one_login(&paths, &passphrase);
    wedge_by_an_interrupted_publication(&paths, &passphrase);

    // Before VLT-PM42 this was exit 2, `vault-pm: invalid command`, for
    // every command that opens the vault, forever.
    let list_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let listed = run(["item", "list"], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert!(listed.stdout().contains(&item), "{listed:?}");
    assert_eq!(listed.stderr(), RECOVERY_NOTICE, "{listed:?}");

    // The repair happened once. The next command finds an ordinary vault
    // and says nothing.
    let again_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let again = run(["item", "list"], &again_host);
    assert_eq!(again.exit_code(), ExitCode::Success, "{again:?}");
    assert!(again.stderr().is_empty(), "{again:?}");

    // And the vault is ordinary in the only sense that matters: it still
    // takes writes, and its whole audit chain still verifies.
    // A distinct entropy seed, because this host's randomness is
    // deterministic and reusing the fixture's would mint the identifiers
    // the first note already owns.
    let add_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone(), b"second note body".to_vec()],
        ["Second note".to_owned()],
        29,
    );
    let added = run(["item", "add", "secure-note"], &add_host);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    let verify_host = TestHost::new(paths, [passphrase]);
    let verified = run(["audit", "verify"], &verify_host);
    assert_eq!(verified.exit_code(), ExitCode::Success, "{verified:?}");
}

#[test]
fn the_read_only_diagnostics_report_a_wedged_vault_without_repairing_it() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"diagnostic correct horse battery staple".to_vec();
    vault_with_one_login(&paths, &passphrase);
    wedge_by_an_interrupted_publication(&paths, &passphrase);

    // `status` and `doctor` answer without a passphrase, and leave the
    // vault exactly as wedged as they found it — the property a person
    // restoring a pre-mutation backup depends on.
    for _ in 0..2 {
        let status = run(["status"], &TestHost::new(paths.clone(), []));
        assert_eq!(status.stdout(), "Status: recovery_required\n", "{status:?}");
        assert!(status.stderr().is_empty(), "{status:?}");

        let doctor = run(["doctor"], &TestHost::new(paths.clone(), []));
        assert_eq!(doctor.exit_code(), ExitCode::Conflict, "{doctor:?}");
        assert_eq!(doctor.stdout(), "Doctor: recovery_required\n");
        assert!(doctor.stderr().is_empty(), "{doctor:?}");
    }

    // `--unlock` does not turn a diagnostic into a repair. It collects no
    // passphrase — the host below would panic if asked for one — and it
    // now reports the state instead of inheriting the refused open's
    // misleading exit 2 `invalid command`.
    let unlock_doctor = run(["doctor", "--unlock"], &TestHost::new(paths.clone(), []));
    assert_eq!(
        unlock_doctor.exit_code(),
        ExitCode::Conflict,
        "{unlock_doctor:?}"
    );
    assert_eq!(unlock_doctor.stdout(), "Doctor: recovery_required\n");
    assert!(unlock_doctor.stderr().is_empty(), "{unlock_doctor:?}");

    // Still wedged, so the repair below is this test's, not a diagnostic's.
    let recover_host = TestHost::new(paths.clone(), [passphrase]);
    let recovered = run(["item", "list"], &recover_host);
    assert_eq!(recovered.exit_code(), ExitCode::Success, "{recovered:?}");
    assert_eq!(recovered.stderr(), RECOVERY_NOTICE, "{recovered:?}");
}

#[test]
fn init_finishes_an_interrupted_publication_instead_of_refusing_it() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"resume correct horse battery staple".to_vec();
    vault_with_one_login(&paths, &passphrase);
    wedge_by_an_interrupted_publication(&paths, &passphrase);

    // `init` is what a stuck person retries. It used to answer the
    // conflict class; it now finishes what was interrupted.
    let resume_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let resumed = run(["init"], &resume_host);
    assert_eq!(resumed.exit_code(), ExitCode::Success, "{resumed:?}");
    assert_eq!(resumed.stdout(), "Vault recovered.\n");
    assert_eq!(resumed.stderr(), RECOVERY_NOTICE, "{resumed:?}");

    assert_eq!(
        run(["status"], &TestHost::new(paths.clone(), [])).stdout(),
        "Status: locked\n"
    );
    // A healthy vault is still refused, so the repair is the only thing
    // this path learned to do.
    let repeat = run(["init"], &TestHost::new(paths, [passphrase]));
    assert_eq!(repeat.exit_code(), ExitCode::InvalidInput, "{repeat:?}");
    assert_eq!(repeat.stderr(), "vault-pm: already initialized\n");
}

#[test]
fn a_wrong_passphrase_leaves_a_wedged_vault_wedged() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"closed correct horse battery staple".to_vec();
    vault_with_one_login(&paths, &passphrase);
    wedge_by_an_interrupted_publication(&paths, &passphrase);

    // Recovery authenticates before it publishes, so a wrong secret buys
    // nothing and destroys nothing.
    let wrong_host = TestHost::new(paths.clone(), [b"not the passphrase".to_vec()]);
    let refused = run(["item", "list"], &wrong_host);
    assert_eq!(refused.exit_code(), ExitCode::Locked, "{refused:?}");
    assert_eq!(refused.stderr(), "vault-pm: authentication required\n");
    assert_eq!(
        run(["status"], &TestHost::new(paths.clone(), [])).stdout(),
        "Status: recovery_required\n"
    );

    let right_host = TestHost::new(paths, [passphrase]);
    let recovered = run(["item", "list"], &right_host);
    assert_eq!(recovered.exit_code(), ExitCode::Success, "{recovered:?}");
}

#[test]
fn a_recovering_command_that_then_fails_still_reports_the_repair() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"partial correct horse battery staple".to_vec();
    vault_with_one_login(&paths, &passphrase);
    wedge_by_an_interrupted_publication(&paths, &passphrase);

    // The repair is worth saying even when the verb that triggered it went
    // on to report something else, and the verb keeps its own exit class.
    let host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let missing_id = ItemId::new([0x55; 16]).to_user_string();
    let missing = run(["item", "show", missing_id.as_str()], &host);
    assert_eq!(missing.exit_code(), ExitCode::NotFound, "{missing:?}");
    assert_eq!(
        missing.stderr(),
        format!("{RECOVERY_NOTICE}vault-pm: not found\n"),
    );
    assert_eq!(
        run(["status"], &TestHost::new(paths, [])).stdout(),
        "Status: locked\n"
    );
}

#[test]
fn a_portable_export_finishes_an_interrupted_publication_first() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"export correct horse battery staple".to_vec();
    vault_with_one_login(&paths, &passphrase);
    wedge_by_an_interrupted_publication(&paths, &passphrase);

    let destination = root.0.join("recovered-export.vpm");
    let export_host = TestHost::new(
        paths.clone(),
        [passphrase, b"distinct export passphrase".to_vec()],
    );
    let exported = run(
        ["export", destination.to_str().expect("UTF-8 path")],
        &export_host,
    );
    assert_eq!(exported.exit_code(), ExitCode::Success, "{exported:?}");
    assert_eq!(exported.stderr(), RECOVERY_NOTICE, "{exported:?}");
    assert!(destination.exists());
    assert_eq!(
        run(["status"], &TestHost::new(paths, [])).stdout(),
        "Status: locked\n"
    );
}

#[test]
fn help_has_no_host_side_effects() {
    let root = TestRoot::new();
    let host = TestHost::new(root.paths(), []);
    let output = run(["--help"], &host);
    assert_eq!(output.exit_code(), ExitCode::Success);
    assert_eq!(output.stdout(), USAGE);
    assert!(!root.0.join("config").exists());
}

/// Recursively collect every encrypted repository object as `(path, bytes)`.
///
/// VLT-PM43 §7 gate 1. The rotation claim is not "the same number of
/// objects survived" but "not one byte of any of them changed", so the
/// comparison is over the whole tree.
fn object_tree(root: &std::path::Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut tree = BTreeMap::new();
    let Ok(entries) = fs::read_dir(root) else {
        return tree;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            tree.extend(object_tree(&path));
        } else if let Ok(bytes) = fs::read(&path) {
            tree.insert(path, bytes);
        }
    }
    tree
}

#[test]
fn passphrase_rotate_parser_takes_one_verb_and_no_arguments() {
    for arguments in [
        vec!["passphrase"],
        vec!["passphrase", "change"],
        vec!["passphrase", "rotate", "extra"],
        vec!["passphrase", "rotate", "--force"],
    ] {
        let root = TestRoot::new();
        let host = TestHost::new(root.paths(), []);
        assert_eq!(
            run(arguments.clone(), &host).exit_code(),
            ExitCode::InvalidInput,
            "{arguments:?}"
        );
    }
    assert!(USAGE.contains("passphrase rotate"));
}

#[test]
fn agent_grammar_parses_every_documented_verb() {
    assert_eq!(
        parse(["agent", "start"]),
        default_invocation(Command::AgentStart)
    );
    assert_eq!(
        parse(["agent", "stop"]),
        default_invocation(Command::AgentStop)
    );
    assert_eq!(
        parse(["agent", "status"]),
        default_invocation(Command::AgentStatus { json: false })
    );
    assert_eq!(
        parse(["agent", "status", "--json"]),
        default_invocation(Command::AgentStatus { json: true })
    );
    assert_eq!(
        parse(["agent", "unlock"]),
        default_invocation(Command::AgentUnlock)
    );
    assert_eq!(
        parse(["agent", "lock"]),
        default_invocation(Command::AgentLock)
    );
    assert_eq!(
        parse(["agent", "run-foreground"]),
        default_invocation(Command::AgentRunForeground)
    );
    assert_eq!(
        parse(["--vault", "personal", "agent", "unlock"]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("personal").unwrap()),
            command: Command::AgentUnlock,
        })
    );
    assert_eq!(
        parse(["--vault", "personal", "agent", "lock"]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("personal").unwrap()),
            command: Command::AgentLock,
        })
    );
    for arguments in [
        vec!["agent"],
        vec!["agent", "unknown-verb"],
        vec!["agent", "start", "extra"],
        vec!["agent", "status", "--bogus"],
        vec!["agent", "unlock", "extra"],
    ] {
        assert_eq!(
            parse(arguments.clone()),
            Err(CliFailure::InvalidCommand),
            "{arguments:?}"
        );
    }
    assert!(USAGE.contains("agent start"));
    assert!(USAGE.contains("agent stop"));
    assert!(USAGE.contains("agent status"));
    assert!(USAGE.contains("agent unlock"));
    assert!(USAGE.contains("agent lock"));
    assert!(USAGE.contains("agent run-foreground"));
}

/// `agent start`, `agent stop`, and `agent run-foreground` act on the
/// agent process itself, not one vault, so a `--vault` selector is a
/// statement with no referent — the same rule VLT-PM44 §2.2 and
/// VLT-PM46 §2.1 apply to `password generate` and `clipboard clear`.
/// `agent unlock` and `agent lock` are vault-scoped and must accept one.
#[test]
fn agent_lifecycle_verbs_refuse_a_vault_selector_but_unlock_and_lock_accept_one() {
    for refused in [
        vec!["--vault", "personal", "agent", "start"],
        vec!["--vault", "personal", "agent", "stop"],
        vec!["--vault", "personal", "agent", "run-foreground"],
    ] {
        assert_eq!(
            parse(refused.clone()),
            Err(CliFailure::InvalidCommand),
            "{refused:?}"
        );
    }
    for accepted in [
        vec!["--vault", "personal", "agent", "unlock"],
        vec!["--vault", "personal", "agent", "lock"],
        vec!["--vault", "personal", "agent", "status"],
    ] {
        assert!(parse(accepted.clone()).is_ok(), "{accepted:?}");
    }
}

/// The measurement §14.8 actually asks for, at the composition root.
///
/// Every CLI vault is audit-first from generation zero (VLT-PM21), so there
/// is no such thing here as a rotation with a zero repository footprint:
/// the ceremony publishes its own audit-only commit, and that commit is
/// three new objects. The honest statement of "without re-encrypting every
/// item body" is therefore *append-only*: every object that existed before
/// the rotation is still present and byte-for-byte unchanged.
///
/// That is not a weaker claim than it sounds. Re-encrypting a body would
/// necessarily change an existing object's bytes or replace it with a new
/// identity, and either would fail the loop below. The stricter
/// "not one write at all" form of the claim is measured on a pre-audit
/// vault by `vault-pm-application`'s `rotation_rewraps_the_root_key_and_
/// writes_no_repository_object`, which watches the object store's complete
/// change feed.
#[test]
fn rotation_leaves_every_encrypted_object_byte_identical() {
    let root = TestRoot::new();
    let paths = root.paths();
    let old = b"cli rotation original passphrase".to_vec();
    let new = b"cli rotation replacement passphrase".to_vec();

    let init_host = TestHost::new(paths.clone(), [old.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    let add_host = TestHost::with_texts(
        paths.clone(),
        [
            old.clone(),
            b"rotation item password".to_vec(),
            b"rotation item notes".to_vec(),
        ],
        [
            "Rotation Fixture".to_owned(),
            "person@example.test".to_owned(),
            "1".to_owned(),
            "https://rotation.example.test".to_owned(),
        ],
    );
    assert_eq!(
        run(["item", "add", "login"], &add_host).exit_code(),
        ExitCode::Success
    );

    let before = object_tree(paths.object_root());
    assert!(!before.is_empty(), "the fixture must have written objects");

    let rotate_host = TestHost::new(paths.clone(), [old.clone(), new.clone()]);
    let rotated = run(["passphrase", "rotate"], &rotate_host);
    assert_eq!(rotated.exit_code(), ExitCode::Success, "{rotated:?}");
    assert_eq!(rotated.stdout(), "Vault passphrase rotated.\n");
    assert!(rotated.stderr().is_empty());

    // Every object that existed before the rotation is still there, and
    // every one of them is byte-for-byte what it was. The rotation only
    // *appends*, and what it appends is its own audit-only commit -- see
    // the doc comment above for why appending is the honest ceiling here.
    let after = object_tree(paths.object_root());
    for (path, bytes) in &before {
        assert_eq!(after.get(path), Some(bytes), "{path:?} changed");
    }
    assert!(after.len() > before.len());

    // The old passphrase is refused, the new one lists the same item, and
    // neither passphrase is anywhere in the tree.
    let stale_host = TestHost::new(paths.clone(), [old.clone()]);
    assert_eq!(
        run(["item", "list"], &stale_host).exit_code(),
        ExitCode::Locked
    );
    let fresh_host = TestHost::new(paths.clone(), [new]);
    let listed = run(["item", "list"], &fresh_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert!(listed.stdout().contains("Rotation Fixture"));
    assert!(!object_tree(&root.0)
        .values()
        .any(|bytes| bytes.windows(old.len()).any(|window| window == old)));
}

#[test]
fn a_wrong_current_passphrase_rotates_nothing() {
    let root = TestRoot::new();
    let paths = root.paths();
    let old = b"cli rotation refusal passphrase".to_vec();

    let init_host = TestHost::new(paths.clone(), [old.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    let before = object_tree(&root.0);

    let rotate_host = TestHost::new(
        paths.clone(),
        [
            b"not the current passphrase".to_vec(),
            b"a replacement nobody will ever need".to_vec(),
        ],
    );
    let refused = run(["passphrase", "rotate"], &rotate_host);
    assert_eq!(refused.exit_code(), ExitCode::Locked, "{refused:?}");
    assert!(refused.stdout().is_empty());

    // Nothing durable moved, and the original passphrase still works.
    assert_eq!(object_tree(&root.0), before);
    let still_open = TestHost::new(paths, [old]);
    assert_eq!(
        run(["item", "list"], &still_open).exit_code(),
        ExitCode::Success
    );
}

#[test]
fn a_mismatched_new_passphrase_is_refused_before_anything_rotates() {
    let root = TestRoot::new();
    let paths = root.paths();
    let old = b"cli rotation confirm passphrase".to_vec();

    let init_host = TestHost::new(paths.clone(), [old.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    assert_eq!(
        run(
            ["audit", "enable"],
            &TestHost::new(paths.clone(), [old.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );
    let before = object_tree(paths.object_root());

    // The host is asked for the new passphrase and cannot supply one, which
    // is the same boundary a confirmation mismatch reaches.
    let rotate_host = TestHost::new(paths.clone(), [old.clone()]);
    let refused = run(["passphrase", "rotate"], &rotate_host);
    assert_eq!(refused.exit_code(), ExitCode::Provider, "{refused:?}");

    // The failed attempt is durable — the audit epoch grew — but no wrap
    // moved, so the current passphrase is still the current passphrase.
    assert_ne!(object_tree(paths.object_root()), before);
    let audit_host = TestHost::new(paths.clone(), [old.clone()]);
    let listed = run(["audit", "list"], &audit_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert!(listed
        .stdout()
        .contains("action=passphrase_rotate\toutcome=failed"));
    assert_eq!(
        run(["item", "list"], &TestHost::new(paths, [old])).exit_code(),
        ExitCode::Success
    );
}

#[test]
fn an_audited_rotation_records_the_event_before_the_wrap_moves() {
    let root = TestRoot::new();
    let paths = root.paths();
    let old = b"cli audited rotation passphrase".to_vec();
    let new = b"cli audited rotation replacement".to_vec();

    let init_host = TestHost::new(paths.clone(), [old.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    assert_eq!(
        run(
            ["audit", "enable"],
            &TestHost::new(paths.clone(), [old.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );

    let rotate_host = TestHost::new(paths.clone(), [old.clone(), new.clone()]);
    assert_eq!(
        run(["passphrase", "rotate"], &rotate_host).exit_code(),
        ExitCode::Success
    );

    // The event is readable only under the new passphrase, which is itself
    // proof that the event was durable before the wrap moved: an audit
    // chain the rotation did not carry forward would not verify.
    let audit_host = TestHost::new(paths.clone(), [new.clone()]);
    let listed = run(["audit", "list"], &audit_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert!(listed
        .stdout()
        .contains("action=passphrase_rotate\toutcome=succeeded"));
    let verified = run(["audit", "verify"], &TestHost::new(paths, [new]));
    assert_eq!(verified.exit_code(), ExitCode::Success, "{verified:?}");
}

/// A scripted stand-in for the controlling terminal a real session reads.
///
/// It answers command lines from a queue and records what the shell chose
/// to render, so a test can assert on the exact transcript a user would
/// have seen. An exhausted queue reports end of input, which is how a
/// scripted session ends without an explicit `exit`.
struct ScriptedTerminal<'host> {
    lines: Mutex<VecDeque<String>>,
    rendered: Mutex<Vec<CliOutput>>,
    readable: bool,
    /// Host whose clock advances while this terminal waits for input.
    idle_host: Option<&'host TestHost>,
    /// Milliseconds each blocked read consumes.
    idle_ms: u64,
}

impl<'host> ScriptedTerminal<'host> {
    fn new(lines: impl IntoIterator<Item = &'static str>) -> Self {
        Self {
            lines: Mutex::new(lines.into_iter().map(str::to_owned).collect()),
            rendered: Mutex::new(Vec::new()),
            readable: true,
            idle_host: None,
            idle_ms: 0,
        }
    }

    /// A terminal scripted with lines built at run time.
    ///
    /// `new` takes `&'static str` because almost every scripted line is a
    /// literal. A command line naming an item selector cannot be, because
    /// the selector is minted by the `item add` that precedes it.
    fn owned(lines: impl IntoIterator<Item = String>) -> Self {
        Self {
            lines: Mutex::new(lines.into_iter().collect()),
            rendered: Mutex::new(Vec::new()),
            readable: true,
            idle_host: None,
            idle_ms: 0,
        }
    }

    /// A terminal whose user takes `idle_ms` to type each line.
    fn idle(
        lines: impl IntoIterator<Item = &'static str>,
        host: &'host TestHost,
        idle_ms: u64,
    ) -> Self {
        Self {
            idle_host: Some(host),
            idle_ms,
            ..Self::new(lines)
        }
    }

    /// A terminal that cannot be read at all, as when `/dev/tty` is absent.
    fn unreadable() -> Self {
        Self {
            lines: Mutex::new(VecDeque::new()),
            rendered: Mutex::new(Vec::new()),
            readable: false,
            idle_host: None,
            idle_ms: 0,
        }
    }

    fn transcript(&self) -> String {
        self.rendered
            .lock()
            .unwrap()
            .iter()
            .map(|output| format!("{}{}", output.stdout(), output.stderr()))
            .collect()
    }

    fn exit_codes(&self) -> Vec<ExitCode> {
        self.rendered
            .lock()
            .unwrap()
            .iter()
            .map(CliOutput::exit_code)
            .collect()
    }
}

impl ShellTerminal for ScriptedTerminal<'_> {
    fn read_command_line(&self) -> Result<Option<Zeroizing<String>>, HostError> {
        if !self.readable {
            return Err(HostError::Unavailable);
        }
        // A real terminal read blocks for as long as nobody types, so the
        // scripted one models wall time passing *inside* the read rather
        // than only between commands.
        if let Some(host) = self.idle_host {
            host.advance_clock(self.idle_ms);
        }
        Ok(self.lines.lock().unwrap().pop_front().map(Zeroizing::new))
    }

    fn write_output(&self, output: &CliOutput) -> Result<(), HostError> {
        self.rendered.lock().unwrap().push(output.clone());
        Ok(())
    }
}

/// Initialize a vault and return its host root, ready for a shell session.
fn initialized_shell_root() -> TestRoot {
    let root = TestRoot::new();
    let init_host = TestHost::new(root.paths(), [b"shell session passphrase".to_vec()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    root
}

#[test]
fn shell_grammar_accepts_only_a_bare_verb() {
    assert_eq!(parse(["shell"]), default_invocation(Command::Shell));
    assert_eq!(
        parse(["--vault", "personal", "shell"]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("personal").unwrap()),
            command: Command::Shell,
        })
    );
    for arguments in [
        vec!["shell", "--json"],
        vec!["shell", "item", "list"],
        vec!["shell", "--passphrase", "secret"],
    ] {
        assert_eq!(
            parse(arguments.clone()),
            Err(CliFailure::InvalidCommand),
            "{arguments:?}"
        );
    }
    assert!(USAGE.contains("vault-pm [--vault NAME] shell\n"));
    // Dispatch repeats this refusal rather than trusting classification,
    // because a delegated `shell` would recurse over the real terminal.
    for refused in ["init", "vault", "shell", "agent", "--vault"] {
        assert!(shell::is_refused(refused), "{refused}");
    }
    for delegated in ["item", "status", "search", "conflict", "audit"] {
        assert!(!shell::is_refused(delegated), "{delegated}");
    }
}

#[test]
fn shell_unlocks_once_for_many_commands() {
    let root = initialized_shell_root();
    // Exactly one passphrase is scripted for three authenticated commands.
    let host = TestHost::new(root.paths(), [b"shell session passphrase".to_vec()]);
    let terminal = ScriptedTerminal::new(["item list", "status", "item list", "exit"]);
    let output = run_with_terminal(["shell"], &host, &terminal);

    assert_eq!(output.exit_code(), ExitCode::Success);
    assert_eq!(output.stdout(), "");
    assert_eq!(output.stderr(), "");
    assert_eq!(host.remaining_secrets(), 0);
    // `status` still reports `locked`, and that is correct rather than a
    // gap: it projects durable owner state, and between commands the vault
    // really is locked. The session retains an authenticator, not an
    // unlocked vault, so nothing about the stored state has changed.
    assert_eq!(
        terminal.transcript(),
        "No items.\nStatus: locked\nNo items.\n"
    );
    assert_eq!(
        terminal.exit_codes(),
        [ExitCode::Success, ExitCode::Success, ExitCode::Success]
    );
}

#[test]
fn shell_lock_forces_the_next_command_to_reauthenticate() {
    let root = initialized_shell_root();
    let host = TestHost::new(
        root.paths(),
        [
            b"shell session passphrase".to_vec(),
            b"shell session passphrase".to_vec(),
        ],
    );
    let terminal = ScriptedTerminal::new(["item list", "lock", "item list", "quit"]);
    let output = run_with_terminal(["shell"], &host, &terminal);

    assert_eq!(output.exit_code(), ExitCode::Success);
    // Both scripted passphrases were consumed: one before `lock`, one after.
    assert_eq!(host.remaining_secrets(), 0);
    assert_eq!(terminal.transcript(), "No items.\nLocked.\nNo items.\n");
}

#[test]
fn shell_ends_on_end_of_input_without_an_explicit_verb() {
    let root = initialized_shell_root();
    let host = TestHost::new(root.paths(), [b"shell session passphrase".to_vec()]);
    let terminal = ScriptedTerminal::new(["item list"]);
    let output = run_with_terminal(["shell"], &host, &terminal);
    assert_eq!(output.exit_code(), ExitCode::Success);
    assert_eq!(terminal.transcript(), "No items.\n");
}

#[test]
fn shell_wipes_the_authenticator_after_a_rejected_attempt() {
    let root = initialized_shell_root();
    let host = TestHost::new(
        root.paths(),
        [
            b"wrong passphrase".to_vec(),
            b"shell session passphrase".to_vec(),
        ],
    );
    let terminal = ScriptedTerminal::new(["item list", "item list", "exit"]);
    let output = run_with_terminal(["shell"], &host, &terminal);

    assert_eq!(output.exit_code(), ExitCode::Success);
    // A rejected passphrase is not retained, so the second command asks
    // again and succeeds instead of failing forever.
    assert_eq!(host.remaining_secrets(), 0);
    assert_eq!(
        terminal.exit_codes(),
        [ExitCode::Locked, ExitCode::Success],
        "{}",
        terminal.transcript()
    );
    assert_eq!(
        terminal.transcript(),
        "vault-pm: authentication required\nNo items.\n"
    );
}

#[test]
fn shell_reauthenticates_after_the_configured_idle_bound() {
    let root = initialized_shell_root();
    // Each clock reading advances 400 seconds, so the 300-second default
    // auto-lock bound has always elapsed by the next command boundary.
    let host = TestHost::with_clock_step(
        root.paths(),
        [
            b"shell session passphrase".to_vec(),
            b"shell session passphrase".to_vec(),
        ],
        400_000,
    );
    let terminal = ScriptedTerminal::new(["item list", "item list", "exit"]);
    let output = run_with_terminal(["shell"], &host, &terminal);

    assert_eq!(output.exit_code(), ExitCode::Success);
    assert_eq!(host.remaining_secrets(), 0);
    assert_eq!(terminal.transcript(), "No items.\nNo items.\n");
}

#[test]
fn shell_reauthenticates_when_the_wait_at_the_prompt_exceeds_the_bound() {
    let root = initialized_shell_root();
    // The clock itself never moves when it is read; all the elapsed time
    // happens inside the blocked terminal read, which is where an
    // unattended session actually spends it. A bound checked only before
    // the prompt was printed would see zero elapsed time here and hand the
    // stale authenticator to the command an attacker typed.
    let host = TestHost::new(
        root.paths(),
        [
            b"shell session passphrase".to_vec(),
            b"shell session passphrase".to_vec(),
        ],
    );
    let terminal = ScriptedTerminal::idle(["item list", "item list", "exit"], &host, 400_000);
    let output = run_with_terminal(["shell"], &host, &terminal);

    assert_eq!(output.exit_code(), ExitCode::Success);
    assert_eq!(host.remaining_secrets(), 0);
    assert_eq!(terminal.transcript(), "No items.\nNo items.\n");
}

#[test]
fn shell_refuses_lifecycle_and_reselection_verbs() {
    let root = initialized_shell_root();
    let host = TestHost::new(root.paths(), []);
    let terminal = ScriptedTerminal::new([
        "init",
        "vault create work",
        "shell",
        // VLT-PM43 §3.1. A session's premise is that the authenticator it
        // collected once still opens the vault, and a rotation is exactly
        // the event that makes that false.
        "passphrase rotate",
        // VLT-PM48 §6. `agent` is refused wholesale, including its
        // vault-scoped verbs: `agent run-foreground` inline would block
        // this very prompt forever, the same mistake a nested `shell`
        // would be, and one rule for the whole noun is simpler than one
        // that allows some of its verbs and not others.
        "agent unlock",
        "--vault work item list",
        "\"unterminated",
        "a b c d e f g h i",
        "exit",
    ]);
    let output = run_with_terminal(["shell"], &host, &terminal);

    assert_eq!(output.exit_code(), ExitCode::Success);
    assert_eq!(terminal.exit_codes(), [ExitCode::InvalidInput; 8]);
    assert_eq!(
        terminal.transcript(),
        "vault-pm: invalid command\n".repeat(8)
    );
    // No passphrase was ever collected, so nothing was retained to wipe.
    assert_eq!(host.remaining_secrets(), 0);
}

#[test]
fn shell_help_and_blank_lines_need_no_authentication() {
    let root = initialized_shell_root();
    let host = TestHost::new(root.paths(), []);
    let terminal = ScriptedTerminal::new(["", "   ", "help", "exit"]);
    let output = run_with_terminal(["shell"], &host, &terminal);

    assert_eq!(output.exit_code(), ExitCode::Success);
    let transcript = terminal.transcript();
    assert!(transcript.starts_with("Shell:\n  lock "));
    assert!(transcript.contains("  exit    end the session"));
    assert!(transcript.ends_with(USAGE));
    assert_eq!(terminal.exit_codes(), [ExitCode::Success]);
}

#[test]
fn shell_refuses_to_start_without_configuration_or_a_terminal() {
    let empty = TestRoot::new();
    let unconfigured = TestHost::new(empty.paths(), []);
    let unconfigured_output = run_with_terminal(
        ["shell"],
        &unconfigured,
        &ScriptedTerminal::new(["item list"]),
    );
    assert_eq!(unconfigured_output.exit_code(), ExitCode::InvalidInput);
    assert_eq!(unconfigured_output.stderr(), "vault-pm: invalid command\n");

    let root = initialized_shell_root();
    let host = TestHost::new(root.paths(), []);
    let missing_vault = run_with_terminal(
        ["--vault", "absent", "shell"],
        &host,
        &ScriptedTerminal::new([]),
    );
    assert_eq!(missing_vault.exit_code(), ExitCode::NotFound);

    let unreadable = ScriptedTerminal::unreadable();
    let no_terminal = run_with_terminal(["shell"], &host, &unreadable);
    assert_eq!(no_terminal.exit_code(), ExitCode::Provider);
    assert_eq!(no_terminal.stderr(), "vault-pm: storage unavailable\n");
    assert!(unreadable.transcript().is_empty());
}

#[test]
fn shell_tokenizer_is_closed_and_quote_aware() {
    assert_eq!(
        shell::tokenize("item show ABC").unwrap(),
        ["item", "show", "ABC"]
    );
    assert_eq!(
        shell::tokenize("  item \t list  ").unwrap(),
        ["item", "list"]
    );
    assert_eq!(
        shell::tokenize("search \"two words\"").unwrap(),
        ["search", "two words"]
    );
    assert_eq!(shell::tokenize("search \"\"").unwrap(), ["search", ""]);
    assert!(shell::tokenize("").unwrap().is_empty());
    for rejected in [
        "search \"unterminated",
        "search \"a\"b",
        "one two three four five six seven eight nine",
    ] {
        assert_eq!(
            shell::tokenize(rejected),
            Err(CliFailure::InvalidCommand),
            "{rejected}"
        );
    }
}

#[test]
fn shell_idle_bound_fails_closed_on_an_unusable_clock() {
    let root = TestRoot::new();
    let host = TestHost::new(root.paths(), [b"retained value".to_vec()]);
    let session = shell::ShellSession::new(300_000);
    assert_eq!(&*session.authenticator(&host).unwrap(), b"retained value");
    assert_eq!(format!("{session:?}"), "ShellSession(<retained>)");

    // Wall time is advisory, not monotonic. A backwards step must expire the
    // authenticator rather than report zero elapsed time forever.
    host.rewind_clock(1);
    session.enforce_idle_bound(&host);
    assert_eq!(format!("{session:?}"), "ShellSession(<locked>)");

    // A forward step inside the bound retains it; past the bound expires it.
    assert!(session.authenticator(&host).is_err());
    let host = TestHost::new(root.paths(), [b"retained value".to_vec()]);
    let session = shell::ShellSession::new(300_000);
    session.authenticator(&host).unwrap();
    host.advance_clock(299_999);
    session.enforce_idle_bound(&host);
    assert_eq!(format!("{session:?}"), "ShellSession(<retained>)");
    host.advance_clock(1);
    session.enforce_idle_bound(&host);
    assert_eq!(format!("{session:?}"), "ShellSession(<locked>)");
}

/// A host whose every answer names the method that produced it.
///
/// The point is to make a mis-wired delegation impossible to miss. The
/// session host forwards roughly fifty [`CliHost`] methods by hand, and the
/// dangerous failure is not a missing method — that would not compile — but
/// a copy-paste swap between two methods with the same signature, say
/// `read_card_cvv` answering with the card number. Because each answer here
/// is its own method's name, any such swap shows up as a wrong value rather
/// than as silently plausible output.
struct EchoingHost {
    paths: LocalVaultPaths,
    calls: Mutex<Vec<&'static str>>,
}

/// Implement the `CliHost` methods whose answer is just a bounded string.
macro_rules! echoing_text {
    ($($method:ident),* $(,)?) => {
        $(
            fn $method(&self) -> Result<Zeroizing<String>, HostError> {
                Ok(self.echo(stringify!($method)))
            }
        )*
    };
}

/// Implement the `CliHost` methods whose answer is an optional string.
macro_rules! echoing_optional_text {
    ($($method:ident),* $(,)?) => {
        $(
            fn $method(&self) -> Result<Option<Zeroizing<String>>, HostError> {
                Ok(Some(self.echo(stringify!($method))))
            }
        )*
    };
}

/// Implement the `CliHost` methods whose answer is owned secret bytes.
macro_rules! echoing_secret {
    ($($method:ident),* $(,)?) => {
        $(
            fn $method(&self) -> Result<Zeroizing<Vec<u8>>, HostError> {
                Ok(Zeroizing::new(stringify!($method).as_bytes().to_vec()))
            }
        )*
    };
}

impl EchoingHost {
    fn new(paths: LocalVaultPaths) -> Self {
        Self {
            paths,
            calls: Mutex::new(Vec::new()),
        }
    }

    fn echo(&self, method: &'static str) -> Zeroizing<String> {
        Zeroizing::new(method.to_owned())
    }

    fn record(&self, method: &'static str) {
        self.calls.lock().unwrap().push(method);
    }

    fn calls(&self) -> Vec<&'static str> {
        self.calls.lock().unwrap().clone()
    }
}

impl CliHost for EchoingHost {
    echoing_text!(
        read_login_title,
        read_login_username,
        read_login_url_count,
        read_login_url,
        read_login_password,
        read_secure_note_title,
        read_secure_note_body,
        read_card_title,
        read_card_holder,
        read_card_number,
        read_card_expiry_month,
        read_card_expiry_year,
        read_card_cvv,
        read_api_key_label,
        read_api_key_service,
        read_api_key_token,
        read_api_key_scopes,
        read_api_key_expiry,
        read_database_label,
        read_database_engine,
        read_database_host,
        read_database_port,
        read_database_username,
        read_database_password,
        read_totp_label,
        read_totp_secret,
        read_totp_algorithm,
        read_totp_digits,
        read_totp_period,
        read_opaque_payload,
    );
    echoing_optional_text!(
        read_login_notes,
        read_card_billing_postal_code,
        read_database_name,
        read_totp_issuer,
    );
    echoing_secret!(
        read_new_passphrase,
        read_existing_passphrase,
        read_export_passphrase,
        read_import_passphrase,
    );

    fn paths(&self) -> Result<LocalVaultPaths, HostError> {
        self.record("paths");
        Ok(self.paths.clone())
    }

    fn confirm_secret_reveal(&self) -> Result<bool, HostError> {
        self.record("confirm_secret_reveal");
        Ok(true)
    }

    fn confirm_secret_copy(&self) -> Result<bool, HostError> {
        self.record("confirm_secret_copy");
        Ok(true)
    }

    fn write_revealed_text(&self, value: &str) -> Result<(), HostError> {
        assert_eq!(value, "revealed");
        self.record("write_revealed_text");
        Ok(())
    }

    fn ensure_clipboard_available(&self) -> Result<(), HostError> {
        self.record("ensure_clipboard_available");
        Ok(())
    }

    fn copy_revealed_text(
        &self,
        value: &str,
        clear_after_seconds: u32,
    ) -> Result<(), HostError> {
        assert_eq!(value, "revealed");
        assert_eq!(clear_after_seconds, DEFAULT_CLIPBOARD_CLEAR_SECONDS);
        self.record("copy_revealed_text");
        Ok(())
    }

    fn run_scheduled_clipboard_clear(&self) -> Result<(), HostError> {
        self.record("run_scheduled_clipboard_clear");
        Ok(())
    }

    fn write_portable_export(
        &self,
        destination: &Path,
        artifact: &[u8],
    ) -> Result<(), HostError> {
        assert_eq!(destination, Path::new("destination"));
        assert_eq!(artifact, b"artifact");
        self.record("write_portable_export");
        Ok(())
    }

    fn read_portable_export(&self, source: &Path) -> Result<Vec<u8>, HostError> {
        assert_eq!(source, Path::new("source"));
        self.record("read_portable_export");
        Ok(b"read_portable_export".to_vec())
    }

    fn read_attachment_source(&self, source: &Path) -> Result<Zeroizing<Vec<u8>>, HostError> {
        assert_eq!(source, Path::new("source"));
        self.record("read_attachment_source");
        Ok(Zeroizing::new(b"read_attachment_source".to_vec()))
    }

    fn read_external_import_source(
        &self,
        source: &Path,
    ) -> Result<Zeroizing<Vec<u8>>, HostError> {
        assert_eq!(source, Path::new("source"));
        self.record("read_external_import_source");
        Ok(Zeroizing::new(b"read_external_import_source".to_vec()))
    }

    fn write_attachment_export(
        &self,
        destination: &Path,
        contents: &[u8],
    ) -> Result<(), HostError> {
        assert_eq!(destination, Path::new("destination"));
        assert_eq!(contents, b"attachment");
        self.record("write_attachment_export");
        Ok(())
    }

    fn confirm_attachment_export(&self) -> Result<bool, HostError> {
        self.record("confirm_attachment_export");
        Ok(true)
    }

    fn fill_entropy(&self, output: &mut [u8]) -> Result<(), HostError> {
        self.record("fill_entropy");
        output.fill(0xa5);
        Ok(())
    }

    fn now_ms(&self) -> Result<u64, HostError> {
        self.record("now_ms");
        Ok(FIXED_TEST_TIME_MS)
    }

    fn generation_zero_kdf(&self) -> (u32, u32, u8) {
        self.record("generation_zero_kdf");
        (1, 2, 3)
    }

    fn portable_export_kdf(&self) -> (u32, u32, u8) {
        self.record("portable_export_kdf");
        (4, 5, 6)
    }

    fn portable_open_kdf(&self) -> (u32, u32, u8) {
        self.record("portable_open_kdf");
        (7, 8, 9)
    }
}

#[test]
fn shell_session_host_delegates_every_authority_except_the_unlock_prompt() {
    let root = TestRoot::new();
    let inner = EchoingHost::new(root.paths());
    let session = shell::ShellSession::new(300_000);
    let host = shell::SessionHost {
        inner: &inner,
        session: &session,
    };

    // Every echoed answer must arrive from the identically named method.
    macro_rules! assert_text {
        ($($method:ident),* $(,)?) => {
            $(assert_eq!(&*host.$method().unwrap(), stringify!($method));)*
        };
    }
    macro_rules! assert_optional_text {
        ($($method:ident),* $(,)?) => {
            $(assert_eq!(
                &*host.$method().unwrap().expect(stringify!($method)),
                stringify!($method)
            );)*
        };
    }
    assert_text!(
        read_login_title,
        read_login_username,
        read_login_url_count,
        read_login_url,
        read_login_password,
        read_secure_note_title,
        read_secure_note_body,
        read_card_title,
        read_card_holder,
        read_card_number,
        read_card_expiry_month,
        read_card_expiry_year,
        read_card_cvv,
        read_api_key_label,
        read_api_key_service,
        read_api_key_token,
        read_api_key_scopes,
        read_api_key_expiry,
        read_database_label,
        read_database_engine,
        read_database_host,
        read_database_port,
        read_database_username,
        read_database_password,
        read_totp_label,
        read_totp_secret,
        read_totp_algorithm,
        read_totp_digits,
        read_totp_period,
        read_opaque_payload,
    );
    assert_optional_text!(
        read_login_notes,
        read_card_billing_postal_code,
        read_database_name,
        read_totp_issuer,
    );
    assert_eq!(
        &*host.read_new_passphrase().unwrap(),
        b"read_new_passphrase"
    );
    assert_eq!(
        &*host.read_export_passphrase().unwrap(),
        b"read_export_passphrase"
    );
    assert_eq!(
        &*host.read_import_passphrase().unwrap(),
        b"read_import_passphrase"
    );
    assert_eq!(
        host.paths().unwrap().config_root(),
        root.paths().config_root()
    );
    assert!(host.confirm_secret_reveal().unwrap());
    host.write_revealed_text("revealed").unwrap();
    host.write_portable_export(Path::new("destination"), b"artifact")
        .unwrap();
    assert_eq!(
        host.read_portable_export(Path::new("source")).unwrap(),
        b"read_portable_export"
    );
    let mut entropy = [0_u8; 4];
    host.fill_entropy(&mut entropy).unwrap();
    assert_eq!(entropy, [0xa5; 4]);
    assert_eq!(host.now_ms().unwrap(), FIXED_TEST_TIME_MS);
    assert_eq!(host.generation_zero_kdf(), (1, 2, 3));
    assert_eq!(host.portable_export_kdf(), (4, 5, 6));
    assert_eq!(host.portable_open_kdf(), (7, 8, 9));
    assert_eq!(
        inner.calls(),
        [
            "paths",
            "confirm_secret_reveal",
            "write_revealed_text",
            "write_portable_export",
            "read_portable_export",
            "fill_entropy",
            "now_ms",
            "generation_zero_kdf",
            "portable_export_kdf",
            "portable_open_kdf",
        ]
    );

    // The unlock prompt is the one method that behaves differently: it is
    // collected once and then answered from the session.
    assert_eq!(
        &*host.read_existing_passphrase().unwrap(),
        b"read_existing_passphrase"
    );
    assert_eq!(format!("{session:?}"), "ShellSession(<retained>)");
    assert_eq!(
        &*host.read_existing_passphrase().unwrap(),
        b"read_existing_passphrase"
    );
}

#[test]
fn shell_session_debug_never_reveals_the_authenticator() {
    let session = shell::ShellSession::new(1_000);
    assert_eq!(format!("{session:?}"), "ShellSession(<locked>)");
    let host = TestHost::new(TestRoot::new().paths(), [b"retained value".to_vec()]);
    let collected = session.authenticator(&host).unwrap();
    assert_eq!(&*collected, b"retained value");
    assert_eq!(format!("{session:?}"), "ShellSession(<retained>)");
    // A second call reuses the retained value instead of consuming another.
    assert_eq!(&*session.authenticator(&host).unwrap(), b"retained value");
    assert_eq!(host.remaining_secrets(), 0);
    session.lock();
    assert_eq!(format!("{session:?}"), "ShellSession(<locked>)");
    assert!(matches!(
        session.authenticator(&host),
        Err(HostError::Unavailable)
    ));
}

/// Build the host a successful `password generate --reveal` needs: one
/// scripted `yes` for the confirmation, and nothing else.
fn confirming_host(root: &TestRoot, seed: u8) -> TestHost {
    TestHost::with_texts_and_entropy_seed(root.paths(), [], ["yes".to_owned()], seed)
}

#[test]
fn password_generate_parses_the_whole_documented_policy_surface() {
    assert_eq!(
        parse(["password", "generate", "--reveal"]),
        default_invocation(Command::PasswordGenerate {
            policy: PasswordPolicyV1::new(
                DEFAULT_PASSWORD_LENGTH,
                CharacterClassesV1::all(),
                false
            )
            .unwrap(),
            output: SecretOutputMode::Reveal,
        })
    );
    assert_eq!(
        parse(["password", "generate", "--copy"]),
        default_invocation(Command::PasswordGenerate {
            policy: PasswordPolicyV1::new(
                DEFAULT_PASSWORD_LENGTH,
                CharacterClassesV1::all(),
                false
            )
            .unwrap(),
            output: SecretOutputMode::Copy,
        })
    );
    // Flags compose, in any order, and each one narrows exactly one thing.
    let narrowed = parse([
        "password",
        "generate",
        "--exclude-ambiguous",
        "--length",
        "32",
        "--no-symbols",
        "--reveal",
        "--no-uppercase",
    ]);
    assert_eq!(
        narrowed,
        default_invocation(Command::PasswordGenerate {
            policy: PasswordPolicyV1::new(
                32,
                CharacterClassesV1 {
                    lowercase: true,
                    uppercase: false,
                    digits: true,
                    symbols: false,
                },
                true
            )
            .unwrap(),
            output: SecretOutputMode::Reveal,
        })
    );
    // Lowercase 25 + digits 8, with the ambiguous characters gone.
    let Ok(Invocation {
        command: Command::PasswordGenerate { policy, .. },
        ..
    }) = narrowed
    else {
        panic!("the narrowed policy must parse");
    };
    assert_eq!(policy.alphabet().len(), 33);
    assert_eq!(policy.length(), 32);
    for ambiguous in b"01IOl|" {
        assert!(!policy.alphabet().contains(ambiguous));
    }
}

#[test]
fn password_generate_refuses_an_under_strength_policy_with_its_own_message() {
    let root = TestRoot::new();
    for arguments in [
        // 12 characters over all 89 is 77.7 bits: one character short.
        vec!["password", "generate", "--length", "12", "--reveal"],
        // Lowercase only needs 18; 17 is 79.9 bits.
        vec![
            "password",
            "generate",
            "--length",
            "17",
            "--no-uppercase",
            "--no-digits",
            "--no-symbols",
            "--reveal",
        ],
        // A numeric PIN needs 25 digits to earn the name.
        vec![
            "password",
            "generate",
            "--length",
            "24",
            "--no-lowercase",
            "--no-uppercase",
            "--no-symbols",
            "--reveal",
        ],
    ] {
        let host = confirming_host(&root, 1);
        let refused = run(arguments.clone(), &host);
        assert_eq!(
            refused.exit_code(),
            ExitCode::InvalidInput,
            "{arguments:?} must be refused"
        );
        assert_eq!(
            refused.stderr(),
            "vault-pm: password policy below the minimum entropy floor\n"
        );
        assert!(refused.stdout().is_empty());
        // Refused before the confirmation prompt, so nothing was consumed
        // and nothing was minted.
        assert_eq!(host.revealed_count(), 0);
        assert_eq!(host.texts.lock().unwrap().len(), 1);
    }
    // And one character more is accepted in each case.
    for arguments in [
        vec!["password", "generate", "--length", "13", "--reveal"],
        vec![
            "password",
            "generate",
            "--length",
            "18",
            "--no-uppercase",
            "--no-digits",
            "--no-symbols",
            "--reveal",
        ],
        vec![
            "password",
            "generate",
            "--length",
            "25",
            "--no-lowercase",
            "--no-uppercase",
            "--no-symbols",
            "--reveal",
        ],
    ] {
        let host = confirming_host(&root, 1);
        let accepted = run(arguments.clone(), &host);
        assert_eq!(
            accepted.exit_code(),
            ExitCode::Success,
            "{arguments:?} must be accepted"
        );
        assert_eq!(host.revealed_count(), 1);
    }
}

#[test]
fn password_generate_delivers_only_through_the_terminal() {
    let root = TestRoot::new();
    let host = confirming_host(&root, 1);
    let generated = run(["password", "generate", "--reveal"], &host);

    assert_eq!(generated.exit_code(), ExitCode::Success, "{generated:?}");
    // The one secret this command produces never enters ordinary output.
    assert!(generated.stdout().is_empty());
    assert!(generated.stderr().is_empty());

    let revealed = host.revealed_only();
    assert_eq!(revealed.len(), DEFAULT_PASSWORD_LENGTH);
    let alphabet =
        PasswordPolicyV1::new(DEFAULT_PASSWORD_LENGTH, CharacterClassesV1::all(), false)
            .unwrap();
    for byte in &revealed {
        assert!(
            alphabet.alphabet().contains(byte),
            "{byte} is outside the selected alphabet"
        );
    }
    // Nothing about the request is echoed either.
    assert!(!generated.stdout().contains("24"));

    // The same host, driven again, produces the same value: the CLI adds no
    // randomness of its own on top of what the host supplied.
    let repeat_host = confirming_host(&root, 1);
    assert_eq!(
        run(["password", "generate", "--reveal"], &repeat_host).exit_code(),
        ExitCode::Success
    );
    assert_eq!(repeat_host.revealed_only(), revealed);

    // A different entropy source produces a different value, which is what
    // proves the randomness is actually reaching the sampler.
    let other_host = confirming_host(&root, 200);
    assert_eq!(
        run(["password", "generate", "--reveal"], &other_host).exit_code(),
        ExitCode::Success
    );
    assert_ne!(other_host.revealed_only(), revealed);
}

#[test]
fn password_generate_honours_a_narrowed_alphabet() {
    let root = TestRoot::new();
    let host = confirming_host(&root, 3);
    let generated = run(
        [
            "password",
            "generate",
            "--length",
            "40",
            "--no-symbols",
            "--exclude-ambiguous",
            "--reveal",
        ],
        &host,
    );
    assert_eq!(generated.exit_code(), ExitCode::Success, "{generated:?}");
    let revealed = host.revealed_only();
    assert_eq!(revealed.len(), 40);
    for byte in &revealed {
        assert!(byte.is_ascii_alphanumeric(), "{byte} is not alphanumeric");
        assert!(!b"01IOl|".contains(byte), "{byte} is ambiguous");
    }
}

#[test]
fn password_generate_mints_nothing_when_the_reveal_is_refused() {
    let root = TestRoot::new();
    for answer in ["no", "", "YES", "yes please", "y"] {
        let host = TestHost::with_texts(root.paths(), [], [answer.to_owned()]);
        let refused = run(["password", "generate", "--reveal"], &host);
        assert_eq!(
            refused.exit_code(),
            ExitCode::InvalidInput,
            "{answer:?} must not authorize a reveal"
        );
        assert_eq!(refused.stderr(), "vault-pm: invalid command\n");
        assert_eq!(host.revealed_count(), 0);
    }
    // A host that cannot collect the answer at all is a provider failure,
    // and still delivers nothing.
    let silent = TestHost::new(root.paths(), []);
    let unavailable = run(["password", "generate", "--reveal"], &silent);
    assert_eq!(unavailable.exit_code(), ExitCode::Provider);
    assert_eq!(silent.revealed_count(), 0);
}

/// `--copy` on a host with no clipboard fails where the old blanket
/// refusal did: before the prompt.
///
/// This is VLT-PM46 §3.2 and it is also the exact CI situation — a Linux
/// runner with neither display variable set. The scripted `yes` going
/// unconsumed is the evidence: nothing asked a person to authorize a
/// delivery that could not happen.
#[test]
fn password_generate_copy_fails_before_any_prompt_without_a_clipboard() {
    let root = TestRoot::new();
    let host = confirming_host(&root, 1).without_clipboard();
    let refused = run(["password", "generate", "--copy"], &host);
    assert_eq!(refused.exit_code(), ExitCode::Unsupported);
    assert_eq!(refused.stderr(), "vault-pm: unsupported capability\n");
    assert!(refused.stdout().is_empty());
    assert_eq!(host.revealed_count(), 0);
    assert_eq!(host.copied_count(), 0);
    assert_eq!(host.texts.lock().unwrap().len(), 1);
}

/// `--copy` delivers to the clipboard, to the terminal never, and uses the
/// product default delay because this command may not read config.
#[test]
fn password_generate_copy_delivers_to_the_clipboard_and_nowhere_else() {
    let root = TestRoot::new();
    let host = confirming_host(&root, 1);
    let copied = run(["password", "generate", "--copy"], &host);
    assert_eq!(copied.exit_code(), ExitCode::Success, "{copied:?}");
    // Standard output and standard error stay empty: the whole result of
    // this command is a secret, and it went to the clipboard.
    assert!(copied.stdout().is_empty());
    assert!(copied.stderr().is_empty());
    // Nothing reached the terminal reveal path.
    assert_eq!(host.revealed_count(), 0);
    let (value, seconds) = host.copied_only();
    assert_eq!(value.len(), DEFAULT_PASSWORD_LENGTH);
    assert!(value.iter().all(u8::is_ascii_graphic));
    // VLT-PM46 §6: no vault is open, so the product default is used.
    assert_eq!(seconds, DEFAULT_CLIPBOARD_CLEAR_SECONDS);
    assert_eq!(seconds, 30);
}

/// Refusing at the `--copy` prompt copies nothing.
#[test]
fn password_generate_copy_refusal_copies_nothing() {
    let root = TestRoot::new();
    for answer in ["no", "YES", "y", ""] {
        let host =
            TestHost::with_texts_and_entropy_seed(root.paths(), [], [answer.to_owned()], 1);
        let refused = run(["password", "generate", "--copy"], &host);
        assert_eq!(refused.exit_code(), ExitCode::InvalidInput);
        assert_eq!(host.copied_count(), 0);
        assert_eq!(host.revealed_count(), 0);
    }
}

#[test]
fn password_generate_fails_closed_when_the_os_csprng_is_unavailable() {
    let root = TestRoot::new();
    let host = TestHost::without_entropy_with_texts(root.paths(), ["yes".to_owned()]);
    let failed = run(["password", "generate", "--reveal"], &host);
    assert_eq!(failed.exit_code(), ExitCode::Provider);
    assert_eq!(failed.stderr(), "vault-pm: storage unavailable\n");
    assert!(failed.stdout().is_empty());
    // No weaker source is substituted, so nothing is delivered.
    assert_eq!(host.revealed_count(), 0);
}

#[test]
fn password_generate_never_touches_the_vault_layout() {
    let root = TestRoot::new();
    let host = confirming_host(&root, 1);
    assert_eq!(
        run(["password", "generate", "--reveal"], &host).exit_code(),
        ExitCode::Success
    );
    // The most common moment to want a generated password is before the
    // vault exists, so this must work on an untouched root and must leave
    // it untouched: no config, no writer lock, no owner state.
    assert!(!root.0.join("config").exists());
    assert_eq!(host.remaining_secrets(), 0);
    // And no passphrase was ever asked for: the scripted secret queue is
    // empty, and a command that prompted would have failed instead.
    assert_eq!(host.revealed_count(), 1);
}

/// The `clipboard clear` verb is closed, documented, and vault-free.
#[test]
fn clipboard_clear_grammar_is_closed_and_documented() {
    assert_eq!(
        parse(["clipboard", "clear"]),
        default_invocation(Command::ClipboardClear)
    );
    // Listed rather than hidden: a closed grammar with a secret verb in it
    // is not a closed grammar (VLT-PM46 §2.1).
    assert!(USAGE.contains("vault-pm clipboard clear\n"));
    for rejected in [
        vec!["clipboard"],
        vec!["clipboard", "wipe"],
        vec!["clipboard", "clear", "30"],
        vec!["clipboard", "clear", "--now"],
        vec!["clipboard", "Clear"],
        // It opens no vault, so a selector would be a statement with no
        // referent.
        vec!["--vault", "work", "clipboard", "clear"],
    ] {
        assert!(parse(rejected.clone()).is_err(), "{rejected:?}");
    }
    // A session refuses it: a shell's standard input is a person's
    // terminal, not the pipe a parent wrote the parameter block into.
    assert!(shell::is_refused("clipboard"));
}

/// The detached clearer is spawned with exactly the grammar's own verb and
/// nothing else.
///
/// This is the argv gate from VLT-PM46 §9. It is stated as a round trip —
/// the spawn arguments parse back to exactly `ClipboardClear` — so that a
/// future edit which appends a delay, a salt, or a digest to the vector
/// fails here rather than quietly publishing a commitment to every account
/// on the machine through `ps`.
#[test]
fn the_detached_clearer_is_spawned_with_no_parameters_in_argv() {
    assert_eq!(CLIPBOARD_CLEAR_ARGUMENTS, &["clipboard", "clear"]);
    assert_eq!(CLIPBOARD_CLEAR_ARGUMENTS.len(), 2);
    assert_eq!(
        parse(CLIPBOARD_CLEAR_ARGUMENTS.iter().copied()),
        default_invocation(Command::ClipboardClear)
    );
}

/// `clipboard clear` resolves no layout and takes no writer lock.
///
/// A background process that slept for the configured timeout while
/// holding the cross-process writer lock would block every other
/// `vault-pm` invocation for that whole window.
#[test]
fn clipboard_clear_opens_no_vault_and_fails_on_an_empty_parameter_block() {
    let root = TestRoot::new();
    let host = TestHost::new(root.paths(), []);
    let failed = run(["clipboard", "clear"], &host);
    assert_eq!(failed.exit_code(), ExitCode::InvalidInput, "{failed:?}");
    assert!(failed.stdout().is_empty());
    assert!(!root.0.join("config").exists());
    assert_eq!(host.revealed_count(), 0);
    assert_eq!(host.copied_count(), 0);
}

#[test]
fn usage_lists_password_generate_and_the_shell_delegates_it_unprefixed() {
    assert!(USAGE.contains("vault-pm password generate"));
    // The one-shot table names no `--vault` prefix for this verb, because
    // the parser refuses one.
    assert!(!USAGE.contains("[--vault NAME] password"));
    assert!(takes_no_vault_selector("password"));
    for vault_scoped in ["item", "status", "audit", "search", "conflict", "history"] {
        assert!(!takes_no_vault_selector(vault_scoped));
    }
    // A session must be able to run it: it is neither refused by the shell
    // nor prefixed with the bound vault.
    assert!(!shell::is_refused("password"));
}

// ── VLT-PM45 — `totp code` ────────────────────────────────────────────

/// Add one TOTP item carrying the RFC 6238 Appendix B SHA-1 seed and
/// return its canonical selector.
///
/// `GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ` is the Base32 spelling of the ASCII
/// bytes `12345678901234567890`, which is exactly the seed the RFC
/// publishes its answers for. That is why the codes asserted below are
/// checkable against the RFC rather than against this implementation.
fn totp_item(paths: &LocalVaultPaths, passphrase: &[u8]) -> String {
    let host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [
            passphrase.to_vec(),
            b"GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".to_vec(),
        ],
        [
            "GitHub ada@example.com".to_owned(),
            "GitHub".to_owned(),
            "SHA1".to_owned(),
            "6".to_owned(),
            "30".to_owned(),
        ],
        97,
    );
    let added = run(["item", "add", "totp"], &host);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    added
        .stdout()
        .strip_prefix("Item added: ")
        .and_then(|value| value.strip_suffix('\n'))
        .unwrap()
        .to_owned()
}

#[test]
fn totp_code_grammar_is_closed() {
    let item = ItemId::new([0x11; 16]);
    let rendered = item.to_user_string();
    assert_eq!(
        parse(["totp", "code", &rendered, "--reveal"]),
        default_invocation(Command::TotpCode {
            item_id: item,
            output: SecretOutputMode::Reveal,
        })
    );
    assert_eq!(
        parse(["totp", "code", &rendered, "--copy"]),
        default_invocation(Command::TotpCode {
            item_id: item,
            output: SecretOutputMode::Copy,
        })
    );
    // Unlike `password generate`, this command opens a vault, so the
    // command-scoped selector is meaningful and is accepted.
    assert_eq!(
        parse(["--vault", "work", "totp", "code", &rendered, "--reveal"]),
        Ok(Invocation {
            selected_vault: Some(ConfigName::new("work".to_owned()).unwrap()),
            command: Command::TotpCode {
                item_id: item,
                output: SecretOutputMode::Reveal,
            },
        })
    );
    assert!(!takes_no_vault_selector("totp"));
    assert!(USAGE.contains("vault-pm [--vault NAME] totp code ITEM (--reveal|--copy)\n"));

    for rejected in [
        vec!["totp"],
        vec!["totp", "code"],
        // No default delivery: the output flag is required.
        vec!["totp", "code", rendered.as_str()],
        vec!["totp", "code", rendered.as_str(), "--reveal", "--copy"],
        vec!["totp", "code", rendered.as_str(), "--reveal", "--reveal"],
        vec!["totp", "code", rendered.as_str(), "--json"],
        vec![
            "totp",
            "code",
            rendered.as_str(),
            "--unsafe-include-secrets",
        ],
        vec!["totp", "code", "--reveal"],
        vec!["totp", "code", &rendered.to_lowercase(), "--reveal"],
        vec!["totp", "code", "not-an-item-id", "--reveal"],
        vec!["totp", "show", rendered.as_str(), "--reveal"],
        vec!["totp", "codes", rendered.as_str(), "--reveal"],
        vec!["totp", "code", rendered.as_str(), "--reveal", "extra"],
    ] {
        assert_eq!(
            parse(rejected.clone()),
            Err(CliFailure::InvalidCommand),
            "{rejected:?}"
        );
    }
}

/// The one end-to-end assertion that the code is right rather than merely
/// six digits: the fixed test clock sits at 1 700 000 000 000 ms, and RFC
/// 6238 says the Appendix B SHA-1 seed produces `921300` at that step,
/// with ten seconds left in it.
#[test]
fn totp_code_delivers_the_published_code_only_through_the_terminal() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"totp code passphrase".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );
    let item = totp_item(&paths, &passphrase);

    let host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        101,
    );
    let output = run(["totp", "code", &item, "--reveal"], &host);
    assert_eq!(output.exit_code(), ExitCode::Success, "{output:?}");
    assert!(host.revealed_equals(b"921300"));
    // Standard output carries the non-secret window and nothing else. The
    // code is nowhere in it.
    assert_eq!(output.stdout(), "Code valid for 10 more seconds\n");
    assert_eq!(output.stderr(), "");
    assert!(!output.stdout().contains("921300"));

    // The access is audited, and the audit trail carries the fact of the
    // read without the code, the algorithm, the period, or the label.
    let audit = run(
        ["audit", "list"],
        &TestHost::with_entropy_seed(paths, [passphrase], 103),
    );
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert_eq!(
        audit
            .stdout()
            .lines()
            .filter(|line| line.contains("action=item_read\toutcome=succeeded"))
            .count(),
        1,
        "{audit:?}"
    );
    for forbidden in [
        "921300",
        "GEZDGNBVGY3TQOJQ",
        "12345678901234567890",
        "GitHub",
        "SHA1",
        "valid for",
    ] {
        assert!(!audit.stdout().contains(forbidden), "{forbidden}");
    }
}

/// The code comes from a *fresh* clock reading, not from the one reserved
/// for the audit event before authentication.
///
/// The test host's first reading is always the fixed base time, and here
/// every later reading is a whole period further on — so a command that
/// reused the reserved reading would return the base-time code `921300`,
/// and one that reads again cannot. This is VLT-PM45 §4.1, and it is the
/// single most likely way for this command to be quietly wrong in
/// production, where an Argon2id unlock and a human typing `yes` really do
/// put seconds between the two readings.
#[test]
fn totp_code_computes_from_a_fresh_clock_reading() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"totp fresh clock passphrase".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );
    let item = totp_item(&paths, &passphrase);

    let host =
        TestHost::with_texts_and_clock_step(paths, [passphrase], ["yes".to_owned()], 30_000);
    let output = run(["totp", "code", &item, "--reveal"], &host);
    assert_eq!(output.exit_code(), ExitCode::Success, "{output:?}");
    let revealed = host.revealed_only();
    assert_eq!(revealed.len(), 6);
    assert!(revealed.iter().all(u8::is_ascii_digit));
    assert_ne!(
        revealed.as_slice(),
        b"921300",
        "the code must not come from the pre-authentication reading"
    );
    // Whole-period steps land on the same phase, so the window is
    // unchanged — which is what makes the code the only thing that moved.
    assert_eq!(output.stdout(), "Code valid for 10 more seconds\n");
}

#[test]
fn totp_code_copy_fails_before_any_prompt_without_a_clipboard() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"totp copy passphrase".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );
    let item = totp_item(&paths, &passphrase);

    // No passphrase and no confirmation are scripted. A command that
    // prompted for either would fail with a different class, so the
    // `Unsupported` result is itself the evidence that neither happened —
    // and the audit chain below proves no attempt was recorded either.
    let host = TestHost::new(paths.clone(), []).without_clipboard();
    let output = run(["totp", "code", &item, "--copy"], &host);
    assert_eq!(output.exit_code(), ExitCode::Unsupported, "{output:?}");
    assert!(output.stdout().is_empty());
    assert_eq!(host.revealed_count(), 0);
    assert_eq!(host.copied_count(), 0);

    let audit = run(
        ["audit", "list"],
        &TestHost::with_entropy_seed(paths, [passphrase], 109),
    );
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert_eq!(
        audit
            .stdout()
            .lines()
            .filter(|line| line.contains("action=item_read"))
            .count(),
        0,
        "a delivery that never happened must leave no access row: {audit:?}"
    );
}

/// `--copy` is the same ceremony as `--reveal` with a different last step.
///
/// The interesting assertions are the ones about what did *not* change:
/// one `ItemRead` `Succeeded` row is still published, the non-secret
/// validity line is still on standard output, and the code is still absent
/// from every public channel. VLT-PM46 §3.
#[test]
fn totp_code_copy_keeps_the_whole_audit_ceremony_and_changes_only_delivery() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"totp clipboard passphrase".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );
    let item = totp_item(&paths, &passphrase);

    let host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        101,
    );
    let output = run(["totp", "code", &item, "--copy"], &host);
    assert_eq!(output.exit_code(), ExitCode::Success, "{output:?}");
    // The code went to the clipboard and not to the terminal.
    assert_eq!(host.revealed_count(), 0);
    let (value, seconds) = host.copied_only();
    assert_eq!(value, b"921300".to_vec());
    // VLT-PM46 §6: this command opened a vault, so its configured value is
    // the one used.
    assert_eq!(seconds, DEFAULT_CLIPBOARD_CLEAR_SECONDS);
    // The non-secret half of the output is unchanged.
    assert_eq!(output.stdout(), "Code valid for 10 more seconds\n");
    assert!(!output.stdout().contains("921300"));
    assert_eq!(output.stderr(), "");

    let audit = run(
        ["audit", "list"],
        &TestHost::with_entropy_seed(paths, [passphrase], 103),
    );
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert_eq!(
        audit
            .stdout()
            .lines()
            .filter(|line| line.contains("action=item_read\toutcome=succeeded"))
            .count(),
        1,
        "{audit:?}"
    );
    assert!(!audit.stdout().contains("921300"));
}

/// Refusing at the `--copy` prompt publishes `Denied` and copies nothing.
#[test]
fn totp_code_copy_refusal_copies_nothing_and_still_audits() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"totp clipboard refusal passphrase".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );
    let item = totp_item(&paths, &passphrase);

    let host = TestHost::with_texts(paths.clone(), [passphrase.clone()], ["no".to_owned()]);
    let refused = run(["totp", "code", &item, "--copy"], &host);
    assert_eq!(refused.exit_code(), ExitCode::InvalidInput, "{refused:?}");
    assert_eq!(host.copied_count(), 0);
    assert_eq!(host.revealed_count(), 0);

    let audit = run(
        ["audit", "list"],
        &TestHost::with_entropy_seed(paths, [passphrase], 111),
    );
    assert_eq!(
        audit
            .stdout()
            .lines()
            .filter(|line| line.contains("action=item_read\toutcome=denied"))
            .count(),
        1,
        "{audit:?}"
    );
}

#[test]
fn totp_code_refusal_releases_nothing_and_still_audits() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"totp refusal passphrase".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );
    let item = totp_item(&paths, &passphrase);

    // Anything but an exact lowercase `yes` refuses.
    for answer in ["no", "YES", "y", ""] {
        let host = TestHost::with_texts_and_entropy_seed(
            paths.clone(),
            [passphrase.clone()],
            [answer.to_owned()],
            107,
        );
        let output = run(["totp", "code", &item, "--reveal"], &host);
        assert_eq!(output.exit_code(), ExitCode::InvalidInput, "{answer:?}");
        assert!(output.stdout().is_empty());
        assert_eq!(host.revealed_count(), 0);
    }

    let audit = run(
        ["audit", "list"],
        &TestHost::with_entropy_seed(paths, [passphrase], 109),
    );
    assert_eq!(
        audit
            .stdout()
            .lines()
            .filter(|line| line.contains("action=item_read\toutcome=denied"))
            .count(),
        4,
        "{audit:?}"
    );
}

/// A clock failure on the *fresh* reading still leaves an audit row.
///
/// This command reads the clock exactly twice: once before authentication
/// to reserve the audit timestamp, and once after the confirmation answer
/// to compute the code. The second one is the interesting failure. An
/// authenticated attempt has by then reached the confirmation prompt, so
/// returning the provider error straight from a `?` would be the one path
/// through this command on which something happened and left no trace —
/// exactly what the ceremony exists to prevent. The attempt therefore
/// proceeds as unconfirmed and publishes `Denied` first.
///
/// Failing the *first* reading is the control. That is a pre-authentication
/// failure, and VLT-PM25 §3 is explicit that it must not claim an item
/// access occurred — so it correctly leaves no row at all. The two cases
/// return the same class and differ only in the audit trail, which is why
/// they are asserted together.
#[test]
fn totp_code_publishes_denied_when_the_fresh_clock_reading_fails() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"totp clock failure passphrase".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );
    let item = totp_item(&paths, &passphrase);

    let denied_rows = |paths: LocalVaultPaths, seed: u8| {
        let audit = run(
            ["audit", "list"],
            &TestHost::with_entropy_seed(paths, [passphrase.clone()], seed),
        );
        assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
        audit
            .stdout()
            .lines()
            .filter(|line| line.contains("action=item_read\toutcome=denied"))
            .count()
    };
    assert_eq!(denied_rows(paths.clone(), 137), 0);

    // Control: the pre-authentication reservation fails. No row.
    let early = TestHost::with_texts_and_failing_clock(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        0,
    );
    let output = run(["totp", "code", &item, "--reveal"], &early);
    assert_eq!(output.exit_code(), ExitCode::Provider, "{output:?}");
    assert_eq!(early.revealed_count(), 0);
    assert_eq!(denied_rows(paths.clone(), 139), 0);

    // The fresh reading fails, after an exact-`yes` confirmation. Same
    // class to the caller, but the access is now on the record.
    let late = TestHost::with_texts_and_failing_clock(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        1,
    );
    let output = run(["totp", "code", &item, "--reveal"], &late);
    assert_eq!(output.exit_code(), ExitCode::Provider, "{output:?}");
    assert!(output.stdout().is_empty());
    assert_eq!(late.revealed_count(), 0, "no code may be released");
    assert_eq!(late.clock_reads(), 2, "the command reads the clock twice");
    assert_eq!(denied_rows(paths, 149), 1);
}

#[test]
fn totp_code_on_a_non_totp_item_is_invalid_and_missing_items_are_not_found() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"totp wrong kind passphrase".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );
    let login_host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone(), b"login password".to_vec(), Vec::new()],
        [
            "Not a TOTP item".to_owned(),
            "ada@example.com".to_owned(),
            "0".to_owned(),
        ],
        113,
    );
    let added = run(["item", "add", "login"], &login_host);
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    let login = added
        .stdout()
        .strip_prefix("Item added: ")
        .and_then(|value| value.strip_suffix('\n'))
        .unwrap()
        .to_owned();

    let host = TestHost::with_texts_and_entropy_seed(
        paths.clone(),
        [passphrase.clone()],
        ["yes".to_owned()],
        127,
    );
    let output = run(["totp", "code", &login, "--reveal"], &host);
    assert_eq!(output.exit_code(), ExitCode::InvalidInput, "{output:?}");
    assert_eq!(host.revealed_count(), 0);

    let missing = ItemId::new([0x5b; 16]).to_user_string();
    let missing_host =
        TestHost::with_texts_and_entropy_seed(paths, [passphrase], ["yes".to_owned()], 131);
    let output = run(["totp", "code", &missing, "--reveal"], &missing_host);
    assert_eq!(output.exit_code(), ExitCode::NotFound, "{output:?}");
    assert_eq!(missing_host.revealed_count(), 0);
}

#[test]
fn totp_code_runs_inside_an_interactive_shell() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"totp shell passphrase".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );
    let item = totp_item(&paths, &passphrase);

    // The verb is not refused by the shell, and unlike `password generate`
    // it is prefixed with the session's bound vault.
    assert!(!shell::is_refused("totp"));
    let host = TestHost::with_texts(paths, [passphrase], ["yes".to_owned()]);
    let terminal =
        ScriptedTerminal::owned([format!("totp code {item} --reveal"), "exit".to_owned()]);
    let session = run_with_terminal(["shell"], &host, &terminal);
    assert_eq!(session.exit_code(), ExitCode::Success, "{session:?}");
    assert!(host.revealed_equals(b"921300"));
    // The window reaches the session transcript; the code does not.
    assert_eq!(terminal.transcript(), "Code valid for 10 more seconds\n");
    assert!(!terminal.transcript().contains("921300"));
    assert_eq!(terminal.exit_codes(), vec![ExitCode::Success]);
}

#[test]
fn password_generate_runs_inside_an_interactive_shell() {
    let root = TestRoot::new();
    let passphrase = b"shell generate passphrase".to_vec();
    let init_host = TestHost::new(root.paths(), [passphrase.clone()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);

    let host = TestHost::with_texts(root.paths(), [], ["yes".to_owned()]);
    let terminal = ScriptedTerminal::new(["password generate --reveal", "exit"]);
    let session = run_with_terminal(["shell"], &host, &terminal);
    assert_eq!(session.exit_code(), ExitCode::Success, "{session:?}");
    // Delivered once, through the terminal adapter, without ever unlocking:
    // the scripted passphrase queue is untouched.
    assert_eq!(host.revealed_count(), 1);
    assert_eq!(host.remaining_secrets(), 0);
    // The session's rendered output never carries the value either: the
    // shell renders exactly what the one-shot command produced, which is
    // nothing.
    let generated = host.revealed_only();
    let generated = core::str::from_utf8(&generated).expect("generated passwords are ASCII");
    assert!(!terminal.transcript().contains(generated));
    assert_eq!(terminal.exit_codes(), vec![ExitCode::Success]);
}

/// One login item, added with a deterministic host, and its identity.
fn attachment_fixture(paths: &LocalVaultPaths, passphrase: &[u8]) -> String {
    let init_host = TestHost::new(paths.clone(), [passphrase.to_vec()]);
    assert_eq!(run(["init"], &init_host).exit_code(), ExitCode::Success);
    let add_host = TestHost::with_texts(
        paths.clone(),
        [
            passphrase.to_vec(),
            b"attachment secret".to_vec(),
            Vec::new(),
        ],
        [
            "Attachment holder".to_owned(),
            "user@example.test".to_owned(),
            "0".to_owned(),
        ],
    );
    assert_eq!(
        run(["item", "add", "login"], &add_host).exit_code(),
        ExitCode::Success
    );
    activate_test_audit_epoch(paths, passphrase.to_vec());
    ItemId::new([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]).to_user_string()
}

/// A deterministic multi-chunk payload.
///
/// The length is a deliberate non-multiple of the chunk size so the short
/// final chunk is exercised: an attachment that happened to be an exact
/// multiple would leave the tail path untested, and "it round-tripped"
/// would then be a weaker statement than it looks.
fn multi_chunk_payload() -> Vec<u8> {
    (0..(2 * coding_adventures_vault_pm_application::ATTACHMENT_CHUNK_BYTES + 1234))
        .map(|index| (index % 251) as u8)
        .collect()
}

/// VLT-PM47 §9.1. The acceptance gate: a file bigger than one chunk comes
/// back byte for byte, and nothing of it or its name is on disk in clear.
#[test]
fn an_attachment_round_trips_byte_identically_through_the_command_surface() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"attachment round trip passphrase".to_vec();
    let item_id = attachment_fixture(&paths, &passphrase);

    let payload = multi_chunk_payload();
    let source = root.0.join("recovery-codes.bin");
    fs::write(&source, &payload).unwrap();

    let add_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let added = run(
        [
            "attachment",
            "add",
            item_id.as_str(),
            source.to_str().unwrap(),
        ],
        &add_host,
    );
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    let attachment_id = added
        .stdout()
        .strip_prefix("Attachment added: ")
        .and_then(|rest| rest.strip_suffix('\n'))
        .expect("the ceremony announces the new attachment identity")
        .to_owned();

    let list_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let listed = run(["attachment", "list", item_id.as_str()], &list_host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert!(
        listed.stdout().contains(&attachment_id),
        "the listing names the attachment: {listed:?}"
    );
    assert!(listed.stdout().contains("name=\"recovery-codes.bin\""));
    assert!(listed
        .stdout()
        .contains(&format!("bytes={}", payload.len())));
    assert!(listed.stdout().contains(&format!(
        "sha256={}",
        hex_lower(&coding_adventures_sha256::sha256(&payload))
    )));

    let destination = root.0.join("exported.bin");
    let export_host =
        TestHost::with_texts(paths.clone(), [passphrase.clone()], ["yes".to_owned()]);
    let exported = run(
        [
            "attachment",
            "export",
            item_id.as_str(),
            attachment_id.as_str(),
            destination.to_str().unwrap(),
        ],
        &export_host,
    );
    assert_eq!(exported.exit_code(), ExitCode::Success, "{exported:?}");
    assert_eq!(exported.stdout(), "Attachment written.\n");
    assert_eq!(fs::read(&destination).unwrap(), payload);

    // The store holds ciphertext. A distinctive run of the payload and the
    // file name must appear nowhere under the data root.
    let needle = &payload[coding_adventures_vault_pm_application::ATTACHMENT_CHUNK_BYTES
        ..coding_adventures_vault_pm_application::ATTACHMENT_CHUNK_BYTES + 64];
    assert!(
        !tree_contains(&root.0.join("data"), needle),
        "attachment plaintext reached the store"
    );
    assert!(
        !tree_contains(&root.0.join("data"), b"recovery-codes.bin"),
        "the attachment name reached the store in clear"
    );

    // Both reads and the attach are recorded, and none of them carries the
    // name or the bytes.
    let audit_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let audit = run(["audit", "list"], &audit_host);
    assert_eq!(audit.exit_code(), ExitCode::Success, "{audit:?}");
    assert!(audit
        .stdout()
        .contains("action=item_update\toutcome=succeeded"));
    assert_eq!(
        audit
            .stdout()
            .lines()
            .filter(|row| row.contains("action=item_read\toutcome=succeeded"))
            .count(),
        2,
        "{audit:?}"
    );
    assert!(!audit.stdout().contains("recovery-codes.bin"));

    let verify_host = TestHost::new(paths, [passphrase]);
    let verified = run(["audit", "verify"], &verify_host);
    assert_eq!(verified.exit_code(), ExitCode::Success, "{verified:?}");
}

/// VLT-PM47 §9.3 and §3.5. Fail closed, before the vault is touched, and
/// never by aborting.
#[test]
fn an_oversized_attachment_is_refused_and_the_vault_is_untouched() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"oversized attachment passphrase".to_vec();
    let item_id = attachment_fixture(&paths, &passphrase);

    let source = root.0.join("too-large.bin");
    fs::write(&source, vec![0_u8; MAX_ATTACHMENT_BYTES + 1]).unwrap();
    // No passphrase is queued: reaching the unlock at all would panic the
    // host, which is how this test proves the refusal happens first.
    let host = TestHost::new(paths.clone(), []);
    let refused = run(
        [
            "attachment",
            "add",
            item_id.as_str(),
            source.to_str().unwrap(),
        ],
        &host,
    );
    assert_eq!(refused.exit_code(), ExitCode::InvalidInput, "{refused:?}");

    // The item still has no attachments, so the refusal published nothing
    // -- and the vault is still openable, which is the half of "fail
    // closed" that a panic would have taken away.
    let listed = run(
        ["attachment", "list", item_id.as_str()],
        &TestHost::new(paths.clone(), [passphrase.clone()]),
    );
    assert_eq!(listed.stdout(), "No attachments.\n", "{listed:?}");
    let verified = run(["audit", "verify"], &TestHost::new(paths, [passphrase]));
    assert_eq!(verified.exit_code(), ExitCode::Success, "{verified:?}");
}

/// A missing source and a source that is a directory are the same class of
/// answer, and both arrive before the passphrase prompt.
#[test]
fn an_unreadable_attachment_source_is_refused_before_any_prompt() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"unreadable source passphrase".to_vec();
    let item_id = attachment_fixture(&paths, &passphrase);

    for source in [root.0.join("absent.bin"), root.0.join("data")] {
        let host = TestHost::new(paths.clone(), []);
        let refused = run(
            [
                "attachment",
                "add",
                item_id.as_str(),
                source.to_str().unwrap(),
            ],
            &host,
        );
        assert_eq!(
            refused.exit_code(),
            ExitCode::InvalidInput,
            "{source:?}: {refused:?}"
        );
    }
}

/// VLT-PM47 §9.6. Refusal at the prompt releases nothing and still leaves a
/// row: an access that happened and left no trace is the outcome the whole
/// ceremony exists to prevent.
#[test]
fn a_refused_export_writes_no_file_and_records_a_denied_read() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"refused export passphrase".to_vec();
    let item_id = attachment_fixture(&paths, &passphrase);

    let payload = multi_chunk_payload();
    let source = root.0.join("secret.bin");
    fs::write(&source, &payload).unwrap();
    let add_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let added = run(
        [
            "attachment",
            "add",
            item_id.as_str(),
            source.to_str().unwrap(),
        ],
        &add_host,
    );
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    let attachment_id = added
        .stdout()
        .strip_prefix("Attachment added: ")
        .and_then(|rest| rest.strip_suffix('\n'))
        .unwrap()
        .to_owned();

    let destination = root.0.join("never-written.bin");
    let refuse_host =
        TestHost::with_texts(paths.clone(), [passphrase.clone()], ["no".to_owned()]);
    let refused = run(
        [
            "attachment",
            "export",
            item_id.as_str(),
            attachment_id.as_str(),
            destination.to_str().unwrap(),
        ],
        &refuse_host,
    );
    assert_eq!(refused.exit_code(), ExitCode::InvalidInput, "{refused:?}");
    assert!(!destination.exists(), "a refused export wrote a file");

    let audit_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let audit = run(["audit", "list"], &audit_host);
    assert!(
        audit.stdout().contains("action=item_read\toutcome=denied"),
        "{audit:?}"
    );

    // The destination is refused rather than replaced when it exists, and
    // the pre-existing bytes survive.
    fs::write(&destination, b"pre-existing").unwrap();
    let clash_host =
        TestHost::with_texts(paths.clone(), [passphrase.clone()], ["yes".to_owned()]);
    let clashed = run(
        [
            "attachment",
            "export",
            item_id.as_str(),
            attachment_id.as_str(),
            destination.to_str().unwrap(),
        ],
        &clash_host,
    );
    assert_eq!(clashed.exit_code(), ExitCode::InvalidInput, "{clashed:?}");
    assert_eq!(fs::read(&destination).unwrap(), b"pre-existing");

    // An attachment identity this item does not have is not found, and the
    // failed read is still recorded.
    let missing = AttachmentId::new([0xfe; 16]).to_user_string();
    let missing_host =
        TestHost::with_texts(paths.clone(), [passphrase.clone()], ["yes".to_owned()]);
    let not_found = run(
        [
            "attachment",
            "export",
            item_id.as_str(),
            missing.as_str(),
            root.0.join("absent-export.bin").to_str().unwrap(),
        ],
        &missing_host,
    );
    assert_eq!(not_found.exit_code(), ExitCode::NotFound, "{not_found:?}");

    let verify_host = TestHost::new(paths, [passphrase]);
    assert_eq!(
        run(["audit", "verify"], &verify_host).exit_code(),
        ExitCode::Success
    );
}

/// An item with no attachments says so rather than printing nothing, and a
/// missing item is not found.
#[test]
fn listing_reports_an_empty_attachment_set_and_a_missing_item() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"empty attachment list passphrase".to_vec();
    let item_id = attachment_fixture(&paths, &passphrase);

    let host = TestHost::new(paths.clone(), [passphrase.clone()]);
    let listed = run(["attachment", "list", item_id.as_str()], &host);
    assert_eq!(listed.exit_code(), ExitCode::Success, "{listed:?}");
    assert_eq!(listed.stdout(), "No attachments.\n");

    let missing = ItemId::new([0xaa; 16]).to_user_string();
    let absent_host = TestHost::new(paths, [passphrase]);
    let absent = run(["attachment", "list", missing.as_str()], &absent_host);
    assert_eq!(absent.exit_code(), ExitCode::NotFound, "{absent:?}");
}

/// VLT-PM47 §8.3. An export of a vault that holds attachments says so.
/// A backup an operator believes carries their recovery codes and does
/// not is the failure silence would produce here.
#[test]
fn a_portable_export_says_when_it_left_attachments_behind() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"export attachment notice passphrase".to_vec();
    let item_id = attachment_fixture(&paths, &passphrase);

    // Before anything is attached the notice must not appear, or it would
    // mean nothing when it did.
    let quiet_destination = root.0.join("quiet.vpmx");
    let quiet_host = TestHost::new(
        paths.clone(),
        [passphrase.clone(), b"export artifact passphrase".to_vec()],
    );
    let quiet = run(["export", quiet_destination.to_str().unwrap()], &quiet_host);
    assert_eq!(quiet.exit_code(), ExitCode::Success, "{quiet:?}");
    assert_eq!(quiet.stdout(), "Portable export written.\n");
    assert_eq!(quiet.stderr(), "");

    let source = root.0.join("attached.bin");
    fs::write(&source, multi_chunk_payload()).unwrap();
    let add_host = TestHost::new(paths.clone(), [passphrase.clone()]);
    assert_eq!(
        run(
            [
                "attachment",
                "add",
                item_id.as_str(),
                source.to_str().unwrap(),
            ],
            &add_host,
        )
        .exit_code(),
        ExitCode::Success
    );

    let destination = root.0.join("loud.vpmx");
    let export_host = TestHost::new(
        paths.clone(),
        [passphrase.clone(), b"export artifact passphrase".to_vec()],
    );
    let exported = run(["export", destination.to_str().unwrap()], &export_host);
    assert_eq!(exported.exit_code(), ExitCode::Success, "{exported:?}");
    // Standard output is unchanged, so nothing that parses it has to learn
    // a new line; the notice is on standard error and names nothing.
    assert_eq!(exported.stdout(), "Portable export written.\n");
    assert_eq!(
        exported.stderr(),
        "vault-pm: portable export does not carry attachments\n"
    );
    assert!(!exported.stderr().contains("attached.bin"));
    assert!(!exported.stderr().contains(&item_id));
}

#[test]
fn the_attachment_grammar_is_closed() {
    let item = ItemId::new([7; 16]);
    let attachment = AttachmentId::new([8; 16]);
    assert_eq!(
        parse(["attachment", "add", &item.to_user_string(), "/tmp/f.bin"]),
        default_invocation(Command::AttachmentAdd {
            item_id: item,
            source: PathBuf::from("/tmp/f.bin"),
        })
    );
    assert_eq!(
        parse(["attachment", "list", &item.to_user_string()]),
        default_invocation(Command::AttachmentList { item_id: item })
    );
    assert_eq!(
        parse([
            "attachment",
            "export",
            &item.to_user_string(),
            &attachment.to_user_string(),
            "/tmp/out.bin",
        ]),
        default_invocation(Command::AttachmentExport {
            item_id: item,
            attachment_id: attachment,
            destination: PathBuf::from("/tmp/out.bin"),
        })
    );
    for rejected in [
        vec!["attachment"],
        vec!["attachment", "add"],
        vec!["attachment", "add", &item.to_user_string()],
        vec!["attachment", "add", "not-an-id", "/tmp/f.bin"],
        vec!["attachment", "add", &item.to_user_string(), ""],
        vec!["attachment", "list"],
        vec!["attachment", "list", &item.to_user_string(), "extra"],
        // The destination is required. VLT-PM47 §2.1 removed §14.4's
        // optional bracket rather than defaulting it from a stored name.
        vec![
            "attachment",
            "export",
            &item.to_user_string(),
            &attachment.to_user_string(),
        ],
        vec![
            "attachment",
            "export",
            &item.to_user_string(),
            "not-an-id",
            "/tmp/out.bin",
        ],
        vec!["attachment", "remove", &item.to_user_string(), "x"],
    ] {
        assert_eq!(
            parse(rejected.clone()),
            Err(CliFailure::InvalidCommand),
            "{rejected:?} must be refused"
        );
    }
    assert!(USAGE.contains("attachment add ITEM FILE"));
    assert!(USAGE.contains("attachment list ITEM"));
    assert!(USAGE.contains("attachment export ITEM ATTACHMENT FILE"));
}

#[test]
fn hexadecimal_rendering_is_lowercase_and_fixed_width() {
    assert_eq!(hex_lower(&[0; 32]), "0".repeat(64));
    assert_eq!(hex_lower(&[0xff; 32]), "f".repeat(64));
    let mut mixed = [0_u8; 32];
    mixed[0] = 0x0a;
    mixed[31] = 0xb0;
    let rendered = hex_lower(&mixed);
    assert_eq!(rendered.len(), 64);
    assert!(rendered.starts_with("0a"));
    assert!(rendered.ends_with("b0"));
}

// -------------------------------------------------------------------
// VLT-PM00 §23 item 14: `storage add|list|check|migrate`.
// -------------------------------------------------------------------

/// Read and decode the durable client configuration directly, bypassing
/// the CLI grammar -- used by the tests below to assert on
/// `local_store`/`remote_stores` the way no `storage list` output alone
/// can, and to inject a cloud-kind storage entry `storage add` itself
/// refuses to create in this Phase 1B slice.
fn loaded_config(paths: &LocalVaultPaths) -> VaultPmConfigV1 {
    let prepared = paths.prepare().unwrap();
    let writer = prepared.try_acquire_writer().unwrap();
    let exact = writer.load_config().unwrap().unwrap();
    decode_config(&exact).unwrap()
}

#[test]
fn storage_grammar_parses_every_documented_shape_and_rejects_malformed_ones() {
    assert_eq!(
        parse(["storage", "add", "filesystem", "backup", "/tmp/x"]),
        default_invocation(Command::StorageAdd {
            kind: StorageKind::Filesystem,
            name: ConfigName::new("backup").unwrap(),
            path: PathBuf::from("/tmp/x"),
        })
    );
    assert_eq!(
        parse(["storage", "add", "removable", "usb", "/media/usb"]),
        default_invocation(Command::StorageAdd {
            kind: StorageKind::Removable,
            name: ConfigName::new("usb").unwrap(),
            path: PathBuf::from("/media/usb"),
        })
    );
    assert_eq!(
        parse(["storage", "add", "gdrive", "cloud", "appDataFolder"]),
        default_invocation(Command::StorageAdd {
            kind: StorageKind::GoogleDrive,
            name: ConfigName::new("cloud").unwrap(),
            path: PathBuf::from("appDataFolder"),
        })
    );
    assert_eq!(
        parse(["storage", "list"]),
        default_invocation(Command::StorageList)
    );
    assert_eq!(
        parse(["storage", "check", "local"]),
        default_invocation(Command::StorageCheck {
            name: ConfigName::new("local").unwrap(),
        })
    );
    assert_eq!(
        parse(["storage", "migrate", "local", "backup"]),
        default_invocation(Command::StorageMigrate {
            source: ConfigName::new("local").unwrap(),
            target: ConfigName::new("backup").unwrap(),
            mirror: false,
        })
    );
    assert_eq!(
        parse(["storage", "migrate", "local", "backup", "--mirror"]),
        default_invocation(Command::StorageMigrate {
            source: ConfigName::new("local").unwrap(),
            target: ConfigName::new("backup").unwrap(),
            mirror: true,
        })
    );
    for arguments in [
        vec!["storage"],
        vec!["storage", "add"],
        vec!["storage", "add", "filesystem"],
        vec!["storage", "add", "filesystem", "name"],
        vec!["storage", "add", "unknown-kind", "name", "/tmp/x"],
        vec!["storage", "add", "filesystem", "bad.name", "/tmp/x"],
        vec!["storage", "add", "filesystem", "name", ""],
        vec!["storage", "list", "extra"],
        vec!["storage", "check"],
        vec!["storage", "check", "a", "b"],
        vec!["storage", "migrate"],
        vec!["storage", "migrate", "a"],
        vec!["storage", "migrate", "a", "b", "--wrong-flag"],
        vec!["storage", "migrate", "a", "b", "--mirror", "extra"],
        vec!["storage", "bogus"],
    ] {
        assert_eq!(
            parse(arguments.clone()),
            Err(CliFailure::InvalidCommand),
            "{arguments:?}"
        );
    }
}

#[test]
fn storage_add_list_and_check_refuse_a_vault_selector_but_migrate_accepts_one() {
    for arguments in [
        vec![
            "--vault",
            "work",
            "storage",
            "add",
            "filesystem",
            "n",
            "/tmp/x",
        ],
        vec!["--vault", "work", "storage", "list"],
        vec!["--vault", "work", "storage", "check", "local"],
    ] {
        assert_eq!(
            parse(arguments.clone()),
            Err(CliFailure::InvalidCommand),
            "{arguments:?}"
        );
    }
    assert!(parse(["--vault", "work", "storage", "migrate", "local", "backup"]).is_ok());
}

#[test]
fn storage_add_registers_a_location_and_rejects_duplicates_and_cloud_kinds() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"correct horse battery staple".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );

    let mirror_path = root.child("backup-location");
    let added = run(
        [
            "storage",
            "add",
            "filesystem",
            "backup",
            mirror_path.to_str().unwrap(),
        ],
        &TestHost::new(paths.clone(), []),
    );
    assert_eq!(added.exit_code(), ExitCode::Success, "{added:?}");
    assert_eq!(added.stdout(), "Storage added.\n");

    let listed = run(["storage", "list"], &TestHost::new(paths.clone(), []));
    assert_eq!(listed.exit_code(), ExitCode::Success);
    assert!(listed.stdout().contains("backup\tfilesystem\t"));
    assert!(listed.stdout().contains("local\tfilesystem\t"));

    let duplicate = run(
        [
            "storage",
            "add",
            "filesystem",
            "backup",
            mirror_path.to_str().unwrap(),
        ],
        &TestHost::new(paths.clone(), []),
    );
    assert_eq!(duplicate.exit_code(), ExitCode::Conflict);

    let cloud = run(
        ["storage", "add", "gdrive", "cloud", "appDataFolder"],
        &TestHost::new(paths.clone(), []),
    );
    assert_eq!(cloud.exit_code(), ExitCode::Unsupported);
    let after_cloud = run(["storage", "list"], &TestHost::new(paths.clone(), []));
    assert!(!after_cloud.stdout().contains("cloud"));
}

#[test]
fn storage_check_reports_unreachable_healthy_sync_interference_and_unsupported() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"correct horse battery staple".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );

    let removable_path = root.child("removable-location");
    assert_eq!(
        run(
            [
                "storage",
                "add",
                "removable",
                "usb",
                removable_path.to_str().unwrap(),
            ],
            &TestHost::new(paths.clone(), []),
        )
        .exit_code(),
        ExitCode::Success
    );

    // Registered but not yet materialized on disk.
    let missing = run(
        ["storage", "check", "usb"],
        &TestHost::new(paths.clone(), []),
    );
    assert_eq!(missing.exit_code(), ExitCode::Provider);
    assert_eq!(missing.stdout(), "Storage usb: unreachable\n");

    fs::create_dir_all(&removable_path).unwrap();
    let healthy = run(
        ["storage", "check", "usb"],
        &TestHost::new(paths.clone(), []),
    );
    assert_eq!(healthy.exit_code(), ExitCode::Success);
    assert_eq!(healthy.stdout(), "Storage usb: healthy\n");

    // A Dropbox-style conflict copy sitting next to a real object.
    let bucket_dir = removable_path.join("2121");
    fs::create_dir_all(&bucket_dir).unwrap();
    fs::write(bucket_dir.join("aabbcc"), b"object").unwrap();
    fs::write(
        bucket_dir.join("aabbcc (Jane's conflicted copy 2026-08-17)"),
        b"object",
    )
    .unwrap();
    let dirty = run(
        ["storage", "check", "usb"],
        &TestHost::new(paths.clone(), []),
    );
    assert_eq!(dirty.exit_code(), ExitCode::Integrity);
    assert!(dirty.stdout().contains("sync_interference_detected"));
    assert!(dirty.stdout().contains("conflict_copy: 1"));
    // The offending filename never appears in the report.
    assert!(!dirty.stdout().contains("Jane"));

    let missing_name = run(
        ["storage", "check", "does-not-exist"],
        &TestHost::new(paths.clone(), []),
    );
    assert_eq!(missing_name.exit_code(), ExitCode::NotFound);

    // Inject a cloud-kind entry directly -- `storage add` itself refuses
    // to create one in this Phase 1B slice -- to exercise `storage
    // check`'s Phase 2 branch.
    {
        let prepared = paths.prepare().unwrap();
        let writer = prepared.try_acquire_writer().unwrap();
        let exact = writer.load_config().unwrap().unwrap();
        let config = decode_config(&exact).unwrap();
        let mut storage = config.storage().clone();
        storage.insert(
            ConfigName::new("cloud").unwrap(),
            StorageConfigV1::new(
                StorageKind::GoogleDrive,
                StorageLocation::new("appDataFolder").unwrap(),
                CredentialRef::new("token").unwrap(),
            ),
        );
        let replacement = VaultPmConfigV1::new(
            config.default_vault().clone(),
            config.vaults().clone(),
            storage,
        )
        .unwrap();
        writer
            .compare_exchange_config(&exact, render_config(&replacement).as_bytes())
            .unwrap();
    }
    let cloud_check = run(
        ["storage", "check", "cloud"],
        &TestHost::new(paths.clone(), []),
    );
    assert_eq!(cloud_check.exit_code(), ExitCode::Unsupported);
}

#[test]
fn storage_migrate_switches_primary_storage_and_leaves_source_untouched() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"correct horse battery staple".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );

    let add_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.clone(), b"secret note body".to_vec()],
        ["Before migrate".to_owned()],
    );
    assert_eq!(
        run(["item", "add", "secure-note"], &add_host).exit_code(),
        ExitCode::Success
    );

    let new_location = root.child("new-primary-location");
    assert_eq!(
        run(
            [
                "storage",
                "add",
                "filesystem",
                "new",
                new_location.to_str().unwrap(),
            ],
            &TestHost::new(paths.clone(), []),
        )
        .exit_code(),
        ExitCode::Success
    );

    let source_location = loaded_config(&paths).storage()[&ConfigName::new("local").unwrap()]
        .location()
        .as_str()
        .to_owned();
    let source_entries_before = fs::read_dir(&source_location).unwrap().count();
    assert!(source_entries_before > 0);

    let migrated = run(
        ["storage", "migrate", "local", "new"],
        &TestHost::new(paths.clone(), [passphrase.clone()]),
    );
    assert_eq!(migrated.exit_code(), ExitCode::Success, "{migrated:?}");
    assert_eq!(migrated.stdout(), "Storage migrated.\n");

    let config_after = loaded_config(&paths);
    let vault = config_after.select_vault(None).unwrap();
    assert_eq!(vault.local_store().as_str(), "new");
    assert!(vault.remote_stores().is_empty());

    // The item is still readable through the switched configuration.
    let list_after = run(
        ["item", "list"],
        &TestHost::new(paths.clone(), [passphrase.clone()]),
    );
    assert_eq!(list_after.exit_code(), ExitCode::Success, "{list_after:?}");
    assert!(list_after.stdout().contains(SECURE_NOTE_V1));

    // The source directory was never modified or deleted.
    assert_eq!(
        fs::read_dir(&source_location).unwrap().count(),
        source_entries_before
    );
}

#[test]
fn storage_migrate_mirror_adds_a_replica_and_future_writes_propagate_to_it() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"correct horse battery staple".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );

    let mirror_location = root.child("mirror-location");
    assert_eq!(
        run(
            [
                "storage",
                "add",
                "filesystem",
                "mirror",
                mirror_location.to_str().unwrap(),
            ],
            &TestHost::new(paths.clone(), []),
        )
        .exit_code(),
        ExitCode::Success
    );

    let mirrored = run(
        ["storage", "migrate", "local", "mirror", "--mirror"],
        &TestHost::new(paths.clone(), [passphrase.clone()]),
    );
    assert_eq!(mirrored.exit_code(), ExitCode::Success, "{mirrored:?}");
    assert_eq!(mirrored.stdout(), "Storage mirrored.\n");

    let config_after = loaded_config(&paths);
    let vault = config_after.select_vault(None).unwrap();
    assert_eq!(vault.local_store().as_str(), "local");
    assert_eq!(vault.remote_stores().len(), 1);
    assert_eq!(vault.remote_stores()[0].as_str(), "mirror");

    // A write made *after* mirroring propagates to the replica through
    // the ordinary authenticated path -- VLT-PM00 §19.2's write-time
    // propagation, exercised end to end through the real CLI.
    let add_host = TestHost::with_texts(
        paths.clone(),
        [passphrase.clone(), b"mirrored note body".to_vec()],
        ["After mirror".to_owned()],
    );
    assert_eq!(
        run(["item", "add", "secure-note"], &add_host).exit_code(),
        ExitCode::Success
    );

    let mirror_scan = scan_object_root(&mirror_location).unwrap();
    assert!(mirror_scan.ordinary_objects > 0);
    assert!(mirror_scan.is_clean());

    let check = run(
        ["storage", "check", "local"],
        &TestHost::new(paths.clone(), []),
    );
    assert_eq!(check.exit_code(), ExitCode::Success, "{check:?}");
    assert!(check.stdout().contains("replica mirror: in_sync"));
}

#[test]
fn storage_migrate_with_a_wrong_passphrase_copies_but_never_switches_config() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"correct horse battery staple".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );

    let new_location = root.child("new-primary-location");
    assert_eq!(
        run(
            [
                "storage",
                "add",
                "filesystem",
                "new",
                new_location.to_str().unwrap(),
            ],
            &TestHost::new(paths.clone(), []),
        )
        .exit_code(),
        ExitCode::Success
    );

    let wrong_host = TestHost::new(paths.clone(), [b"totally the wrong passphrase".to_vec()]);
    let migrated = run(["storage", "migrate", "local", "new"], &wrong_host);
    assert_eq!(migrated.exit_code(), ExitCode::Locked, "{migrated:?}");

    let config_after = loaded_config(&paths);
    assert_eq!(
        config_after
            .select_vault(None)
            .unwrap()
            .local_store()
            .as_str(),
        "local"
    );

    // The verified-by-readback copy happened anyway -- retrying with the
    // right passphrase does not have to redo it from scratch.
    assert!(new_location.exists());
    let retry = run(
        ["storage", "migrate", "local", "new"],
        &TestHost::new(paths.clone(), [passphrase.clone()]),
    );
    assert_eq!(retry.exit_code(), ExitCode::Success, "{retry:?}");
}

#[test]
fn storage_migrate_rejects_matching_names_missing_targets_and_the_wrong_source() {
    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"correct horse battery staple".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );

    assert_eq!(
        run(
            ["storage", "migrate", "local", "local"],
            &TestHost::new(paths.clone(), []),
        )
        .exit_code(),
        ExitCode::InvalidInput
    );
    assert_eq!(
        run(
            ["storage", "migrate", "local", "does-not-exist"],
            &TestHost::new(paths.clone(), []),
        )
        .exit_code(),
        ExitCode::NotFound
    );

    let other_location = root.child("other-location");
    assert_eq!(
        run(
            [
                "storage",
                "add",
                "filesystem",
                "other",
                other_location.to_str().unwrap(),
            ],
            &TestHost::new(paths.clone(), []),
        )
        .exit_code(),
        ExitCode::Success
    );
    // "other" is not this vault's current `local_store`.
    assert_eq!(
        run(
            ["storage", "migrate", "other", "local"],
            &TestHost::new(paths.clone(), []),
        )
        .exit_code(),
        ExitCode::InvalidInput
    );
}

#[test]
fn same_local_directory_matches_exact_strings_and_canonicalized_real_paths() {
    let root = TestRoot::new();
    let real = root.child("real-storage-location");
    fs::create_dir_all(&real).unwrap();

    let exact = StorageLocation::new(real.to_str().unwrap()).unwrap();
    assert!(same_local_directory(&exact, &exact));

    // An absolute alternate spelling of the exact same directory. The
    // intermediate directory must exist so Windows can canonicalize the
    // path through `..`; unlike joining `.`, this also remains a distinct
    // raw spelling on every supported platform.
    let traversal_anchor = root.child("traversal-anchor");
    fs::create_dir_all(&traversal_anchor).unwrap();
    let separator = std::path::MAIN_SEPARATOR;
    // `TestRoot` is canonical, which on Windows means a `\\?\` verbatim
    // path, and Windows does not resolve `..` inside a verbatim path. A
    // user types the ordinary spelling, so build the alternate from that.
    let anchor = traversal_anchor.display().to_string();
    let anchor = anchor.strip_prefix(r"\\?\").unwrap_or(&anchor);
    let via_parent = format!(
        "{anchor}{separator}..{separator}{}",
        real.file_name().unwrap().to_string_lossy()
    );
    let alternate_spelling = StorageLocation::new(via_parent).unwrap();
    assert_ne!(exact.as_str(), alternate_spelling.as_str());
    assert!(same_local_directory(&exact, &alternate_spelling));

    // A location that does not exist yet never collides with anything
    // but its own exact spelling -- `storage add` deliberately allows
    // registering one before it is created.
    let not_yet_created =
        StorageLocation::new(root.child("does-not-exist-yet").to_str().unwrap()).unwrap();
    assert!(!same_local_directory(&exact, &not_yet_created));
    assert!(same_local_directory(&not_yet_created, &not_yet_created));

    let different =
        StorageLocation::new(root.child("a-different-location").to_str().unwrap()).unwrap();
    assert!(!same_local_directory(&exact, &different));
}

#[cfg(unix)]
#[test]
fn configured_vault_catches_a_symlink_aliased_storage_collision() {
    use std::os::unix::fs::symlink;

    let root = TestRoot::new();
    let paths = root.paths();
    let passphrase = b"correct horse battery staple".to_vec();
    assert_eq!(
        run(
            ["init"],
            &TestHost::new(paths.clone(), [passphrase.clone()])
        )
        .exit_code(),
        ExitCode::Success
    );

    // A symlink pointing at the exact same directory `local` already
    // resolves to, registered under a different name and a different
    // (non-canonical) spelling.
    let real_location = loaded_config(&paths).storage()[&ConfigName::new("local").unwrap()]
        .location()
        .as_str()
        .to_owned();
    let alias_path = root.child("aliased-local-storage");
    symlink(&real_location, &alias_path).unwrap();

    assert_eq!(
        run(
            [
                "storage",
                "add",
                "filesystem",
                "alias",
                alias_path.to_str().unwrap(),
            ],
            &TestHost::new(paths.clone(), []),
        )
        .exit_code(),
        ExitCode::Success
    );

    // A second vault whose `local_store` is the symlinked alias must be
    // refused: without canonicalization this would otherwise let two
    // vaults' object stores silently interleave on one real directory.
    let mut config = loaded_config(&paths);
    let mut vaults = config.vaults().clone();
    let aliased_vault = VaultConfigV1::new(
        ConfigVaultLocator::new([9; 32]),
        ConfigName::new("alias").unwrap(),
        Vec::new(),
        DEFAULT_AUTO_LOCK_SECONDS,
        DEFAULT_CLIPBOARD_CLEAR_SECONDS,
    )
    .unwrap();
    vaults.insert(ConfigName::new("second").unwrap(), aliased_vault);
    config = VaultPmConfigV1::new(
        config.default_vault().clone(),
        vaults,
        config.storage().clone(),
    )
    .unwrap();
    {
        let prepared = paths.prepare().unwrap();
        let writer = prepared.try_acquire_writer().unwrap();
        let exact = writer.load_config().unwrap().unwrap();
        writer
            .compare_exchange_config(&exact, render_config(&config).as_bytes())
            .unwrap();
    }

    let refused = run(
        ["--vault", "second", "status"],
        &TestHost::new(paths.clone(), []),
    );
    assert_eq!(refused.exit_code(), ExitCode::Unsupported, "{refused:?}");
}
