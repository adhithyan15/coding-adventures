//! Shared helpers: scratch directories, and `Dummy`, a configurable brick that is the worked brick
//! with exactly one thing wrong when asked.  Each planted defect of the K3 acceptance is a
//! `Dummy` (or a damaged file in its fixture), so a defect can only fail the row it targets.
#![allow(dead_code)]

use brick_models::models::ripple_adder::{native, AdderModel, Fault, FILES};
use brick_proofs::bricks::ripple_adder::Brick as Real;
use brick_proofs::conform::Ctx;
use brick_proofs::kit::{self, BrickProof, Engine, Role, SetInfo};
use hnl_flat::FlatNetlist;
use hw_proof::{BrickKind, Claim, Failure, Job};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A scratch directory, removed (best effort) when dropped.
pub struct Scratch(pub PathBuf);

static COUNTER: AtomicUsize = AtomicUsize::new(0);

impl Scratch {
    pub fn new(tag: &str) -> Scratch {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("brick-proofs-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        Scratch(p)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The real program directory.
pub fn program_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The real packages root.
pub fn packages_root() -> PathBuf {
    program_dir().join("../../../packages/rust")
}

/// A context on the real program directory and the real packages.
pub fn real_ctx() -> Ctx {
    Ctx::new(program_dir())
}

/// The model text a dummy named `dummy-adder` uses: the real model's text, with the one literal
/// that names the file itself (`include_str!`) following the file to its new name.
pub fn model_text() -> String {
    FILES[0].1.replace(
        "include_str!(\"ripple_adder.rs\")",
        "include_str!(\"dummy_adder.rs\")",
    )
}

/// The worked brick with at most one defect.
pub struct Dummy {
    pub name: String,
    pub files: Vec<(String, String)>,
    pub sabotages: Vec<String>,
    /// Drop the native form (and so the `exhaustive` row) of the parameter set at this index.
    pub drop_native_of: Option<usize>,
    /// Ignore the sabotage and prove the right model (so the engine accepts it).
    pub ignore_sabotage: bool,
    /// Ignore the sabotage for the parameter set at this index only.
    pub ignore_sabotage_of: Option<usize>,
    pub sets: Vec<SetInfo>,
    pub hostile: Vec<String>,
    pub version: u32,
    pub kind: BrickKind,
    /// `prove(None, ..)` refuses before it reaches the engine.
    pub no_engine: bool,
    /// The claims of the first parameter set run on the netlist of the second.
    pub claims_on_other_net: bool,
    /// The honest `prove` states the carry-in-inverted model (the claim fails on the netlist).
    pub wrong_model: bool,
    /// No claim for the second parameter set.
    pub drop_set_claim: bool,
    /// The claims are stated under an environment that admits one input point (`a = b = cin =
    /// 0`): the claims are narrower than the design, so many mutants are equivalent only under it.
    pub narrow_env: bool,
    /// Declare that the brick has no size parameter (conform row 6, amended in B1a).
    pub paramless: bool,
    /// What the brick answers to `constrained_equivalents`: `(params, expected count, reason)`.
    pub justification: Vec<(String, usize, String)>,
}

impl Dummy {
    /// A brick that passes everything.
    pub fn good() -> Dummy {
        // The worked brick's first two sets: its real `width=4` and its twin `width=2`.  (It also
        // registers a second real instance, `width=8`; the dummy keeps the K3 shape so the
        // planted-defect counts stay about one real instance and one twin.)
        let sets: Vec<SetInfo> = Real.sets().into_iter().take(2).collect();
        Dummy {
            name: "dummy-adder".to_string(),
            files: vec![("dummy_adder.rs".to_string(), model_text())],
            sabotages: Real.sabotages(),
            drop_native_of: None,
            ignore_sabotage: false,
            ignore_sabotage_of: None,
            sets,
            hostile: Real.hostile(),
            version: 1,
            kind: BrickKind::Comb,
            no_engine: false,
            claims_on_other_net: false,
            wrong_model: false,
            drop_set_claim: false,
            narrow_env: false,
            paramless: false,
            justification: Vec::new(),
        }
    }
}

impl BrickProof for Dummy {
    fn time_dependent(&self) -> bool {
        false
    }
    fn no_size_parameter(&self) -> bool {
        self.paramless
    }
    fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
        None
    }
    fn constrained_equivalents(&self, params: &str) -> Option<(usize, String)> {
        self.justification
            .iter()
            .find(|(p, _, _)| p == params)
            .map(|(_, n, why)| (*n, why.clone()))
    }
    fn name(&self) -> &str {
        &self.name
    }

    fn version(&self) -> u32 {
        self.version
    }

    fn kind(&self) -> BrickKind {
        self.kind
    }

    fn sets(&self) -> Vec<SetInfo> {
        self.sets.clone()
    }

    fn build(&self, params: &str) -> Result<FlatNetlist, String> {
        Real.build(params)
    }

    fn hostile(&self) -> Vec<String> {
        self.hostile.clone()
    }

    fn model_files(&self) -> Vec<(String, String)> {
        self.files.clone()
    }

    fn sabotages(&self) -> Vec<String> {
        self.sabotages.clone()
    }

    fn prove(&self, sabotage: Option<usize>, engine: &mut Engine<'_>) -> Result<String, Failure> {
        if self.no_engine && sabotage.is_none() {
            return Err(kit::refusal("this brick never reaches the engine"));
        }
        let fault = match sabotage {
            _ if self.ignore_sabotage => Fault::None,
            None if self.wrong_model => Fault::CarryInInverted,
            None => Fault::None,
            Some(0) => Fault::CarryInInverted,
            Some(_) => Fault::CarryOutDropped,
        };
        let mut nets: Vec<FlatNetlist> = self
            .sets
            .iter()
            .map(|s| self.build(&s.params).map_err(kit::refusal))
            .collect::<Result<_, _>>()?;
        if self.claims_on_other_net && sabotage.is_none() {
            nets[0] = nets[1].clone();
        }
        let widths: Vec<usize> = self
            .sets
            .iter()
            .map(|s| s.params.trim_start_matches("width=").parse().unwrap_or(1))
            .collect();
        let models: Vec<AdderModel> = widths
            .iter()
            .enumerate()
            .map(|(i, &w)| {
                let f = if self.ignore_sabotage_of == Some(i) {
                    Fault::None
                } else {
                    fault
                };
                AdderModel::wrong(w, f)
            })
            .collect();
        let files: Vec<(&str, &[u8])> = self
            .files
            .iter()
            .map(|(n, t)| (n.as_str(), t.as_bytes()))
            .collect();
        let points: Vec<OnePoint> = widths.iter().map(|&w| OnePoint(w as u32)).collect();
        let mut jobs = Vec::new();
        for (i, ((s, net), model)) in self.sets.iter().zip(&nets).zip(&models).enumerate() {
            let id = kit::claim_id(self, &s.params).map_err(|e| kit::refusal(e.to_string()))?;
            let mut claim = Claim::comb(&id, "", model)
                .with_brick(kit::tag(self, &s.params).map_err(|e| kit::refusal(e.to_string()))?)
                .with_model_files(&files)
                .map_err(|e| kit::refusal(e.to_string()))?;
            if self.drop_native_of != Some(i) {
                claim = claim.with_native(native(widths[i]));
            }
            if self.narrow_env {
                claim = claim.with_env(&format!("{id}/one-point"), &points[i]);
            }
            if self.drop_set_claim && i == 1 && sabotage.is_none() {
                continue;
            }
            jobs.push(Job { claim, net });
        }
        engine(&jobs)
    }
}

/// The contract text of the worked brick, renamed for a dummy.
pub fn contract_for(name: &str) -> String {
    let real = std::fs::read_to_string(program_dir().join("contracts/ripple-adder.md")).unwrap();
    real.replace("ripple-adder", name)
}

/// A program directory and a packages root holding everything `conform` reads for `b`, all
/// current: the receipt, contract and versions table; the builder source `src/bricks/<name>.rs`
/// (a copy of the real one, which defines no model); and `brick-models` with the **model files
/// exactly as the brick lists them**.
pub fn fixture(b: &dyn BrickProof) -> (Scratch, Ctx) {
    let disk: Vec<(String, String)> = b.model_files();
    fixture_with(b, &disk)
}

/// [`fixture`], with the model files on disk being `disk` instead of what the brick lists.
pub fn fixture_with(b: &dyn BrickProof, disk: &[(String, String)]) -> (Scratch, Ctx) {
    let dir = Scratch::new("fixture");
    let mut ctx = Ctx::new(dir.path().to_path_buf());
    ctx.packages_root = dir.path().join("packages");
    let models = ctx.packages_root.join("brick-models/src/models");
    std::fs::create_dir_all(&models).unwrap();
    std::fs::copy(
        packages_root().join("brick-models/Cargo.toml"),
        ctx.packages_root.join("brick-models/Cargo.toml"),
    )
    .unwrap();
    // the one path dependency of brick-models, as a manifest with no dependencies of its own
    // (a path dependency with no manifest is refused by the manifest scan)
    std::fs::create_dir_all(ctx.packages_root.join("hw-proof")).unwrap();
    std::fs::write(
        ctx.packages_root.join("hw-proof/Cargo.toml"),
        "[package]\nname = \"hw-proof\"\n",
    )
    .unwrap();
    for (name, text) in disk {
        std::fs::write(models.join(name), text).unwrap();
    }
    // the rest of the brick-models crate, as conform expects it: the fixed lib.rs, the generated
    // capabilities.rs, and models/mod.rs as the generated index of the files on disk
    for f in ["lib.rs", "capabilities.rs"] {
        std::fs::copy(
            packages_root().join("brick-models/src").join(f),
            ctx.packages_root.join("brick-models/src").join(f),
        )
        .unwrap();
    }
    let stems: std::collections::BTreeSet<String> = disk
        .iter()
        .filter_map(|(n, _)| n.strip_suffix(".rs").map(str::to_string))
        .collect();
    std::fs::write(
        models.join("mod.rs"),
        brick_proofs::index::render(brick_proofs::index::Kind::Models, &stems),
    )
    .unwrap();
    // the builder source: the real one, naming its model by the dummy's name
    let bricks = dir.path().join("src/bricks");
    std::fs::create_dir_all(&bricks).unwrap();
    let source = std::fs::read_to_string(program_dir().join("src/bricks/ripple_adder.rs")).unwrap();
    let own = brick_proofs::conform::own_model_file(b);
    let stem = own.strip_suffix(".rs").unwrap_or(&own);
    std::fs::write(
        bricks.join(&own),
        source.replace("models::ripple_adder", &format!("models::{stem}")),
    )
    .unwrap();
    std::fs::create_dir_all(dir.path().join("receipts")).unwrap();
    std::fs::create_dir_all(dir.path().join("contracts")).unwrap();
    std::fs::write(ctx.receipt_path(b.name()), kit::receipt(b, None).unwrap()).unwrap();
    std::fs::write(ctx.contract_path(b.name()), contract_for(b.name())).unwrap();
    let registry = kit::registry(&[b]).unwrap();
    let digests = kit::module_digests(b).unwrap();
    let rows = registry
        .version_rows(&|m| digests.iter().find(|(n, _)| n == m).map(|(_, d)| d.clone()))
        .unwrap();
    std::fs::write(
        ctx.versions_path(),
        brick_kit::render_versions(&rows).unwrap(),
    )
    .unwrap();
    (dir, ctx)
}

/// The names of a report's failures, in order.
pub fn names(r: &brick_proofs::conform::Report) -> Vec<&'static str> {
    r.failures.iter().map(|f| f.name()).collect()
}

/// A `Role::Real` set with the standard obligations.
pub fn set(params: &str, module: &str, role: Role) -> SetInfo {
    SetInfo {
        params: params.to_string(),
        module: module.to_string(),
        role,
        obligations: vec!["miter".to_string(), "exhaustive".to_string()],
    }
}

/// `a = 0, b = 0, cin = 0`: a single input point of the ripple adder (ports `a`, `b`, `cin`).
pub struct OnePoint(pub u32);

impl hw_proof::Pred for OnePoint {
    fn eval<D: hw_proof::BvDomain>(&self, d: &mut D, io: &hw_proof::SpecIo<D::V>) -> D::V {
        let zero = d.constant(self.0 as usize, 0);
        let a0 = d.eq(&io.inputs[0], &zero);
        let b0 = d.eq(&io.inputs[1], &zero);
        let c0 = d.not(&io.inputs[2]);
        let t = d.and(&a0, &b0);
        d.and(&t, &c0)
    }
}

/// How many mutants of the dummy's `width` parameter set are equivalent only under its
/// [`OnePoint`] environment (computed the way `conform` does, from the same claim).
pub fn narrow_constrained_count(width: usize) -> usize {
    let net = Real.build(&format!("width={width}")).expect("builds");
    let model = AdderModel::wrong(width, Fault::None);
    let point = OnePoint(width as u32);
    let claim = Claim::comb("gate/t/adder", "", &model)
        .with_native(native(width))
        .with_env("gate/t/one-point", &point);
    hw_proof::sweep::sweep(&net, &[&claim], &hw_proof::sweep::SweepConfig::default())
        .expect("sweeps")
        .equivalent_under_constraints_only()
}
