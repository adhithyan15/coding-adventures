//! Factory tests: profile selection behind the interface.

use coding_adventures_content_addressable_storage::cas02::{
    open_backend, Digest, FileBackend, MemoryBackend, ObjectBackend,
};

#[path = "common/mod.rs"]
mod common;

use common::TempRoot;

#[test]
fn memory_needs_no_root_or_bound() {
    let backend = open_backend("memory", None, None).unwrap();
    let address = Digest::new("t", &[1]).unwrap();
    backend.put_if_absent(&address, &[9]).unwrap();
    assert_eq!(backend.read(&address).unwrap(), Some(vec![9]));
}

#[test]
fn file_and_auto_select_the_file_backend() {
    let root = TempRoot::new("factory");
    for profile in ["file", "auto"] {
        let backend = open_backend(profile, Some(root.path()), Some(1 << 20)).unwrap();
        let address = Digest::new("t", &[2]).unwrap();
        backend.put_if_absent(&address, &[8]).unwrap();
        assert_eq!(backend.read(&address).unwrap(), Some(vec![8]));
        drop(backend);
    }
    // The factory hands out the concrete file type (asserted structurally:
    // a memory backend would not have written this file).
    assert!(root.path().join("t").is_dir());
}

#[test]
fn platform_names_are_rejected_with_direction() {
    for profile in ["linux", "macos"] {
        let error = open_backend(profile, None, None).unwrap_err();
        assert!(
            format!("{error}").contains("\"file\""),
            "points at file: {error}"
        );
    }
}

#[test]
fn unknown_profiles_are_rejected() {
    assert!(open_backend("plan9", None, None).is_err());
}

#[test]
fn file_profiles_demand_root_and_bound() {
    assert!(open_backend("file", None, Some(8)).is_err());
    let root = TempRoot::new("factory-args");
    assert!(open_backend("file", Some(root.path()), None).is_err());
}

#[test]
fn factory_backends_satisfy_the_protocol() {
    fn assert_object_safe(_: &dyn ObjectBackend) {}
    let memory = open_backend("memory", None, None).unwrap();
    assert_object_safe(memory.as_ref());
    let root = TempRoot::new("factory-dyn");
    let file = open_backend("file", Some(root.path()), Some(8)).unwrap();
    assert_object_safe(file.as_ref());
    let _ = FileBackend::new;
    let _ = MemoryBackend::new;
}
