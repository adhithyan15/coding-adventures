//! # Every backend this builder targets may be named in a manifest
//!
//! `mosaic-package-manifest` refuses a `backend` value that is not on its
//! roster (UI29 §4.2.1). It cannot read [`Backend`] because this crate
//! depends on it, so the two lists are compared here, where a new backend
//! would be added.

use mosaic_package_artifact_builder::{Backend, ANDROID_HOST_EFFECTS_BACKEND};
use mosaic_package_manifest::{ANDROID_BACKEND, BACKENDS};

#[test]
fn the_manifest_roster_is_the_builder_s_backends() {
    let built: Vec<&str> = Backend::ALL.map(Backend::dir_name).to_vec();
    assert_eq!(built, BACKENDS);
    assert_eq!(ANDROID_HOST_EFFECTS_BACKEND, ANDROID_BACKEND);
}
