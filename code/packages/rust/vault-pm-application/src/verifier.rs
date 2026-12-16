use crate::{
    decode_device_certificate, decode_signed_commit, open_object, ApplicationError, ObjectKind,
    V1Keys,
};
use coding_adventures_ed25519::{is_valid_public_key, verify};
use coding_adventures_vault_pm_format::{
    AnnouncementV1, CommitV1, DeviceId, ObjectFrameV1, ObjectId, PublicKey, VaultId,
};
use coding_adventures_vault_pm_repository::{RepositoryVerifier, VerificationError};
use core::fmt::{self, Debug, Formatter};

/// Authority-anchored VLT-PM04 verifier for the single authorized Phase 1A
/// device.
///
/// Construction authenticates and decrypts the authority-signed device
/// certificate. The verifier then accepts only commits and announcements from
/// that exact vault, device, and certificate object. Multi-device policy and
/// revocation are deliberately left to the later enrollment slice.
pub struct V1SingleDeviceVerifier {
    keys: V1Keys,
    vault_id: VaultId,
    device_id: DeviceId,
    certificate_id: ObjectId,
    signing_public_key: PublicKey,
}

impl V1SingleDeviceVerifier {
    /// Match one pinned encrypted certificate object, authenticate it against
    /// the pinned vault authority, and construct the mandatory repository
    /// verification boundary.
    pub fn authorize(
        keys: V1Keys,
        authority_public_key: PublicKey,
        expected_certificate_id: ObjectId,
        certificate_frame: &ObjectFrameV1,
    ) -> Result<Self, ApplicationError> {
        if !is_valid_public_key(authority_public_key.as_bytes()) {
            return Err(ApplicationError::IntegrityFailure);
        }
        let certificate_id = certificate_frame
            .id()
            .map_err(|_| ApplicationError::IntegrityFailure)?;
        if certificate_id != expected_certificate_id {
            return Err(ApplicationError::IntegrityFailure);
        }
        let plaintext = open_object(&keys, ObjectKind::DeviceCertificate, certificate_frame)?;
        let certificate = decode_device_certificate(&plaintext)?;
        if certificate.vault_id != keys.vault_id()
            || !is_valid_public_key(certificate.signing_public_key.as_bytes())
        {
            return Err(ApplicationError::IntegrityFailure);
        }
        let preimage = certificate
            .signing_preimage()
            .map_err(|_| ApplicationError::IntegrityFailure)?;
        if !verify(
            &preimage,
            certificate.signature.as_bytes(),
            authority_public_key.as_bytes(),
        ) {
            return Err(ApplicationError::IntegrityFailure);
        }
        Ok(Self {
            keys,
            vault_id: certificate.vault_id,
            device_id: certificate.device_id,
            certificate_id,
            signing_public_key: certificate.signing_public_key,
        })
    }

    /// Return the authorized vault identity.
    pub const fn vault_id(&self) -> VaultId {
        self.vault_id
    }

    /// Return the authorized writer device identity.
    pub const fn device_id(&self) -> DeviceId {
        self.device_id
    }

    /// Return the exact encrypted certificate object ID authorized at
    /// construction.
    pub const fn certificate_id(&self) -> ObjectId {
        self.certificate_id
    }

    fn commit_is_authorized(&self, commit: &CommitV1) -> bool {
        commit.vault_id == self.vault_id
            && commit.device_id == self.device_id
            && commit.device_certificate == self.certificate_id
            && commit.signing_preimage().is_ok_and(|preimage| {
                verify(
                    &preimage,
                    commit.signature.as_bytes(),
                    self.signing_public_key.as_bytes(),
                )
            })
    }

    fn announcement_is_authorized(&self, announcement: &AnnouncementV1) -> bool {
        announcement.vault_id == self.vault_id
            && announcement.device_id == self.device_id
            && announcement.device_certificate == self.certificate_id
            && announcement.signing_preimage().is_ok_and(|preimage| {
                verify(
                    &preimage,
                    announcement.signature.as_bytes(),
                    self.signing_public_key.as_bytes(),
                )
            })
    }
}

impl RepositoryVerifier for V1SingleDeviceVerifier {
    fn verify_commit(
        &self,
        expected: &ObjectId,
        frame: &ObjectFrameV1,
    ) -> Result<CommitV1, VerificationError> {
        if frame.id().map_err(|_| VerificationError)? != *expected {
            return Err(VerificationError);
        }
        let plaintext =
            open_object(&self.keys, ObjectKind::Commit, frame).map_err(|_| VerificationError)?;
        let commit = decode_signed_commit(&plaintext).map_err(|_| VerificationError)?;
        if !self.commit_is_authorized(&commit) {
            return Err(VerificationError);
        }
        Ok(commit)
    }

    fn verify_announcement(&self, bytes: &[u8]) -> Result<AnnouncementV1, VerificationError> {
        let announcement = AnnouncementV1::decode(bytes).map_err(|_| VerificationError)?;
        if !self.announcement_is_authorized(&announcement) {
            return Err(VerificationError);
        }
        Ok(announcement)
    }
}

impl Debug for V1SingleDeviceVerifier {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("V1SingleDeviceVerifier(<redacted>)")
    }
}

#[cfg(test)]
#[path = "verifier_tests.rs"]
mod tests;
