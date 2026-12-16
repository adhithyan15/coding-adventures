//! # Module names are injective in the parameters (ING05 section 2.3)
//!
//! `NetlistBuilder` shares a module by *name*: asked twice for a module called `rom_w8`, it
//! keeps the first definition. So if a builder names its module only by the parameters that
//! are in the name, and two parameter sets differ in something that is not in the name (the
//! contents of a ROM), the second brick silently receives the first one's netlist, and the
//! claim made about the second is a claim about the wrong hardware.
//!
//! The rule that prevents it: **a builder's module name is a pure function of its parameters,
//! and different parameters give different names.** [`check_module_names`] is the harness a
//! brick's tests run over *every registered parameter list*:
//!
//! ```
//! use brick_kit::check_module_names;
//!
//! // A good namer: every parameter is in the name.
//! let ok = |p: &str| format!("adder_{}", p.replace(['=', ';'], "_"));
//! let names = check_module_names(&["width=4", "width=8"], &ok).unwrap();
//! assert_eq!(names, ["adder_width_4", "adder_width_8"]);
//!
//! // A bad namer: the data is left out, so two images get one name.
//! let bad = |p: &str| format!("rom_{}", p.split(';').next().unwrap_or("").replace('=', "_"));
//! let err = check_module_names(
//!     &["data_w=8;image=sha256:00", "data_w=8;image=sha256:11"],
//!     &bad,
//! );
//! assert!(err.is_err());
//! ```

use hw_proof::brick::{BrickError, CiteLine};
use std::collections::BTreeMap;
use std::fmt;

/// Why a set of module names is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameError {
    /// The same parameters were named differently on two calls: the name is not a pure
    /// function of the parameters (the parameter string).
    NotPure(String),
    /// A name is not an identifier a receipt accepts (the parameter string, the refusal).
    Grammar(String, BrickError),
    /// Two different parameter sets share one module name (both parameter strings, the name).
    Collision(String, String, String),
    /// The same parameter string was listed twice.
    DuplicateParams(String),
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NameError::NotPure(p) => write!(f, "the module name for {p} differs between calls"),
            NameError::Grammar(p, e) => write!(f, "the module name for {p} is refused: {e}"),
            NameError::Collision(a, b, m) => write!(
                f,
                "the parameter sets {a} and {b} share the module name {m}"
            ),
            NameError::DuplicateParams(p) => write!(f, "the parameter set {p} is listed twice"),
        }
    }
}

impl std::error::Error for NameError {}

/// The grammar of a module name: the **netlist builder's** (`[A-Za-z_][A-Za-z0-9_]*`, so no
/// `/`, `.` or `-` can smuggle a path or a second field into a lock line) and then **the
/// receipt readers'** own (1 to 256 characters, no word a receipt never contains).
///
/// The second part is applied by writing a throwaway citation line around the name and reading
/// the refusal back, so that this crate cannot drift from `hw_proof::brick`.
///
/// ```
/// use brick_kit::module_name_grammar;
/// assert!(module_name_grammar("regfile_16x4_r1w2").is_ok());
/// assert!(module_name_grammar("a/../b").is_err());
/// assert!(module_name_grammar("1st").is_err());
/// ```
pub fn module_name_grammar(name: &str) -> Result<(), BrickError> {
    let b = name.as_bytes();
    let netlist_ident = !b.is_empty()
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_');
    if !netlist_ident {
        return Err(BrickError::CiteLine(
            "a module name is [A-Za-z_][A-Za-z0-9_]*",
        ));
    }
    let probe = CiteLine {
        name: "probe".to_string(),
        version: 1,
        params: "k=1".to_string(),
        module: name.to_string(),
        module_sha: format!("hnlf-sha256:{}", "0".repeat(64)),
        claim_sha: "0".repeat(64),
        relies: vec!["gate/brick/probe/k1/miter".to_string()],
    };
    probe.render().map(|_| ())
}

/// Run `namer` over every parameter string in `params` and check that it is a pure, valid,
/// injective naming. Returns the names in the order of `params`.
///
/// Checks, in this order for each parameter set: the namer gives the **same name twice**
/// ([`NameError::NotPure`]); the name passes [`module_name_grammar`]
/// ([`NameError::Grammar`]); and no earlier parameter set has the same name
/// ([`NameError::Collision`]). A parameter string listed twice is refused too, since listing
/// it twice would make a harmless repeat look like a collision.
pub fn check_module_names(
    params: &[&str],
    namer: &dyn Fn(&str) -> String,
) -> Result<Vec<String>, NameError> {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    let mut params_seen: BTreeMap<&str, ()> = BTreeMap::new();
    let mut out = Vec::with_capacity(params.len());
    for &p in params {
        if params_seen.insert(p, ()).is_some() {
            return Err(NameError::DuplicateParams(crate::echo(p)));
        }
        let name = namer(p);
        if namer(p) != name {
            return Err(NameError::NotPure(crate::echo(p)));
        }
        module_name_grammar(&name).map_err(|e| NameError::Grammar(crate::echo(p), e))?;
        if let Some(first) = seen.insert(name.clone(), p) {
            return Err(NameError::Collision(
                crate::echo(first),
                crate::echo(p),
                crate::echo(&name),
            ));
        }
        out.push(name);
    }
    Ok(out)
}
