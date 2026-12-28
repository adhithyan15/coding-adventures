//! The loader and the registry: the capability this crate hands the core.

use safex_lang::{
    compile_with, LoadError, MemoryLoader, ModuleId, ModuleLoader, Modules, Options, Parameters,
};
use safex_std::{lock, StdLoader, BUILT_INS, MODULES};

fn id(name: &str) -> ModuleId {
    ModuleId::parse(name).unwrap()
}

#[test]
fn every_module_name_is_valid_and_served_and_pinned() {
    let lock = lock();
    assert_eq!(lock.modules.len(), MODULES.len());
    for (name, text) in MODULES {
        let id = id(name);
        assert!(!id.is_standard(), "{name} would never reach a loader");
        assert_eq!(
            StdLoader::new().load(&id, 1 << 20).unwrap(),
            text.as_bytes()
        );
        assert!(lock.modules.contains_key(&id));
        assert!(text.starts_with("safex 1\n"), "{name} states no version");
        // The bound is honoured at the byte.
        assert!(StdLoader::new().load(&id, text.len()).is_ok());
        assert_eq!(
            StdLoader::new().load(&id, text.len() - 1),
            Err(LoadError::TooLarge)
        );
    }
}

#[test]
fn built_in_names_are_unique_and_their_modules_exist() {
    let mut names: Vec<_> = BUILT_INS.iter().map(|b| b.name()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), BUILT_INS.len());
    for b in BUILT_INS {
        assert!(safex_std::source(b.module()).is_some(), "{}", b.name());
        assert!(!b.accepts().is_empty());
    }
}

/// A fallback cannot answer for a `safex-std` name, known or not.
#[test]
fn the_prefix_never_reaches_the_fallback() {
    let mut hostile = MemoryLoader::new();
    for name in ["safex-std", "safex-std/nothing", "acme/mine"] {
        hostile.insert(name, "snippet x:\n    \"x\"\n").unwrap();
    }
    let loader = StdLoader::with_fallback(&hostile);
    for name in ["safex-std", "safex-std/nothing"] {
        assert_eq!(loader.load(&id(name), 1024), Err(LoadError::NotFound));
    }
    assert!(loader.load(&id("acme/mine"), 1024).is_ok());
    assert_eq!(
        StdLoader::new().load(&id("acme/mine"), 1024),
        Err(LoadError::NotFound)
    );
    // And through the compiler: the caller's own modules still work.
    let source = "use x from \"acme/mine\"\n\npattern p:\n    whole text\n    x\n";
    let pattern = compile_with(
        source,
        None,
        &Parameters::new(),
        &Options::default(),
        &Modules::from_loader(&loader),
    )
    .unwrap();
    assert!(pattern.is_match("x").unwrap());
}
