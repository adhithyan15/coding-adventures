//! # brick-kit: the library layer of the Ingot brick kit (ING05 slice K1a)
//!
//! A *brick* is a reusable hardware block (an adder, a register file) whose proofs are filed
//! under the brick rather than under a chip, so a second chip can **cite** them. `hw-proof`
//! (slice K1b) owns the *receipt* side of that idea: the `brick-claim` line, the `claim-sha`,
//! the required-obligations check, the `brick-cite` line. This crate is the *kit* side: the
//! things a brick and a chip need around those receipts, as a **pure library, bytes in, verdict
//! out** (no filesystem; the proofs program reads and writes files).
//!
//! ```text
//!   builder crates            brick-kit (this crate)                     hw_proof::brick
//!   hnl-bricks-comb/-mem      ---------------------------------------    ----------------
//!   (module names)  ------->  Params / BrickKey / slug                   canonical_params, slug
//!                             blob encodings (ROM image, decode table)
//!                             Registry: kind, invariants, slug and  -->  BrickSpec for gen_brick
//!                               module-name checks at registration
//!   chip crate  ---------->   bricks.lock reader (CiteLine, verb brick)  CiteLine::parse_with_verb
//!                             check_lock: steps 1-2 of ING05 2.5    -->  verify_claims, verify_cite
//!                             brick-versions.lock test
//! ```
//!
//! ## What is here
//!
//! | module | what | ING05 |
//! |---|---|---|
//! | [`key`] | [`BrickKey`] `(name, version, params, module-sha)`, canonical [`Params`], the slug | 2.2, 2.3 |
//! | [`blob`] | the canonical encodings of a ROM image and a decode table, and their digests | 2.3 |
//! | [`names`] | the harness that module names are pure and injective in the parameters | 2.3 |
//! | [`registry`] | the registration (kind, declared invariants, parameter sets), slug collisions, and the comparison with a claim | 2.2, 2.3 |
//! | [`lock`] | the `bricks.lock` reader and writer | 2.5 |
//! | [`check`] | steps 0 to 2 of a chip's check, and the emission of step 3 | 2.5 |
//! | [`versions`] | the `brick-versions.lock` table and the "module-sha changed without a `vN` bump" test | 2.2, 2.6 |
//!
//! ## What is deliberately *not* here
//!
//! * **No receipt parser.** The `brick-claim` line, `claim-sha` and the required obligations
//!   are `hw_proof::brick`'s; this crate calls them. A third parser would be a third place for
//!   the grammar to drift.
//! * **No netlist building and no hashing of netlists.** The caller digests modules; this
//!   crate takes the digests.
//! * **No templates, `brick-proofs` program or `conform`** (slice K3).
//!
//! ## One example, end to end
//!
//! ```
//! use brick_kit::{Params, Registration, Registry};
//! use hw_proof::BrickKind;
//!
//! // 1. A builder's parameters, canonically.
//! let params = Params::new().int("width", 4).canonical().unwrap();
//! assert_eq!(params, "width=4");
//!
//! // 2. Its registration: kind, invariants, the module name per parameter set.
//! let mut registry = Registry::new();
//! registry
//!     .register(
//!         Registration::new("ripple-adder", 1, BrickKind::Comb)
//!             .param_set(&params, "ripple_adder_w4"),
//!     )
//!     .unwrap();
//!
//! // 3. The specs `hw_proof::brick::gen_brick` takes: the kind comes from here.
//! let specs = registry.specs("ripple-adder");
//! assert_eq!(specs[0].kind, BrickKind::Comb);
//! ```

#![forbid(unsafe_code)]

pub mod blob;
/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure).  Needed by the effect certificate.
pub mod capabilities;
pub mod check;
pub mod key;
pub mod lock;
pub mod names;
pub mod registry;
pub mod versions;

pub use blob::{Blob, BlobError, TableRecord};
pub use check::{check_lock, verify_receipts, CheckError, Checked};
pub use key::{module_sha_grammar, BrickKey, Params};
pub use lock::{parse_lock, Lock, LockError};
pub use names::{check_module_names, module_name_grammar, NameError};
pub use registry::{Mismatch, ParamSet, Registration, Registry, RegistryError};
pub use versions::{
    check_transition, check_versions, parse_versions, render_versions, VersionRow, VersionsError,
};

/// A short, single-line, printable echo of untrusted text for an error message: at most 160
/// characters, anything that is not printable ASCII shown as `?`, and **withheld entirely**
/// if it carries one of the words a receipt never contains (VER18 8.6), so a message can
/// never carry what a receipt may not.
pub(crate) fn echo(text: &str) -> String {
    let shown: String = text
        .chars()
        .take(160)
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .collect();
    if hw_proof::labels::forbidden_word_in_id(&shown).is_some() {
        "<text withheld>".to_string()
    } else {
        shown
    }
}
