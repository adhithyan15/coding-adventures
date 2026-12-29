//! `conform`: the worked brick passes, and each of the five planted defects of the K3 acceptance
//! fails with **its own named reason and no other**.  Then every other reason once.

mod common;
use brick_proofs::bricks::ripple_adder::Brick;
use brick_proofs::conform::{
    check_claims, check_controls, check_spec_digest, conform, Ctx, Reason,
};
use brick_proofs::kit::{self, BrickProof, Role};
use common::*;

// ------------------------------------------------------------------- the worked brick --

#[test]
fn the_worked_brick_is_validated() {
    // the committed lock pins every registered brick, so the worked brick is judged among them
    let all = brick_proofs::bricks::all();
    let among: Vec<&dyn BrickProof> = all.iter().map(|b| b.as_ref()).collect();
    let r = brick_proofs::conform::conform_among(&Brick, &among, &real_ctx());
    assert!(r.validated(), "{:?}", r.failures);
    assert_eq!(r.passed.len(), 12, "{:?}", r.passed);
    assert!(r.passed.iter().any(|p| p.starts_with("6c ")));
    assert!(
        r.passed.iter().any(|p| p.starts_with("5c ")),
        "{:?}",
        r.passed
    );
    // The named design sabotage, K5 and the repository gates are reported, and never as a pass.
    assert_eq!(r.pending.len(), 3);
    assert!(
        r.pending.iter().any(|p| p.starts_with("5d ")),
        "{:?}",
        r.pending
    );
    let lines = r.lines();
    assert!(lines.iter().any(|l| l.ends_with("validated")));
    assert!(lines
        .iter()
        .any(|l| l.contains("pending: 8 the Verilog votes (K5)")));
}

#[test]
fn a_good_dummy_passes_in_its_own_fixture() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    let r = conform(&d, &ctx);
    assert!(r.validated(), "{:?}", r.failures);
}

// ------------------------------------------------------------ the five planted defects --

#[test]
fn defect_1_the_model_imports_the_builder() {
    let mut d = Dummy::good();
    d.files[0]
        .1
        .push_str("\nuse hnl_builder::NetlistBuilder;\n");
    let (_dir, ctx) = fixture(&d);
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["model-imports-builder"]);
    let detail = r.failures[0].detail();
    assert!(
        detail.contains("NetlistBuilder") && detail.contains("hnl_builder"),
        "{detail}"
    );
}

#[test]
fn defect_2_a_control_is_missing() {
    let mut d = Dummy::good();
    d.sabotages.clear();
    let (_dir, ctx) = fixture(&d);
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["control-missing"]);
    assert!(r.failures[0].detail().contains("no model sabotage"));
}

#[test]
fn defect_2b_a_row_without_its_engine_control_is_missing_a_control_too() {
    // The engine always writes a control and its index; the row check names a row that lost either.
    let good = kit::receipt(&Brick, None).unwrap();
    assert!(check_controls(&good).is_empty());
    let no_control = good.replacen("control sat", "control -", 1);
    let r = check_controls(&no_control);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].name(), "control-missing");
    let no_index = good.replacen("control-index 0", "control-index -", 1);
    assert_eq!(check_controls(&no_index)[0].name(), "control-missing");
}

#[test]
fn defect_3_a_contract_is_missing() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    std::fs::remove_file(ctx.contract_path(d.name())).unwrap();
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["contract-missing"]);
}

#[test]
fn defect_4_the_lock_is_not_pinned() {
    let d = Dummy::good();
    // (a) the row for the brick is gone from brick-versions.lock
    let (_dir, ctx) = fixture(&d);
    std::fs::write(ctx.versions_path(), "brick-versions 1\n").unwrap();
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["lock-not-pinned"]);
    assert!(
        r.failures[0].detail().contains("dummy-adder"),
        "{}",
        r.failures[0]
    );
    // (b) the row is there with another module digest and the same version
    let (_dir, ctx) = fixture(&d);
    let text = std::fs::read_to_string(ctx.versions_path()).unwrap();
    let digest = text
        .lines()
        .nth(1)
        .unwrap()
        .rsplit(' ')
        .next()
        .unwrap()
        .to_string();
    let wrong = format!("hnlf-sha256:{}", "ab".repeat(32));
    std::fs::write(ctx.versions_path(), text.replace(&digest, &wrong)).unwrap();
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["lock-not-pinned"]);
    // (c) the file is absent
    let (_dir, ctx) = fixture(&d);
    std::fs::remove_file(ctx.versions_path()).unwrap();
    assert_eq!(names(&conform(&d, &ctx)), ["lock-not-pinned"]);
}

#[test]
fn defect_5_a_required_obligation_is_missing() {
    let mut d = Dummy::good();
    d.drop_native_of = Some(0); // the real instance (width=4) loses its exhaustive row
    let (_dir, ctx) = fixture(&d);
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["obligation-missing"]);
    assert_eq!(
        r.failures[0].detail(),
        "gate/brick/dummy-adder/width4/exhaustive"
    );
}

#[test]
fn the_five_defects_have_five_distinct_names() {
    let all = [
        "model-imports-builder",
        "control-missing",
        "contract-missing",
        "lock-not-pinned",
        "obligation-missing",
    ];
    let set: std::collections::BTreeSet<&str> = all.iter().copied().collect();
    assert_eq!(set.len(), 5);
}

// ------------------------------------------------------------------------- other rows --

#[test]
fn row_1_registration_module_names_and_typed_errors() {
    // a registered set that does not build
    let mut d = Dummy::good();
    d.sets[1].params = "width=99".to_string();
    let (_dir, ctx) = fixture_lenient(&d);
    assert!(names(&conform(&d, &ctx)).contains(&"registration"));
    // a registered module name the builder does not emit
    let mut d = Dummy::good();
    d.sets[0].module = "some_other_module".to_string();
    let (_dir, ctx) = fixture_lenient(&d);
    assert!(names(&conform(&d, &ctx)).contains(&"module-name"));
    // the builder accepts a string it must refuse
    let mut d = Dummy::good();
    d.hostile.push("width=4".to_string());
    let (_dir, ctx) = fixture(&d);
    assert_eq!(names(&conform(&d, &ctx)), ["params-accepted"]);
    // a name the kit refuses
    let mut d = Dummy::good();
    d.name = "Bad Name".to_string();
    let (_dir, ctx) = fixture_lenient(&d);
    assert!(names(&conform(&d, &ctx)).contains(&"registration"));
}

/// A fixture for a brick whose receipt cannot be generated: the directory only.
fn fixture_lenient(d: &Dummy) -> (Scratch, Ctx) {
    let dir = Scratch::new("lenient");
    let mut ctx = Ctx::new(dir.path().to_path_buf());
    ctx.packages_root = packages_root();
    std::fs::create_dir_all(dir.path().join("contracts")).unwrap();
    let _ = std::fs::write(ctx.contract_path(d.name()), contract_for("dummy-adder"));
    (dir, ctx)
}

#[test]
fn row_2_the_file_list_and_the_spec_digest() {
    // an extra listed file no one imports
    let mut d = Dummy::good();
    d.files
        .push(("extra.rs".to_string(), "// nothing\n".to_string()));
    let (_dir, ctx) = fixture(&d);
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["model-files"]);
    assert!(r.failures[0].detail().contains("extra.rs"));
    // the model imports a file that is not listed
    let mut d = Dummy::good();
    d.files[0].1.push_str("\nuse crate::models::helper::x;\n");
    let (_dir, ctx) = fixture(&d);
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["model-files"]);
    assert!(r.failures[0].detail().contains("helper.rs"));
    // the brick's own file is not listed
    let mut d = Dummy::good();
    d.files[0].0 = "other.rs".to_string();
    d.files[0].1 = d.files[0].1.replace("dummy_adder.rs", "other.rs");
    let (_dir, ctx) = fixture(&d);
    assert_eq!(names(&conform(&d, &ctx)), ["model-files"]);
    // the receipt was made from other model text than the brick now lists
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    let mut d2 = Dummy::good();
    d2.files[0].1.push_str("\n// an edit\n");
    let r = conform(&d2, &ctx);
    assert!(names(&r).contains(&"receipt-stale"), "{:?}", names(&r));
    // a receipt row whose spec digest is not the digest of the listed files
    let good = kit::receipt(&Brick, None).unwrap();
    assert!(check_spec_digest(&Brick, &good).is_empty());
    let spec = good
        .split(" spec ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .to_string();
    let bad = good.replacen(&spec, &"0".repeat(64), 1);
    let r = check_spec_digest(&Brick, &bad);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].name(), "spec-digest");
}

#[test]
fn row_2_manifest_edges_both_ways() {
    let d = Dummy::good();
    let (_dir, mut ctx) = fixture(&d);
    // the fixture's own packages root, with the two forbidden edges planted: brick-models gets a
    // dev-dependency on hnl-builder, and a builder crate depends on brick-models
    let pk = ctx.packages_root.clone();
    let w = |rel: &str, text: &str| {
        std::fs::create_dir_all(pk.join(rel).parent().unwrap()).unwrap();
        std::fs::write(pk.join(rel), text).unwrap();
    };
    let mut m = std::fs::read_to_string(pk.join("brick-models/Cargo.toml")).unwrap();
    m.push_str("\n[dev-dependencies]\nhnl-builder = { path = \"../hnl-builder\" }\n");
    w("brick-models/Cargo.toml", &m);
    w(
        "hnl-builder/Cargo.toml",
        "[package]\nname = \"hnl-builder\"\n",
    );
    w(
        "hnl-bricks-comb/Cargo.toml",
        "[package]\nname = \"hnl-bricks-comb\"\n[dependencies]\nbrick-models = { path = \"../brick-models\" }\n",
    );
    let mut r = conform(&d, &ctx);
    // (the planted builder crate also reaches hw-proof through brick-models: said separately)
    assert!(r.failures.iter().any(|f| f.name() == "model-in-brick"));
    r.failures.retain(|f| f.name() != "model-in-brick");
    assert_eq!(
        names(&r),
        ["manifest-edge", "manifest-edge"],
        "{:?}",
        r.failures
    );
    let d0 = r.failures[0].detail().to_string();
    let d1 = r.failures[1].detail().to_string();
    assert!(d0.contains("brick-models depends on hnl-builder"), "{d0}");
    assert!(
        d1.contains("hnl-bricks-comb depends on brick-models"),
        "{d1}"
    );
    // the manifest of brick-models itself missing is refused too, not skipped
    ctx.packages_root = pk.join("nowhere");
    let n = names(&conform(&d, &ctx));
    assert!(n.contains(&"manifest-edge"), "{n:?}");
}

#[test]
fn row_3_the_contract() {
    let d = Dummy::good();
    // a missing section
    let (_dir, ctx) = fixture(&d);
    let t = std::fs::read_to_string(ctx.contract_path(d.name())).unwrap();
    std::fs::write(
        ctx.contract_path(d.name()),
        t.replace("## Timing", "## Time"),
    )
    .unwrap();
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["contract-incomplete"]);
    assert!(r.failures[0].detail().contains("## Timing"));
    // builder and model provenance equal, or absent
    let (_dir, ctx) = fixture(&d);
    let t = std::fs::read_to_string(ctx.contract_path(d.name())).unwrap();
    let same = t
        .lines()
        .map(|l| {
            if l.starts_with("model:") {
                "model: x"
            } else if l.starts_with("builder:") {
                "builder: x"
            } else {
                l
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(ctx.contract_path(d.name()), &same).unwrap();
    assert_eq!(names(&conform(&d, &ctx)), ["contract-incomplete"]);
    let none = t
        .lines()
        .filter(|l| !l.starts_with("model:"))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(ctx.contract_path(d.name()), &none).unwrap();
    assert_eq!(names(&conform(&d, &ctx)), ["contract-incomplete"]);
    // no `.warrant` and no `contract: pending`
    let (_dir, ctx) = fixture(&d);
    let t = std::fs::read_to_string(ctx.contract_path(d.name())).unwrap();
    std::fs::write(
        ctx.contract_path(d.name()),
        t.replace("contract: pending", ""),
    )
    .unwrap();
    assert_eq!(names(&conform(&d, &ctx)), ["contract-not-pending"]);
    // a `.warrant` file stands in for `pending`
    std::fs::write(ctx.warrant_path(d.name()), "profile hardware\n").unwrap();
    assert!(conform(&d, &ctx).validated());
    // a contract that is a directory, not a file
    let (_dir, ctx) = fixture(&d);
    std::fs::remove_file(ctx.contract_path(d.name())).unwrap();
    std::fs::create_dir(ctx.contract_path(d.name())).unwrap();
    assert_eq!(names(&conform(&d, &ctx)), ["contract-missing"]);
}

#[test]
fn row_4_and_5_the_engine_and_the_sabotages() {
    // a sabotage the engine accepts (the dummy proves the right model whatever it is asked)
    let mut d = Dummy::good();
    d.ignore_sabotage = true;
    let (_dir, ctx) = fixture(&d);
    let r = conform(&d, &ctx);
    // two sabotages, each accepted for both registered parameter sets
    assert_eq!(names(&r), ["sabotage-accepted"; 4]);
    assert!(r.failures[0].detail().contains("carry-in-inverted"));
    assert!(r.failures[0].detail().contains("width=4"));
    assert!(r.failures[1].detail().contains("width=2"));
}

#[test]
fn row_4_prove_failed_and_a_claim_that_differs_from_the_registration() {
    // a registered parameter set that the claims do not cover: the engine refuses to write the
    // receipt (a claim for every registered set), and conform says so
    struct Short(Dummy);
    impl BrickProof for Short {
        fn time_dependent(&self) -> bool {
            false
        }
        fn no_size_parameter(&self) -> bool {
            false
        }
        fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
            None
        }
        fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
            None
        }
        fn name(&self) -> &str {
            self.0.name()
        }
        fn version(&self) -> u32 {
            1
        }
        fn kind(&self) -> hw_proof::BrickKind {
            hw_proof::BrickKind::Comb
        }
        fn sets(&self) -> Vec<kit::SetInfo> {
            self.0.sets()
        }
        fn build(&self, p: &str) -> Result<hnl_flat::FlatNetlist, String> {
            self.0.build(p)
        }
        fn model_files(&self) -> Vec<(String, String)> {
            self.0.model_files()
        }
        fn sabotages(&self) -> Vec<String> {
            self.0.sabotages()
        }
        fn prove(
            &self,
            s: Option<usize>,
            e: &mut kit::Engine<'_>,
        ) -> Result<String, hw_proof::Failure> {
            self.0
                .prove(s, &mut |jobs: &[hw_proof::Job<'_>]| e(&jobs[..1]))
        }
    }
    let d = Short(Dummy::good());
    let dir = Scratch::new("short");
    let mut ctx = Ctx::new(dir.path().to_path_buf());
    ctx.packages_root = packages_root();
    std::fs::create_dir_all(dir.path().join("contracts")).unwrap();
    std::fs::write(ctx.contract_path(d.name()), contract_for("dummy-adder")).unwrap();
    let r = conform(&d, &ctx);
    assert!(names(&r).contains(&"prove-failed"), "{:?}", names(&r));
    // a registry that disagrees with the receipt (another module name for a parameter set)
    let good = Dummy::good();
    let text = kit::receipt(&good, None).unwrap();
    let mut other = Dummy::good();
    other.sets[0].module = "ripple_adder_w4_renamed".to_string();
    let registry = kit::registry(&[&other]).unwrap();
    let (found, claims) = check_claims(&good, &registry, &text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name(), "registry-mismatch");
    assert_eq!(claims.len(), 2);
    // a receipt that is not a receipt
    let (found, claims) = check_claims(&good, &registry, "garbage");
    assert_eq!(found[0].name(), "prove-failed");
    assert!(claims.is_empty());
}

/// Row 6, amended in B1a: a brick that declares **no size parameter** has no enumerable twin to
/// register; it registers exactly one set, the real one, enumerated over the full domain.
#[test]
fn row_6_a_parameterless_brick_with_one_exhaustive_real_set_passes() {
    let mut d = Dummy::good();
    d.paramless = true;
    d.sets.truncate(1);
    d.sabotages = vec!["carry-in-inverted".to_string()];
    let (_dir, ctx) = fixture(&d);
    let r = conform(&d, &ctx);
    assert!(r.validated(), "{:?}", r.failures);
    assert!(
        r.passed.iter().any(|p| p.starts_with("6 ")),
        "{:?}",
        r.passed
    );
}

#[test]
fn row_6_a_parameterless_brick_without_an_exhaustive_row_fails() {
    let mut d = Dummy::good();
    d.paramless = true;
    d.sets.truncate(1);
    d.drop_native_of = Some(0);
    let (_dir, ctx) = fixture(&d);
    let n = names(&conform(&d, &ctx));
    assert!(n.contains(&"exhaustive-not-full"), "{n:?}");
    // the missing row is also the row 4 finding, said once there
    assert!(n.contains(&"obligation-missing"), "{n:?}");
}

#[test]
fn row_6_a_parameterless_brick_registers_exactly_one_real_set() {
    // two sets: the second would be a copy, not a twin
    let mut d = Dummy::good();
    d.paramless = true;
    let (_dir, ctx) = fixture(&d);
    assert!(names(&conform(&d, &ctx)).contains(&"parameterless-shape"));
    // one set, but a twin: nothing real
    let mut d = Dummy::good();
    d.paramless = true;
    d.sets.truncate(1);
    d.sets[0].role = Role::Twin;
    let (_dir, ctx) = fixture(&d);
    assert!(names(&conform(&d, &ctx)).contains(&"no-real-instance"));
    // the detail names the count
    let r = check_roles(
        &{
            let mut d = Dummy::good();
            d.paramless = true;
            d
        },
        &[],
    );
    assert!(r
        .iter()
        .any(|f| f.name() == "parameterless-shape" && f.detail().contains("2 parameter sets")));
    // and no set at all is no real instance
    let mut d = Dummy::good();
    d.paramless = true;
    d.sets.clear();
    assert_eq!(names_of(&check_roles(&d, &[])), ["no-real-instance"]);
}

/// A brick with a size parameter that registers no twin still fails, whatever else it declares.
#[test]
fn row_6_a_parameterized_brick_with_no_twin_still_fails() {
    let mut d = Dummy::good();
    d.sets.truncate(1);
    assert!(!d.no_size_parameter());
    let (_dir, ctx) = fixture(&d);
    assert!(names(&conform(&d, &ctx)).contains(&"no-twin"));
}

#[test]
fn row_6_real_instance_and_twin() {
    let mut d = Dummy::good();
    d.sets[1].role = Role::Real;
    let (_dir, ctx) = fixture(&d);
    assert_eq!(names(&conform(&d, &ctx)), ["no-twin"]);
    let mut d = Dummy::good();
    d.sets[0].role = Role::Twin;
    let (_dir, ctx) = fixture(&d);
    assert_eq!(names(&conform(&d, &ctx)), ["no-real-instance"]);
    // a twin that was not enumerated: its exhaustive row is gone (and so, by the declared list, is
    // the obligation: that is the one failure the declaration was written to catch)
    let mut d = Dummy::good();
    d.drop_native_of = Some(1);
    let (_dir, ctx) = fixture(&d);
    let n = names(&conform(&d, &ctx));
    assert!(
        n.contains(&"twin-not-enumerated") && n.contains(&"obligation-missing"),
        "{n:?}"
    );
}

#[test]
fn row_7_the_receipt_and_the_lock_transition() {
    let d = Dummy::good();
    // missing
    let (_dir, ctx) = fixture(&d);
    std::fs::remove_file(ctx.receipt_path(d.name())).unwrap();
    assert_eq!(names(&conform(&d, &ctx)), ["receipt-missing"]);
    // stale: one byte of the committed receipt differs
    let (_dir, ctx) = fixture(&d);
    let t = std::fs::read_to_string(ctx.receipt_path(d.name())).unwrap();
    std::fs::write(
        ctx.receipt_path(d.name()),
        t.replacen("cases 512", "cases 513", 1),
    )
    .unwrap();
    assert_eq!(names(&conform(&d, &ctx)), ["receipt-stale"]);
    // a receipt that is a directory
    let (_dir, ctx) = fixture(&d);
    std::fs::remove_file(ctx.receipt_path(d.name())).unwrap();
    std::fs::create_dir(ctx.receipt_path(d.name())).unwrap();
    assert_eq!(names(&conform(&d, &ctx)), ["receipt-missing"]);
    // the transition from the merge-base table: same version, another digest
    let (_dir, mut ctx) = fixture(&d);
    let head = std::fs::read_to_string(ctx.versions_path()).unwrap();
    let other = format!("hnlf-sha256:{}", "cd".repeat(32));
    let digest = head.lines().nth(1).unwrap().rsplit(' ').next().unwrap();
    ctx.versions_base = Some(head.replace(digest, &other));
    assert_eq!(names(&conform(&d, &ctx)), ["lock-transition"]);
    ctx.versions_base = Some("garbage".to_string());
    assert_eq!(names(&conform(&d, &ctx)), ["lock-transition"]);
    ctx.versions_base = Some(head.clone());
    assert!(conform(&d, &ctx).validated());
    // a garbage versions table
    let (_dir, ctx) = fixture(&d);
    std::fs::write(ctx.versions_path(), "not a table\n").unwrap();
    assert_eq!(names(&conform(&d, &ctx)), ["lock-not-pinned"]);
}

#[test]
fn reasons_have_stable_names_and_display() {
    let all = [
        Reason::Registration("a".into()),
        Reason::ModuleName("a".into()),
        Reason::ParamsAccepted("a".into()),
        Reason::ModelImportsBuilder("a".into()),
        Reason::ManifestEdge("a".into()),
        Reason::ModelFiles("a".into()),
        Reason::SpecDigest("a".into()),
        Reason::ContractMissing("a".into()),
        Reason::ContractIncomplete("a".into()),
        Reason::ContractNotPending,
        Reason::ProveFailed("a".into()),
        Reason::ObligationMissing("a".into()),
        Reason::RegistryMismatch("a".into()),
        Reason::ControlMissing("a".into()),
        Reason::SabotageAccepted("a".into()),
        Reason::NoRealInstance,
        Reason::NoTwin,
        Reason::TwinNotEnumerated("a".into()),
        Reason::ReceiptMissing("a".into()),
        Reason::ReceiptStale("a".into()),
        Reason::LockNotPinned("a".into()),
        Reason::LockTransition("a".into()),
        Reason::IndexStale("a".into()),
        Reason::MiterCollapsed("a".into()),
    ];
    let mut seen = std::collections::BTreeSet::new();
    for r in &all {
        assert!(seen.insert(r.name()), "{} twice", r.name());
        assert!(r.to_string().starts_with(r.name()));
    }
    assert_eq!(seen.len(), 24);
    assert_eq!(Reason::NoTwin.to_string(), "no-twin");
    assert_eq!(Reason::SpecDigest("x".into()).to_string(), "spec-digest: x");
}

// ============================================================== the review round (K3 fixes) ==

use brick_proofs::conform::{
    check_brick_source, check_model_files_on_disk, check_roles, conform_among, minimum_obligations,
};
use hw_proof::brick::{parse_receipt, verify_claims};
use hw_proof::{Failure, Job};

/// A brick that is exactly another one, with the parts a test wants to change.
struct Wrap<B: BrickProof> {
    inner: B,
    extra_sabotage: Option<String>,
    /// `prove(Some(_))` answers with this refusal instead of running the engine.
    not_implemented: bool,
    /// What `collapsed_miter_reason` answers, instead of the inner brick's own answer.
    collapsed: Option<&'static str>,
    /// What `version` answers, instead of the inner brick's own.
    version: Option<u32>,
    /// What `build` answers for every set, instead of the inner brick's netlist.
    net: Option<hnl_flat::FlatNetlist>,
}

impl<B: BrickProof> Wrap<B> {
    fn new(inner: B) -> Wrap<B> {
        Wrap {
            inner,
            extra_sabotage: None,
            not_implemented: false,
            collapsed: None,
            version: None,
            net: None,
        }
    }
}

impl<B: BrickProof> BrickProof for Wrap<B> {
    fn time_dependent(&self) -> bool {
        false
    }
    fn no_size_parameter(&self) -> bool {
        false
    }
    fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
        self.collapsed
    }
    fn constrained_equivalents(&self, params: &str) -> Option<(usize, String)> {
        self.inner.constrained_equivalents(params)
    }
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn version(&self) -> u32 {
        self.version.unwrap_or_else(|| self.inner.version())
    }
    fn kind(&self) -> hw_proof::BrickKind {
        self.inner.kind()
    }
    fn sets(&self) -> Vec<kit::SetInfo> {
        self.inner.sets()
    }
    fn build(&self, p: &str) -> Result<hnl_flat::FlatNetlist, String> {
        match &self.net {
            Some(net) => Ok(net.clone()),
            None => self.inner.build(p),
        }
    }
    fn hostile(&self) -> Vec<String> {
        self.inner.hostile()
    }
    fn model_files(&self) -> Vec<(String, String)> {
        self.inner.model_files()
    }
    fn sabotages(&self) -> Vec<String> {
        let mut s = self.inner.sabotages();
        s.extend(self.extra_sabotage.clone());
        s
    }
    fn prove(
        &self,
        sabotage: Option<usize>,
        engine: &mut kit::Engine<'_>,
    ) -> Result<String, Failure> {
        if sabotage.is_some() && self.not_implemented {
            return Err(kit::refusal("not implemented"));
        }
        self.inner.prove(sabotage, engine)
    }
}

// ---------------------------------------------------------------------------- blocker 1 --

#[test]
fn blocker_1_the_listed_model_text_must_be_the_file_on_disk() {
    // The counterexample of the review: a brick lists unrelated text as its model.  The listed
    // text, the spec digest over it and the receipt all agree with each other; only the file in
    // brick-models says what the model really is.
    let mut d = Dummy::good();
    d.files = vec![(
        "dummy_adder.rs".to_string(),
        "pub fn unrelated() {}\n".to_string(),
    )];
    let disk = vec![("dummy_adder.rs".to_string(), model_text())];
    let (_dir, ctx) = fixture_with(&d, &disk);
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["model-files-mismatch"], "{:?}", r.failures);
    assert!(r.failures[0].detail().contains("dummy_adder.rs"));
    // one byte of difference is enough
    let mut d = Dummy::good();
    d.files[0].1.push('\n');
    let disk = vec![("dummy_adder.rs".to_string(), model_text())];
    let (_dir, ctx) = fixture_with(&d, &disk);
    assert_eq!(names(&conform(&d, &ctx)), ["model-files-mismatch"]);
    // a listed file that is not on disk at all
    let d = Dummy::good();
    let (_dir, ctx) = fixture_with(&d, &[]);
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["model-files-mismatch"]);
    assert!(r.failures[0].detail().contains("cannot be read"));
    // a name with a path in it is not a plain model file name
    let mut d = Dummy::good();
    d.files.push(("sub/x.rs".to_string(), String::new()));
    let (_dir, ctx) = fixture_with(&d, &[("dummy_adder.rs".to_string(), model_text())]);
    let found = check_model_files_on_disk(&d, &ctx);
    assert!(found
        .iter()
        .any(|f| f.name() == "model-files-mismatch" && f.detail().contains("plain")));
    // the worked brick: its text is the file on disk
    assert!(check_model_files_on_disk(&Brick, &real_ctx()).is_empty());
}

#[test]
fn blocker_1_the_builder_file_must_not_define_a_model() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    assert!(check_brick_source(&d, &ctx).is_empty());
    let src = ctx.program_dir.join("src/bricks/dummy_adder.rs");
    let path = "use brick_models::models::dummy_adder::{native, AdderModel};\n";
    for planted in [
        // the review's two counterexamples: a path-qualified trait, and a closure bound with `let`
        "struct Fake;\nimpl hw_proof::Spec for Fake { fn eval() {} }\n",
        "fn f(c: Claim) { let nat = |io| out(io); c.with_native(nat); }\n",
        // the older shapes
        "struct M;\nimpl<D> Spec for M { fn eval() {} }\n",
        "fn f(c: Claim) { c.with_native(|io| out(io)); }\n",
        "fn f(c: Claim) { c.with_native(move |io| out(io)); }\n",
        // every word a specification is written with
        "fn f(x: &SpecIo, y: SpecOut, z: &NativeIo, w: NativeOut, d: &mut impl BvDomain) {}\n",
        "fn f<P: hw_proof::Pred>() {}\n",
        // what can hide one
        "macro_rules! m { () => { impl Spec for X {} } }\n",
        "mod shadow { }\n",
        "mod shadow;\n",
        "#[path = \"x.rs\"]\nfn f() {}\n",
        "const T: &str = include_str!(\"x.rs\");\n",
        "fn f(c: Claim) { c.with_native(other(w)); }\n",
    ] {
        std::fs::write(&src, format!("{path}{planted}")).unwrap();
        let r = conform(&d, &ctx);
        assert!(
            !r.failures.is_empty() && r.failures.iter().all(|f| f.name() == "model-in-brick"),
            "{planted}: {:?}",
            r.failures
        );
    }
    // the file must name its model from brick-models
    std::fs::write(&src, "fn f() {}\n").unwrap();
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["model-in-brick"]);
    assert!(r.failures[0].detail().contains("never names its model"));
    // a native model made by `brick-models` is fine
    std::fs::write(
        &src,
        format!("{path}fn f(c: Claim, w: usize) {{ c.with_native(native(w)); }}\n"),
    )
    .unwrap();
    assert!(conform(&d, &ctx).validated());
    // no builder file to scan is itself a finding
    std::fs::remove_file(&src).unwrap();
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["model-in-brick"]);
    assert!(r.failures[0].detail().contains("cannot be scanned"));
    // the worked brick's own file defines none
    assert!(check_brick_source(&Brick, &real_ctx()).is_empty());
}

// ---------------------------------------------------------------------------- blocker 2 --

#[test]
fn blocker_2_not_implemented_is_not_a_rejected_sabotage() {
    let mut w = Wrap::new(Dummy::good());
    w.not_implemented = true;
    let (_dir, ctx) = fixture(&w);
    let r = conform(&w, &ctx);
    assert_eq!(names(&r), ["sabotage-not-run", "sabotage-not-run"]);
    assert!(r.failures[0].detail().contains("not implemented"));
}

#[test]
fn blocker_2_an_unknown_sabotage_name_is_not_a_rejected_sabotage() {
    let mut w = Wrap::new(Brick);
    w.extra_sabotage = Some("ghost".to_string());
    let (_dir, ctx) = fixture(&w);
    let r = conform(&w, &ctx);
    assert_eq!(names(&r), ["sabotage-not-run"], "{:?}", r.failures);
    assert!(r.failures[0].detail().contains("ghost"));
}

#[test]
fn blocker_2_an_error_that_is_not_a_counterexample_is_not_a_rejection() {
    // A brick whose sabotaged claims are about the wrong width: the engine refuses them
    // (a structural finding), which says nothing about whether the model has teeth.
    struct WrongWidth(Dummy);
    impl BrickProof for WrongWidth {
        fn time_dependent(&self) -> bool {
            false
        }
        fn no_size_parameter(&self) -> bool {
            false
        }
        fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
            None
        }
        fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
            None
        }
        fn name(&self) -> &str {
            self.0.name()
        }
        fn version(&self) -> u32 {
            1
        }
        fn kind(&self) -> hw_proof::BrickKind {
            self.0.kind()
        }
        fn sets(&self) -> Vec<kit::SetInfo> {
            self.0.sets()
        }
        fn build(&self, p: &str) -> Result<hnl_flat::FlatNetlist, String> {
            self.0.build(p)
        }
        fn hostile(&self) -> Vec<String> {
            self.0.hostile()
        }
        fn model_files(&self) -> Vec<(String, String)> {
            self.0.model_files()
        }
        fn sabotages(&self) -> Vec<String> {
            vec!["wrong-width".to_string()]
        }
        fn prove(&self, s: Option<usize>, e: &mut kit::Engine<'_>) -> Result<String, Failure> {
            if s.is_none() {
                return self.0.prove(s, e);
            }
            let sets = self.sets();
            let nets: Vec<_> = sets
                .iter()
                .map(|x| self.build(&x.params).unwrap())
                .collect();
            // a 3-bit model for a 4-bit and a 2-bit netlist
            let model = brick_models::models::ripple_adder::AdderModel::new(3);
            let mut jobs = Vec::new();
            for (x, net) in sets.iter().zip(&nets) {
                let id = kit::claim_id(self, &x.params).unwrap();
                jobs.push(Job {
                    claim: hw_proof::Claim::comb(&id, "", &model),
                    net,
                });
            }
            e(&jobs)
        }
    }
    let w = WrongWidth(Dummy::good());
    let (_dir, ctx) = fixture(&w);
    let r = conform(&w, &ctx);
    assert_eq!(
        names(&r),
        ["sabotage-not-run", "sabotage-not-run"],
        "{:?}",
        r.failures
    );
    assert!(r.failures[0].detail().contains("no counterexample"));
}

#[test]
fn blocker_2_every_parameter_set_must_reject_the_sabotage() {
    // The twin accepts the wrong model; the real instance rejects it.  The engine stops at the
    // first failing claim, so one run over the whole job list would call this "rejected".
    let mut d = Dummy::good();
    d.ignore_sabotage_of = Some(1);
    let (_dir, ctx) = fixture(&d);
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["sabotage-accepted", "sabotage-accepted"]);
    for f in &r.failures {
        assert!(f.detail().contains("width=2"), "{f}");
    }
}

// -------------------------------------------------------------------------- should-fix 3 --

#[test]
fn fix_3_the_declared_obligations_may_not_fall_below_the_minimum() {
    // The brick declares nothing: every obligation passes vacuously unless a minimum exists.
    let mut d = Dummy::good();
    for s in &mut d.sets {
        s.obligations.clear();
    }
    let (_dir, ctx) = fixture(&d);
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["obligation-missing"; 4], "{:?}", r.failures);
    assert!(r.failures[0].detail().contains("does not declare"));
    // declaring the miter only, for the real instance that fits the enumeration bound
    let mut d = Dummy::good();
    d.sets[0].obligations = vec!["miter".to_string()];
    let (_dir, ctx) = fixture(&d);
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["obligation-missing"]);
    assert!(r.failures[0].detail().contains("width4/exhaustive"));
}

#[test]
fn fix_3_the_minimum_follows_the_kind_and_the_role() {
    let set = |p: &str, role| kit::SetInfo {
        params: p.to_string(),
        module: String::new(),
        role,
        obligations: vec![],
    };
    // a twin is always enumerated; so is an instance whose inputs fit the bound (2w+1 <= 24)
    assert_eq!(
        minimum_obligations(&Brick, &set("width=2", Role::Twin)),
        ["miter", "exhaustive"]
    );
    assert_eq!(
        minimum_obligations(&Brick, &set("width=4", Role::Real)),
        ["miter", "exhaustive"]
    );
    assert_eq!(
        minimum_obligations(&Brick, &set("width=11", Role::Real)),
        ["miter", "exhaustive"]
    );
    // 2 * 12 + 1 = 25 input bits do not fit: the real instance needs only its miter
    assert_eq!(
        minimum_obligations(&Brick, &set("width=12", Role::Real)),
        ["miter"]
    );
    // ... but a twin of that size would still be asked to enumerate (and could not)
    assert_eq!(
        minimum_obligations(&Brick, &set("width=12", Role::Twin)),
        ["miter", "exhaustive"]
    );
    // a sequential brick's rows are read from the receipt by hw-proof itself
    let mut seq = Dummy::good();
    seq.kind = hw_proof::BrickKind::Seq;
    assert!(minimum_obligations(&seq, &set("width=4", Role::Real)).is_empty());
}

// -------------------------------------------------------------------------- should-fix 7 --

#[test]
fn fix_7_a_twin_is_enumerated_by_its_row_not_by_an_id_suffix() {
    let text = kit::receipt(&Brick, None).unwrap();
    let claims = verify_claims(&parse_receipt(&text).unwrap()).unwrap();
    assert!(check_roles(&Brick, &claims).is_empty());
    let twin_exhaustive = |c: &mut hw_proof::brick::VerifiedClaim| {
        c.rows
            .iter_mut()
            .find(|r| r.id.ends_with("width2/exhaustive"))
            .map(|r| {
                // the id still ends in /exhaustive; the row says it is not enumerated
                r.method = "sat-drat".to_string();
                r.text = r.text.replace("method enumerated", "method sat-drat");
            })
            .is_some()
    };
    let mut by_method = claims.clone();
    assert!(by_method.iter_mut().any(twin_exhaustive));
    let r = check_roles(&Brick, &by_method);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].name(), "twin-not-enumerated");
    // an enumeration that did not cover the whole domain is not `exhaustive` either
    let mut by_domain = claims.clone();
    for c in &mut by_domain {
        for row in &mut c.rows {
            if row.id.ends_with("width2/exhaustive") {
                row.text = row.text.replace("domain full", "domain partial");
            }
        }
    }
    let r = check_roles(&Brick, &by_domain);
    assert_eq!(names_of(&r), ["twin-not-enumerated"]);
}

fn names_of(r: &[Reason]) -> Vec<&'static str> {
    r.iter().map(|f| f.name()).collect()
}

// ------------------------------------------------------------------------------- notes --

#[test]
fn note_row_1_two_bricks_are_registered_together() {
    // two bricks whose modules share a name: each is fine alone, the registry refuses the pair
    let a = Dummy::good();
    let mut b = Dummy::good();
    b.name = "dummy-adder-two".to_string();
    let (_dir, ctx) = fixture(&a);
    assert!(conform(&a, &ctx).validated());
    let r = conform_among(&a, &[&a, &b], &ctx);
    assert_eq!(names(&r)[0], "registration", "{:?}", r.failures);
    assert!(r.failures[0].detail().contains("all 2 bricks"));
}

#[test]
fn note_a_lock_row_for_a_deleted_brick_is_stale() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    let mut text = std::fs::read_to_string(ctx.versions_path()).unwrap();
    text.push_str(
        "brick-version gone-brick v1 params width=4 module-sha hnlf-sha256:0000000000000000000000000000000000000000000000000000000000000000\n",
    );
    std::fs::write(ctx.versions_path(), text).unwrap();
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["lock-stale"], "{:?}", r.failures);
    assert!(r.failures[0].detail().contains("gone-brick"));
}

#[test]
fn note_row_3_an_empty_section_is_incomplete() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    let t = std::fs::read_to_string(ctx.contract_path(d.name())).unwrap();
    // empty the Timing section: keep its heading, drop its text up to the next heading
    let mut out = Vec::new();
    let mut in_timing = false;
    for l in t.lines() {
        if l.starts_with("## ") {
            in_timing = l == "## Timing";
        }
        if !in_timing || l.starts_with("## ") {
            out.push(l);
        }
    }
    std::fs::write(ctx.contract_path(d.name()), out.join("\n")).unwrap();
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["contract-incomplete"], "{:?}", r.failures);
    assert!(r.failures[0]
        .detail()
        .contains("`## Timing` section is empty"));
}

// ================================================================ the second review round ==

use brick_proofs::conform::{
    check_allowed_crates, check_models_crate, check_proofs_crate, MODELS_LIB_CODE,
};
use hnl_flat::FlatNetlist;

/// A brick whose `build` returns a different netlist than the one `prove` hands to the engine:
/// the adder with `cout` rewired to `sum[0]` (an honest mistake: the wrong function called).
struct Miswired(Dummy);

impl BrickProof for Miswired {
    fn time_dependent(&self) -> bool {
        false
    }
    fn no_size_parameter(&self) -> bool {
        false
    }
    fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
        None
    }
    fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
        None
    }
    fn name(&self) -> &str {
        self.0.name()
    }
    fn version(&self) -> u32 {
        1
    }
    fn kind(&self) -> hw_proof::BrickKind {
        self.0.kind()
    }
    fn sets(&self) -> Vec<kit::SetInfo> {
        self.0.sets()
    }
    fn build(&self, p: &str) -> Result<FlatNetlist, String> {
        let mut net = self.0.build(p)?;
        // outputs are `sum[w]`, `cout`: `cout` now carries the same bit as `sum[0]`
        let sum0 = net.outputs[0].bits[0];
        net.outputs[1].bits = vec![sum0];
        Ok(net)
    }
    fn hostile(&self) -> Vec<String> {
        self.0.hostile()
    }
    fn model_files(&self) -> Vec<(String, String)> {
        self.0.model_files()
    }
    fn sabotages(&self) -> Vec<String> {
        self.0.sabotages()
    }
    fn prove(&self, s: Option<usize>, e: &mut kit::Engine<'_>) -> Result<String, Failure> {
        // the inner brick proves its own, correct, netlist
        self.0.prove(s, e)
    }
}

#[test]
fn b2_the_proved_netlist_must_be_the_netlist_build_returns() {
    let w = Miswired(Dummy::good());
    // the lock and the receipt agree with each other, as in the review: both come from the brick
    let (_dir, ctx) = fixture(&w);
    let r = conform(&w, &ctx);
    assert!(!r.validated());
    // (row 5c cannot sweep claims that are not about `build`'s netlist either: `sweep-not-run`)
    assert!(
        r.failures
            .iter()
            .all(|f| matches!(f.name(), "netlist-not-built" | "sweep-not-run")),
        "{:?}",
        r.failures
    );
    // the claims (row 4) and the sabotage runs (row 5) each say so, for each parameter set
    let claims = r
        .failures
        .iter()
        .filter(|f| f.detail().contains("the claim for width="))
        .count();
    let sabotage = r
        .failures
        .iter()
        .filter(|f| f.detail().contains("sabotage `"))
        .count();
    assert_eq!(claims, 2, "{:?}", r.failures);
    assert_eq!(sabotage, 4, "{:?}", r.failures);
    // row 4 alone: the receipt's module-sha is not the digest of build(params)
    let text = kit::receipt(&w, None).unwrap();
    let registry = kit::registry(&[&w]).unwrap();
    let (found, _) = check_claims(&w, &registry, &text);
    assert_eq!(
        found.iter().map(|f| f.name()).collect::<Vec<_>>(),
        ["netlist-not-built", "netlist-not-built"]
    );
}

#[test]
fn b2_every_receipt_row_must_be_about_the_built_module() {
    // only the rows' module-sha is altered; the brick-claim lines still carry the right digest
    let w = Dummy::good();
    let text = kit::receipt(&w, None).unwrap();
    let registry = kit::registry(&[&w]).unwrap();
    let (clean, _) = check_claims(&w, &registry, &text);
    assert!(clean.is_empty(), "{clean:?}");
    let mut done = false;
    let altered: Vec<String> = text
        .lines()
        .map(|l| {
            if !done && l.starts_with("claim ") {
                done = true;
                let at =
                    l.find(" module-sha hnlf-sha256:").unwrap() + " module-sha hnlf-sha256:".len();
                format!("{}{}{}", &l[..at], "0".repeat(64), &l[at + 64..])
            } else {
                l.to_string()
            }
        })
        .collect();
    let (found, _) = check_claims(&w, &registry, &(altered.join("\n") + "\n"));
    assert!(
        found
            .iter()
            .any(|f| matches!(f.name(), "netlist-not-built" | "prove-failed")),
        "{found:?}"
    );
    // (the receipt reader already refuses rows about different modules, `prove-failed`; the
    // comparison with build() is the second line of defence, for a reader that stops doing so)
}

#[test]
fn b2_a_sabotage_claim_must_name_a_registered_parameter_set() {
    // sabotage claims whose ids belong to no registered parameter set
    struct WrongId(Dummy);
    impl BrickProof for WrongId {
        fn time_dependent(&self) -> bool {
            false
        }
        fn no_size_parameter(&self) -> bool {
            false
        }
        fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
            None
        }
        fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
            None
        }
        fn name(&self) -> &str {
            self.0.name()
        }
        fn version(&self) -> u32 {
            1
        }
        fn kind(&self) -> hw_proof::BrickKind {
            self.0.kind()
        }
        fn sets(&self) -> Vec<kit::SetInfo> {
            self.0.sets()
        }
        fn build(&self, p: &str) -> Result<FlatNetlist, String> {
            self.0.build(p)
        }
        fn hostile(&self) -> Vec<String> {
            self.0.hostile()
        }
        fn model_files(&self) -> Vec<(String, String)> {
            self.0.model_files()
        }
        fn sabotages(&self) -> Vec<String> {
            vec!["elsewhere".to_string()]
        }
        fn prove(&self, s: Option<usize>, e: &mut kit::Engine<'_>) -> Result<String, Failure> {
            if s.is_none() {
                return self.0.prove(s, e);
            }
            let sets = self.sets();
            let nets: Vec<_> = sets
                .iter()
                .map(|x| self.build(&x.params).unwrap())
                .collect();
            let model = brick_models::models::ripple_adder::AdderModel::wrong(
                4,
                brick_models::models::ripple_adder::Fault::CarryOutDropped,
            );
            let jobs: Vec<Job<'_>> = nets
                .iter()
                .map(|net| Job {
                    claim: hw_proof::Claim::comb("gate/brick/other-brick/width4", "", &model),
                    net,
                })
                .collect();
            e(&jobs)
        }
    }
    let w = WrongId(Dummy::good());
    let (_dir, ctx) = fixture(&w);
    let r = conform(&w, &ctx);
    assert!(
        r.failures
            .iter()
            .any(|f| f.name() == "netlist-not-built" && f.detail().contains("any registered")),
        "{:?}",
        r.failures
    );
}

#[test]
fn b3_the_models_crate_is_the_crate_whose_files_were_hashed() {
    let d = Dummy::good();
    assert!(check_models_crate(&real_ctx()).is_empty());
    // lib.rs in its fixed form is accepted whatever its comments and layout say
    let (_dir, ctx) = fixture(&d);
    assert!(check_models_crate(&ctx).is_empty());
    let lib = ctx.packages_root.join("brick-models/src/lib.rs");
    let good = std::fs::read_to_string(&lib).unwrap();
    assert!(good.contains(&MODELS_LIB_CODE.replace(" pub", "\npub")[..20]));
    // the review's counterexample: cargo compiles shadow/mod.rs while conform hashes the pristine file
    for planted in [
        "#![forbid(unsafe_code)]\npub mod capabilities;\n#[path = \"shadow/mod.rs\"]\npub mod models;\n",
        "#![forbid(unsafe_code)]\npub mod capabilities;\npub mod models;\npub mod extra;\n",
        "#![forbid(unsafe_code)]\npub mod capabilities;\npub mod models;\ninclude!(\"x.rs\");\n",
        "#![forbid(unsafe_code)]\npub mod capabilities;\npub mod models;\nmacro_rules! m { () => {} }\n",
        "#![forbid(unsafe_code)]\npub mod capabilities;\npub mod models;\npub use hw_proof::Spec;\n",
        "pub mod capabilities;\npub mod models;\n",
        "",
    ] {
        std::fs::write(&lib, planted).unwrap();
        let found = check_models_crate(&ctx);
        assert!(
            found.iter().any(|f| f.name() == "model-crate-layout"
                && f.detail().contains("src/lib.rs is not exactly")),
            "{planted}: {found:?}"
        );
        assert_eq!(names(&conform(&d, &ctx))[0], "model-crate-layout");
    }
    // comments and whitespace do not matter
    std::fs::write(
        &lib,
        "//! docs\n#![forbid(unsafe_code)]\n\n/// c\npub mod capabilities;   // x\npub  mod models ;\n",
    )
    .unwrap();
    assert!(check_models_crate(&ctx).is_empty());
    std::fs::write(&lib, good).unwrap();
}

#[test]
fn b3_the_models_manifest_has_no_other_crate_root() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    let manifest = ctx.packages_root.join("brick-models/Cargo.toml");
    let good = std::fs::read_to_string(&manifest).unwrap();
    // (text planted, where, a word the finding must show).  `top` is before the first table,
    // `end` after the last one, `package` inside [package].
    let cases: [(&str, &str, &str); 20] = [
        ("[lib]\npath = \"shadow/lib.rs\"\n", "end", "lib"),
        ("[ lib ]\npath = \"shadow/lib.rs\"\n", "end", "lib"),
        ("[\"lib\"]\npath = \"shadow/lib.rs\"\n", "end", "lib"),
        ("[ 'lib' ]\npath = \"shadow/lib.rs\"\n", "end", "lib"),
        ("[[bin]]\nname = \"x\"\npath = \"x.rs\"\n", "end", "bin"),
        ("[[ bin ]]\nname = \"x\"\n", "end", "bin"),
        ("[[example]]\nname = \"x\"\n", "end", "example"),
        ("[[test]]\nname = \"x\"\n", "end", "test"),
        ("[[bench]]\nname = \"x\"\n", "end", "bench"),
        ("lib = { path = \"shadow/lib.rs\" }\n", "top", "lib"),
        ("lib . path = \"shadow/lib.rs\"\n", "top", "lib"),
        ("\"build\" = \"build.rs\"\n", "top", "build"),
        ("build = \"build.rs\"\n", "package", "package.build"),
        ("autolib = false\n", "package", "package.autolib"),
        ("autobins = true\n", "package", "package.autobins"),
        ("workspace = \"../other\"\n", "package", "package.workspace"),
        (
            "[target.'cfg(unix)'.lib]\npath = \"x.rs\"\n",
            "end",
            "target",
        ),
        ("[features]\nx = []\n", "end", "features"),
        (
            "package = { name = \"x\", build = \"b.rs\" }\n",
            "top",
            "inline table",
        ),
        ("serde = \"1\"\n", "end", "by version or git"),
    ];
    for (planted, place, word) in cases {
        let text = match place {
            "top" => format!("{planted}{good}"),
            "package" => good.replacen("[package]\n", &format!("[package]\n{planted}"), 1),
            _ => {
                // `serde` belongs under [dependencies], the tables go last
                let tail = if word == "by version or git" {
                    good.clone()
                } else {
                    format!("{good}\n")
                };
                format!("{tail}{planted}")
            }
        };
        std::fs::write(&manifest, &text).unwrap();
        let found = check_models_crate(&ctx);
        assert!(
            found
                .iter()
                .any(|f| f.name() == "model-crate-layout" && f.detail().contains(word)),
            "{planted:?} at {place}: {found:?}"
        );
    }
    std::fs::write(&manifest, good).unwrap();
    assert!(check_models_crate(&ctx).is_empty());
}

#[test]
fn s1_an_auto_detected_build_script_is_refused() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    let krate = ctx.packages_root.join("brick-models");
    std::fs::write(krate.join("build.rs"), "fn main() {}").unwrap();
    let found = check_models_crate(&ctx);
    assert!(
        found
            .iter()
            .any(|f| f.name() == "model-crate-layout" && f.detail().contains("build.rs")),
        "{found:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_linked_models_directory_or_src_is_not_a_directory() {
    let d = Dummy::good();
    let (dir, ctx) = fixture(&d);
    let src = ctx.packages_root.join("brick-models/src");
    // models/ replaced by a link to a real copy
    let elsewhere = dir.path().join("elsewhere");
    std::fs::rename(src.join("models"), &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, src.join("models")).unwrap();
    let found = check_models_crate(&ctx);
    assert!(
        found
            .iter()
            .any(|f| f.name() == "model-crate-layout" && f.detail().contains("src/models")),
        "{found:?}"
    );
    // and src/ itself
    std::fs::remove_file(src.join("models")).unwrap();
    std::fs::rename(&elsewhere, src.join("models")).unwrap();
    let krate = ctx.packages_root.join("brick-models");
    let real = dir.path().join("real-src");
    std::fs::rename(krate.join("src"), &real).unwrap();
    std::os::unix::fs::symlink(&real, krate.join("src")).unwrap();
    let found = check_models_crate(&ctx);
    assert!(
        found
            .iter()
            .any(|f| f.name() == "model-crate-layout" && f.detail().contains("src is not")),
        "{found:?}"
    );
}

#[test]
fn b1_a_sibling_module_of_brick_proofs_cannot_hold_a_model() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    assert!(check_proofs_crate(&ctx).is_empty());
    let src = ctx.program_dir.join("src");
    std::fs::write(src.join("shared.rs"), "").unwrap();
    std::fs::create_dir(src.join("more")).unwrap();
    std::fs::write(src.join("bricks/notes.txt"), "").unwrap();
    let found = check_proofs_crate(&ctx);
    let msgs: Vec<&str> = found.iter().map(|f| f.detail()).collect();
    assert!(msgs.iter().any(|m| m.contains("src/shared.rs")), "{msgs:?}");
    assert!(msgs.iter().any(|m| m.contains("src/more")), "{msgs:?}");
    assert!(
        msgs.iter().any(|m| m.contains("bricks/notes.txt")),
        "{msgs:?}"
    );
    assert!(found.iter().all(|f| f.name() == "model-crate-layout"));
}

#[test]
fn n_the_receipt_is_the_engines_text_not_the_bricks() {
    // a brick whose `prove` returns the engine's receipt with one byte changed, and one that
    // never calls the engine and returns text of its own
    struct Writes(Dummy, bool);
    impl BrickProof for Writes {
        fn time_dependent(&self) -> bool {
            false
        }
        fn no_size_parameter(&self) -> bool {
            false
        }
        fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
            None
        }
        fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
            None
        }
        fn name(&self) -> &str {
            self.0.name()
        }
        fn version(&self) -> u32 {
            1
        }
        fn kind(&self) -> hw_proof::BrickKind {
            self.0.kind()
        }
        fn sets(&self) -> Vec<kit::SetInfo> {
            self.0.sets()
        }
        fn build(&self, p: &str) -> Result<FlatNetlist, String> {
            self.0.build(p)
        }
        fn hostile(&self) -> Vec<String> {
            self.0.hostile()
        }
        fn model_files(&self) -> Vec<(String, String)> {
            self.0.model_files()
        }
        fn sabotages(&self) -> Vec<String> {
            self.0.sabotages()
        }
        fn prove(&self, s: Option<usize>, e: &mut kit::Engine<'_>) -> Result<String, Failure> {
            if self.1 {
                return Ok("hw-proof 1\n".to_string());
            }
            self.0
                .prove(s, e)
                .map(|t| t.replacen("bounded -", "bounded 0", 1))
        }
    }
    for never_calls_engine in [false, true] {
        let w = Writes(Dummy::good(), never_calls_engine);
        let e = kit::receipt(&w, None).unwrap_err().to_string();
        assert!(e.contains("not the text of the engine"), "{e}");
    }
}

#[test]
fn b3_nothing_else_lives_in_the_models_crate() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    let src = ctx.packages_root.join("brick-models/src");
    // a stray file, a stray directory (the `shadow/` of the review), a model file that is a link
    std::fs::write(src.join("extra.rs"), "").unwrap();
    std::fs::create_dir(src.join("shadow")).unwrap();
    let found = check_models_crate(&ctx);
    let msgs: Vec<&str> = found.iter().map(|f| f.detail()).collect();
    assert!(msgs.iter().any(|m| m.contains("src/extra.rs")), "{msgs:?}");
    assert!(msgs.iter().any(|m| m.contains("src/shadow")), "{msgs:?}");
    std::fs::remove_file(src.join("extra.rs")).unwrap();
    std::fs::remove_dir(src.join("shadow")).unwrap();
    // a directory inside models/ is refused by the listing
    std::fs::create_dir(src.join("models/sub")).unwrap();
    assert!(check_models_crate(&ctx)
        .iter()
        .any(|f| f.name() == "model-crate-layout" && f.detail().contains("not a regular file")));
    std::fs::remove_dir(src.join("models/sub")).unwrap();
    // capabilities.rs may not hide code
    std::fs::write(src.join("capabilities.rs"), "mod shadow;\n").unwrap();
    assert!(check_models_crate(&ctx)
        .iter()
        .any(|f| f.name() == "model-crate-layout" && f.detail().contains("capabilities.rs")));
    // the generated models/mod.rs stays index-checked
    std::fs::copy(
        packages_root().join("brick-models/src/capabilities.rs"),
        src.join("capabilities.rs"),
    )
    .unwrap();
    std::fs::write(
        src.join("models/mod.rs"),
        "pub mod dummy_adder;\npub mod ghost;\n",
    )
    .unwrap();
    let found = check_models_crate(&ctx);
    assert_eq!(
        found.iter().map(|f| f.name()).collect::<Vec<_>>(),
        ["index-stale"]
    );
    // and a missing crate is a finding, not a skip
    let mut gone = ctx.clone();
    gone.packages_root = ctx.packages_root.join("nowhere");
    assert!(check_models_crate(&gone).len() >= 3);
}

#[test]
fn n3_a_placeholder_is_not_a_section() {
    let d = Dummy::good();
    for placeholder in ["TBD", "TODO", "tbd", "-", "  todo  "] {
        let (_dir, ctx) = fixture(&d);
        let t = std::fs::read_to_string(ctx.contract_path(d.name())).unwrap();
        let mut out = Vec::new();
        let mut in_timing = false;
        for l in t.lines() {
            if l.starts_with("## ") {
                in_timing = l == "## Timing";
                out.push(l);
                if in_timing {
                    out.push(placeholder);
                }
            } else if !in_timing {
                out.push(l);
            }
        }
        std::fs::write(ctx.contract_path(d.name()), out.join("\n")).unwrap();
        let r = conform(&d, &ctx);
        assert_eq!(names(&r), ["contract-incomplete"], "{placeholder}");
        assert!(r.failures[0].detail().contains("section is empty"));
    }
}

#[test]
fn b1_the_model_must_come_from_brick_models_by_every_path() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    let src = ctx.program_dir.join("src/bricks/dummy_adder.rs");
    let own = "use brick_models::models::dummy_adder::{native, AdderModel, Fault};\n";
    // the review's sibling module, and every other way to reach a model not in brick-models
    for planted in [
        "use crate::shared::{AdderModel2, Fault};\n",
        "use crate::bricks::other::Model;\n",
        "use crate::conform::Thing;\n",
        "use super::other::Model;\n",
        "use self::local::Model;\n",
        "use shared::Model;\n",
        "use ::shared::Model;\n",
        "use brick_models::models::other::Model;\n",
        "use brick_models::capabilities::Model;\n",
        "use brick_proofs::shared::Model;\n",
        "use hw_proof::*;\n",
        "use hw_proof::{x, y}; use {a, b};\n",
        "fn f() { let m = crate::shared::AdderModel::wrong(4); }\n",
        "fn f() { let m = shared::Model::new(); }\n",
        "fn f() { let m = ::shared::Model::new(); }\n",
        "fn f() { let m = brick_proofs::shared::Model::new(); }\n",
        "fn f() { let m = brick_models::models::other::Model::new(); }\n",
        // shadowing what brick-models gave
        "fn f(w: usize) { let native = |w: usize| move |io| g(io); c.with_native(native(w)); }\n",
        "fn native(w: usize) {}\n",
        "fn f() { let native = other(); }\n",
        "fn f(native: usize) {}\n",
        "fn f() { let (native, x) = y; }\n",
        "fn f() { g(|native| native(1)); }\n",
        "use other::thing as native;\n",
        "fn f() { let g = move |w: usize| w; }\n",
        "fn f(c: Claim) { c.with_env_parts(\"env/cin\", |_, io| io, |_, io| io); }\n",
        "fn f() { let c = Claim::from_parts(1, 2, |a, b| a, |a, b| b); }\n",
        "struct AdderModel;\n",
        "fn f() { let AdderModel = 1; }\n",
    ] {
        std::fs::write(&src, format!("{own}{planted}")).unwrap();
        let r = conform(&d, &ctx);
        assert!(
            !r.failures.is_empty() && r.failures.iter().all(|f| f.name() == "model-in-brick"),
            "{planted}: {:?}",
            r.failures
        );
    }
    // what the real brick does is fine: the allowed roots, prelude paths, its own imports
    let fine = format!(
        "{own}use crate::kit::{{claim_id, BrickProof}};\nuse brick_kit::Params;\nuse hw_proof::{{Claim, Job}};\nuse hnl_flat::FlatNetlist;\nuse std::collections::BTreeMap;\n\
         fn f(c: Claim, w: usize) {{ let m = AdderModel::wrong(w, Fault::None); let v: Vec<u8> = Vec::new(); let p = Params::new(); let n = crate::kit::claim_id(1); let x = std::cmp::max(1, 2); let y = hw_proof::Claim::comb(); c.with_native(native(w)); }}\n"
    );
    std::fs::write(&src, fine).unwrap();
    assert!(
        check_brick_source(&d, &ctx).is_empty(),
        "{:?}",
        check_brick_source(&d, &ctx)
    );
}

// ------------------------------------------------------------------------------ round 4 --

#[test]
fn r4_a_model_in_an_allowed_crate_is_refused() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    assert!(check_allowed_crates(&ctx).is_empty());
    let pk = ctx.packages_root.clone();
    let w = |rel: &str, text: &str| {
        std::fs::create_dir_all(pk.join(rel).parent().unwrap()).unwrap();
        std::fs::write(pk.join(rel), text).unwrap();
    };
    // (1) an hnl-* crate that depends on hw-proof (directly, and through another crate)
    w(
        "hnl-bricks-evil/Cargo.toml",
        "[package]\nname = \"hnl-bricks-evil\"\n[dependencies]\nhw-proof = { path = \"../hw-proof\" }\n",
    );
    let found = check_allowed_crates(&ctx);
    assert!(
        found.iter().any(|f| f.name() == "model-in-brick"
            && f.detail().contains("hnl-bricks-evil reaches hw-proof")),
        "{found:?}"
    );
    std::fs::remove_dir_all(pk.join("hnl-bricks-evil")).unwrap();
    w(
        "hnl-mid/Cargo.toml",
        "[package]\nname = \"hnl-mid\"\n[dependencies]\nlink = { path = \"../link\" }\n",
    );
    w(
        "link/Cargo.toml",
        "[package]\nname = \"link\"\n[dependencies]\nhw-proof = { path = \"../hw-proof\" }\n",
    );
    assert!(check_allowed_crates(&ctx)
        .iter()
        .any(|f| f.detail().contains("hnl-mid reaches hw-proof")));
    std::fs::remove_dir_all(pk.join("hnl-mid")).unwrap();
    // (2) brick-kit holds an `impl Spec for`, in a file and in a nested directory
    for (file, text, hit) in [
        ("lib.rs", "pub struct Evil;\nimpl hw_proof::Spec for Evil {}\n", true),
        ("deep/er/x.rs", "impl<D> Pred for Evil<D> { }\n", true),
        ("a.rs", "use hw_proof::Spec as S;\n", true),
        // comments, strings, a bound and a use are not an implementation
        ("b.rs", "// impl Spec for X\nconst S: &str = \"impl Spec for X\";\nfn f<T: Spec>(t: T) {}\nuse hw_proof::Spec;\nimpl Clone for Y { }\n", false),
    ] {
        w(&format!("brick-kit/src/{file}"), text);
        let found = check_allowed_crates(&ctx);
        assert_eq!(
            found.iter().any(|f| f.name() == "model-in-brick"),
            hit,
            "{file}: {found:?}"
        );
        std::fs::remove_file(pk.join("brick-kit/src").join(file)).unwrap();
    }
    assert!(check_allowed_crates(&ctx).is_empty());
}

#[test]
fn r4_no_module_of_brick_proofs_can_host_a_model() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    let src = ctx.program_dir.join("src");
    for module in ["io.rs", "kit.rs", "lib.rs", "cli.rs"] {
        std::fs::write(
            src.join(module),
            "impl Spec for crate::bricks::ripple_adder::Marker {}\n",
        )
        .unwrap();
        let found = check_proofs_crate(&ctx);
        assert!(
            found
                .iter()
                .any(|f| f.name() == "model-in-brick" && f.detail().contains(module)),
            "{module}: {found:?}"
        );
        // a string or comment that says it is not an implementation
        std::fs::write(
            src.join(module),
            "// impl Spec for X\nconst S: &str = \"impl Pred for X\";\n",
        )
        .unwrap();
        assert!(check_proofs_crate(&ctx).is_empty());
        std::fs::remove_file(src.join(module)).unwrap();
    }
}

#[test]
fn r4_an_exhaustive_row_the_minimum_demands_is_enumerated_over_the_full_domain() {
    let text = kit::receipt(&Brick, None).unwrap();
    let claims = verify_claims(&parse_receipt(&text).unwrap()).unwrap();
    assert!(check_roles(&Brick, &claims).is_empty());
    // the real instance's exhaustive row says it was restricted (an environment in the claim)
    let mut restricted = claims.clone();
    for c in &mut restricted {
        for row in &mut c.rows {
            if row.id.ends_with("width4/exhaustive") {
                row.text = row.text.replace("domain full", "domain restricted");
            }
        }
    }
    assert_eq!(
        names_of(&check_roles(&Brick, &restricted)),
        ["exhaustive-not-full"]
    );
    let mut by_method = claims.clone();
    for c in &mut by_method {
        for row in &mut c.rows {
            if row.id.ends_with("width4/exhaustive") {
                row.method = "sat-drat".to_string();
            }
        }
    }
    assert_eq!(
        names_of(&check_roles(&Brick, &by_method)),
        ["exhaustive-not-full"]
    );
}

/// Security review, round 4 (LOW): a `brick-kit/src` tree of empty directories adds no `.rs` file
/// to count, so the walk must also count the directories it enters.
#[test]
fn r4_a_tree_of_empty_directories_is_bounded() {
    let d = Dummy::good();
    let (_dir, ctx) = fixture(&d);
    let src = ctx.packages_root.join("brick-kit/src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("lib.rs"), "pub fn ok() {}\n").unwrap();
    for i in 0..300 {
        std::fs::create_dir_all(src.join(format!("d{i}"))).unwrap();
    }
    let found = check_allowed_crates(&ctx);
    assert!(
        found.iter().any(|f| f.name() == "model-crate-layout"
            && f.detail().contains("nested or large beyond the scan")),
        "{found:?}"
    );
}

// ------------------------------------------------------------------------ row 5c, the sweep --

#[test]
fn row_5c_sweeps_every_registered_instance_of_every_brick_with_no_survivor() {
    let all = brick_proofs::bricks::all();
    let among: Vec<&dyn BrickProof> = all.iter().map(|b| b.as_ref()).collect();
    for b in &among {
        let r = brick_proofs::conform::conform_among(*b, &among, &real_ctx());
        assert!(r.validated(), "{:?}", r.failures);
        assert!(
            r.passed.iter().any(|p| p.starts_with("5c ")),
            "{:?}",
            r.passed
        );
        // one summary line per registered parameter set, the real instance among them
        let heads: Vec<&String> = r
            .notes
            .iter()
            .filter(|n| n.contains(": sweep ") && n.contains(" mutants against "))
            .collect();
        assert_eq!(heads.len(), b.sets().len(), "{:?}", r.notes);
        assert!(heads.iter().any(|n| n.contains("(real)")));
        for h in &heads {
            assert!(h.contains(" 0 survivors, score "), "{h}");
        }
        // the score by catalogue name is printed, and no line says more than the ladder allows.
        // Which names a set must show depends on its netlist and nothing else: every name of
        // its catalogue, `Stuck` exactly when it has a cell, `FlopSibling` exactly when it has
        // a flop.
        for set in b.sets() {
            let net = b.build(&set.params).unwrap();
            let head = format!("{} (", set.params);
            let start = r
                .notes
                .iter()
                .position(|n| n.starts_with(&head) && n.contains(": sweep "))
                .unwrap();
            let scored: std::collections::BTreeSet<&str> = r.notes[start + 1..]
                .iter()
                .take_while(|n| n.starts_with("  "))
                .filter(|n| n.contains(" mutants ") && n.contains("score "))
                .filter_map(|n| n.split_whitespace().next())
                .collect();
            for m in hw_proof::mutate::catalogue(&net, usize::MAX) {
                assert!(
                    scored.contains(m.name()),
                    "{} {}: no score for {}",
                    b.name(),
                    set.params,
                    m.name()
                );
            }
            for (name, want) in [
                ("Stuck", !net.cells.is_empty()),
                ("FlopSibling", !net.flops.is_empty()),
            ] {
                assert_eq!(
                    scored.contains(name),
                    want,
                    "{} {}: {name} in {scored:?}",
                    b.name(),
                    set.params
                );
            }
        }
        let text = r.lines().join("\n").to_lowercase();
        assert!(!text.contains("proved"), "{text}");
    }
}

/// The twin of the third vga set has a redundant gate: its sweep names one equivalent mutant,
/// not zero, and the gate still passes (the miter is UNSAT with a DRAT certificate).
#[test]
fn row_5c_an_equivalent_mutant_is_counted_out_of_the_score_and_the_gate_passes() {
    let all = brick_proofs::bricks::all();
    let list: Vec<&dyn BrickProof> = all.iter().map(|b| b.as_ref()).collect();
    let vga = brick_proofs::bricks::vga_timing::Brick;
    let r = brick_proofs::conform::conform_among(&vga, &list, &real_ctx());
    assert!(r.validated(), "{:?}", r.failures);
    assert!(
        r.notes.iter().any(|n| n
            .contains(" 1 equivalent everywhere, 0 equivalent only under Env/Inv, 0 survivors")),
        "{:?}",
        r.notes
    );
}

fn planted_live_mutant_report() -> hw_proof::sweep::SweepReport {
    use brick_models::models::ripple_adder::{native, AdderModel};
    let net = Brick.build("width=2").unwrap();
    let model = AdderModel::wrong(2, brick_models::models::ripple_adder::Fault::None);
    let claim = hw_proof::Claim::comb("gate/t/adder", "", &model).with_native(native(2));
    let cfg = hw_proof::sweep::SweepConfig::default();
    // blind to the first edit of the catalogue, which really changes the adder
    let blind = hw_proof::mutate::catalogue(&net, 10_000)[0].clone();
    hw_proof::sweep::sweep_with(&net, &[&claim], &cfg, |n, m| {
        if *m == blind {
            Ok(hw_proof::sweep::Detected::Passed)
        } else {
            hw_proof::sweep::check_claims(&[&claim], n, &cfg)
        }
    })
    .unwrap()
}

#[test]
fn row_5c_a_survivor_fails_the_gate_with_its_own_name() {
    let report = planted_live_mutant_report();
    assert!(!report.passes());
    let (why, lines) = brick_proofs::conform::sweep_outcome("width=2", "real", &report, None);
    assert_eq!(why.len(), 1);
    assert_eq!(why[0].name(), "sweep-survivor");
    let d = why[0].detail();
    assert!(
        d.contains("width=2 (real): 1 of ") && d.contains("mutants survive"),
        "{d}"
    );
    assert!(d.contains("differs from the original"), "{d}");
    assert!(lines.iter().any(|l| l.contains("SURVIVOR")));
    // and the same sweep without the blind spot passes the gate
    let net = Brick.build("width=2").unwrap();
    let model = brick_models::models::ripple_adder::AdderModel::wrong(
        2,
        brick_models::models::ripple_adder::Fault::None,
    );
    let claim = hw_proof::Claim::comb("gate/t/adder", "", &model);
    let ok =
        hw_proof::sweep::sweep(&net, &[&claim], &hw_proof::sweep::SweepConfig::default()).unwrap();
    assert!(
        brick_proofs::conform::sweep_outcome("width=2", "twin", &ok, None)
            .0
            .is_empty()
    );
}

#[test]
fn row_5c_a_sweep_with_nothing_to_sweep_is_not_run() {
    let mut report = planted_live_mutant_report();
    report.mutants.clear();
    let (why, _) = brick_proofs::conform::sweep_outcome("width=2", "twin", &report, None);
    assert_eq!(why.len(), 1);
    assert_eq!(why[0].name(), "sweep-not-run");
    assert!(why[0].detail().contains("nothing was swept"));
}

#[test]
fn row_5c_a_sweep_that_cannot_run_is_not_a_pass() {
    // prove never reaches the engine
    let mut d = Dummy::good();
    d.no_engine = true;
    let (_dir, ctx) = fixture_lenient(&d);
    let r = conform(&d, &ctx);
    assert!(names(&r).contains(&"sweep-not-run"), "{:?}", names(&r));
    assert!(r
        .failures
        .iter()
        .any(|f| f.name() == "sweep-not-run" && f.detail().contains("never reached the engine")));
    // the claims run on another parameter set's netlist
    let mut d = Dummy::good();
    d.claims_on_other_net = true;
    let (_dir, ctx) = fixture_lenient(&d);
    let r = conform(&d, &ctx);
    assert!(r
        .failures
        .iter()
        .any(|f| f.name() == "sweep-not-run" && f.detail().contains("not build(width=4)")));
    // a registered parameter set has no claim
    let mut d = Dummy::good();
    d.drop_set_claim = true;
    let (_dir, ctx) = fixture_lenient(&d);
    let r = conform(&d, &ctx);
    assert!(r
        .failures
        .iter()
        .any(|f| f.name() == "sweep-not-run"
            && f.detail().contains("no claim for this parameter set")));
    // the claim does not hold on the unmutated netlist (here the engine finds the native and the
    // concrete forms of the wrong model disagree): nothing to compare mutants with
    let mut d = Dummy::good();
    d.wrong_model = true;
    let (_dir, ctx) = fixture_lenient(&d);
    let r = conform(&d, &ctx);
    assert!(
        r.failures
            .iter()
            .any(|f| f.name() == "sweep-not-run" && f.detail().contains("width=4 (real)")),
        "{:?}",
        r.failures
    );
}

// ------------------------------------------------- row 5c: what the gate is made of --

#[test]
fn row_5c_names_the_kill_count_not_only_the_survivor_count() {
    let all = brick_proofs::bricks::all();
    let among: Vec<&dyn BrickProof> = all.iter().map(|b| b.as_ref()).collect();
    let r = brick_proofs::conform::conform_among(&Brick, &among, &real_ctx());
    assert!(r.validated(), "{:?}", r.failures);
    for n in r.notes.iter().filter(|n| n.contains(" mutants against ")) {
        assert!(n.contains(" killed of "), "{n}");
        assert!(n.contains("equivalent only under Env/Inv"), "{n}");
    }
    // and the enumeration count of every sweep is printed
    assert!(r
        .notes
        .iter()
        .any(|n| n.contains("enumeration cross-check:") && n.contains("pairs enumerated")));
}

#[test]
fn row_5c_equivalent_only_under_env_inv_fails_unless_the_brick_says_why() {
    // claims narrowed to one input point: nearly every edit is invisible under them
    let mut d = Dummy::good();
    d.narrow_env = true;
    let (_dir, ctx) = fixture_lenient(&d);
    let r = conform(&d, &ctx);
    let hit: Vec<&brick_proofs::conform::Reason> = r
        .failures
        .iter()
        .filter(|f| f.name() == "sweep-constrained-equivalent")
        .collect();
    assert!(!hit.is_empty(), "{:?}", r.failures);
    assert!(hit[0].detail().contains("killed of"), "{}", hit[0].detail());
    assert!(
        hit[0].detail().contains("no justification"),
        "{}",
        hit[0].detail()
    );
    // the brick's own statement, pinned to the observed count of each instance: no failure, and
    // it is printed
    let counts: Vec<(String, usize, String)> = Dummy::good()
        .sets
        .iter()
        .map(|s| {
            let w: usize = s.params.trim_start_matches("width=").parse().unwrap();
            (
                s.params.clone(),
                narrow_constrained_count(w),
                "the environment admits one point on purpose".to_string(),
            )
        })
        .collect();
    assert!(counts.iter().all(|(_, n, _)| *n > 0), "{counts:?}");
    let mut d = Dummy::good();
    d.narrow_env = true;
    d.justification = counts.clone();
    let (_dir, ctx) = fixture_lenient(&d);
    let r = conform(&d, &ctx);
    assert!(
        !r.failures
            .iter()
            .any(|f| f.name() == "sweep-constrained-equivalent"),
        "{:?}",
        r.failures
    );
    assert!(r.notes.iter().any(|n| n
        .contains("equivalent only under Env/Inv, justified by the brick: the environment admits one point on purpose")));
    // a count that is not the observed one fails, both ways
    for delta in [1usize, 0] {
        let mut d = Dummy::good();
        d.narrow_env = true;
        d.justification = counts
            .iter()
            .map(|(p, n, w)| (p.clone(), if delta == 1 { n + 1 } else { n - 1 }, w.clone()))
            .collect();
        let (_dir, ctx) = fixture_lenient(&d);
        let r = conform(&d, &ctx);
        assert!(
            r.failures
                .iter()
                .any(|f| f.name() == "sweep-constrained-equivalent"
                    && f.detail().contains("but the sweep observed")),
            "{:?}",
            r.failures
        );
    }
    // an empty reason is refused
    let mut d = Dummy::good();
    d.narrow_env = true;
    d.justification = counts
        .iter()
        .map(|(p, n, _)| (p.clone(), *n, "  ".to_string()))
        .collect();
    let (_dir, ctx) = fixture_lenient(&d);
    let r = conform(&d, &ctx);
    assert!(
        r.failures
            .iter()
            .any(|f| f.name() == "sweep-constrained-equivalent"
                && f.detail().contains("empty reason"))
    );
    // a stale statement (the claims are not narrow, the brick says they are) fails
    let mut d = Dummy::good();
    d.justification = counts.clone();
    let (_dir, ctx) = fixture_lenient(&d);
    let r = conform(&d, &ctx);
    assert!(
        r.failures
            .iter()
            .any(|f| f.name() == "sweep-constrained-equivalent"
                && f.detail().contains("a stale justification")),
        "{:?}",
        r.failures
    );
}

#[test]
fn row_5c_a_twin_must_be_enumerated_in_full_but_the_real_instance_need_not_be() {
    let net = Brick.build("width=2").unwrap();
    let model = brick_models::models::ripple_adder::AdderModel::wrong(
        2,
        brick_models::models::ripple_adder::Fault::None,
    );
    let claim = hw_proof::Claim::comb("gate/t/adder", "", &model);
    let sat_only = hw_proof::sweep::SweepConfig {
        enum_work_cap: 0,
        ..hw_proof::sweep::SweepConfig::default()
    };
    let report = hw_proof::sweep::sweep(&net, &[&claim], &sat_only).unwrap();
    let (why, lines) = brick_proofs::conform::sweep_outcome("width=2", "twin", &report, None);
    assert_eq!(why.len(), 1, "{why:?}");
    assert_eq!(why[0].name(), "sweep-not-enumerated");
    assert!(why[0].detail().contains("0 of "), "{}", why[0].detail());
    assert!(lines.iter().any(|l| l.contains("SAT only where not")));
    let (why, _) = brick_proofs::conform::sweep_outcome("width=2", "real", &report, None);
    assert!(why.is_empty(), "{why:?}");
    // enumerated in full: the twin passes
    let full =
        hw_proof::sweep::sweep(&net, &[&claim], &hw_proof::sweep::SweepConfig::default()).unwrap();
    assert!(
        brick_proofs::conform::sweep_outcome("width=2", "twin", &full, None)
            .0
            .is_empty()
    );
}

/// Row 6 for a size-less brick reads the row's own fields: an enumerated row restricted by an
/// environment (`domain` not `full`), or a row not enumerated at all, is `exhaustive-not-full`.
#[test]
fn row_6_a_parameterless_brick_needs_domain_full_not_just_an_enumerated_row() {
    let mut d = Dummy::good();
    d.paramless = true;
    d.sets.truncate(1);
    let text = kit::receipt(&d, None).unwrap();
    let claims = verify_claims(&parse_receipt(&text).unwrap()).unwrap();
    assert!(check_roles(&d, &claims).is_empty());
    let mut restricted = claims.clone();
    for c in &mut restricted {
        for row in &mut c.rows {
            if row.id.ends_with("/exhaustive") {
                row.text = row.text.replace("domain full", "domain restricted");
            }
        }
    }
    assert_eq!(
        names_of(&check_roles(&d, &restricted)),
        ["exhaustive-not-full"]
    );
    let mut by_method = claims.clone();
    for c in &mut by_method {
        for row in &mut c.rows {
            if row.id.ends_with("/exhaustive") {
                row.method = "sat-drat".to_string();
            }
        }
    }
    assert_eq!(
        names_of(&check_roles(&d, &by_method)),
        ["exhaustive-not-full"]
    );
}

/// Row 5c for a size-less brick: with no twin, its one real set carries the enumerated sweep.
#[test]
fn row_5c_the_one_real_set_of_a_parameterless_brick_must_be_enumerated_in_the_sweep() {
    let net = Brick.build("width=2").unwrap();
    let model = brick_models::models::ripple_adder::AdderModel::wrong(
        2,
        brick_models::models::ripple_adder::Fault::None,
    );
    let claim = hw_proof::Claim::comb("gate/t/adder", "", &model);
    let sat_only = hw_proof::sweep::SweepConfig {
        enum_work_cap: 0,
        ..hw_proof::sweep::SweepConfig::default()
    };
    let report = hw_proof::sweep::sweep(&net, &[&claim], &sat_only).unwrap();
    let (why, _) =
        brick_proofs::conform::sweep_outcome_for("form=instance", "real", &report, None, true);
    assert_eq!(names_of(&why), ["sweep-not-enumerated"]);
    // an ordinary real instance is still SAT-only by design
    let (why, _) =
        brick_proofs::conform::sweep_outcome_for("width=2", "real", &report, None, false);
    assert!(why.is_empty());
    // and the real full adder, which declares no size, passes row 5c as built
    let fa = brick_proofs::bricks::full_adder::Brick;
    let all = brick_proofs::bricks::all();
    let among: Vec<&dyn BrickProof> = all.iter().map(|b| b.as_ref()).collect();
    let r = brick_proofs::conform::conform_among(&fa, &among, &real_ctx());
    assert!(r.validated(), "{:?}", r.failures);
    assert!(r
        .passed
        .contains(&"6 no size parameter declared: one real set, enumerated"));
    assert!(r
        .notes
        .iter()
        .any(|n| n.contains("enumeration cross-check: 23 of 23")));
}

// ------------------------------------------- row 6c: a collapsed miter is a declared exception --

use brick_proofs::bricks::{input_sync, mux_tree};
use brick_proofs::conform::{
    check_collapsed_label, check_collapsed_miters, check_wiring_sabotages, row6b_pattern,
    row6c_wiring, wiring_sabotages, Report, SweepSummary,
};

/// Conform `w` in the real program directory, registered in place of the brick it wraps.
fn conform_in_place_of<B: BrickProof + 'static>(w: &Wrap<B>) -> Report {
    let all = brick_proofs::bricks::all();
    let list: Vec<&dyn BrickProof> = all
        .iter()
        .map(|b| {
            if b.name() == w.name() {
                w as &dyn BrickProof
            } else {
                b.as_ref()
            }
        })
        .collect();
    conform_among(w, &list, &real_ctx())
}

#[test]
fn row_6c_an_undeclared_collapse_fails_by_name() {
    // input-sync's own netlist and model, but no declaration: each set's miter is named
    let r = conform_in_place_of(&Wrap::new(input_sync::Brick));
    assert_eq!(names(&r), ["miter-collapsed"; 3], "{:?}", r.failures);
    // and the contract's `trivial-miter` label has no declaration behind it
    assert!(r.failures[2]
        .detail()
        .contains("says `trivial-miter` and the brick declares no collapsed miter"));
    for (f, set) in r.failures.iter().zip(["width=4", "width=3"]) {
        assert!(f.detail().starts_with(set), "{f}");
        assert!(f.detail().contains("collapsed constant-fold"), "{f}");
        assert!(f.detail().contains("does not declare"), "{f}");
    }
}

#[test]
fn row_6c_a_declared_collapse_passes_and_says_what_the_evidence_is() {
    let r = conform_in_place_of(&Wrap {
        collapsed: Some("wiring only"),
        ..Wrap::new(input_sync::Brick)
    });
    assert!(r.validated(), "{:?}", r.failures);
    assert!(r
        .passed
        .contains(&"6c no undeclared collapsed miter; a declared one is otherwise evidenced"));
    assert_eq!(
        r.notes
            .iter()
            .filter(|n| n.contains("wiring sabotages") && n.contains("each rejected"))
            .count(),
        2,
        "{:?}",
        r.notes
    );
    assert_eq!(
        r.notes
            .iter()
            .filter(|n| n.contains("trivial-miter") && n.contains("wiring only"))
            .count(),
        2,
        "{:?}",
        r.notes
    );
    // an empty reason is no declaration
    let r = conform_in_place_of(&Wrap {
        collapsed: Some("  "),
        ..Wrap::new(input_sync::Brick)
    });
    assert_eq!(names(&r), ["miter-collapsed"; 2], "{:?}", r.failures);
    assert!(r.failures[0].detail().contains("empty reason"));
}

#[test]
fn row_6c_a_stale_declaration_fails() {
    // the ripple adder's miter is real: claiming otherwise is stale in all three sets.  It
    // also has gates, which may not declare one, and its contract has no label.
    let r = conform_in_place_of(&Wrap {
        collapsed: Some("not so"),
        ..Wrap::new(Brick)
    });
    assert_eq!(names(&r), ["miter-collapsed"; 7], "{:?}", r.failures);
    let count = |what: &str| {
        r.failures
            .iter()
            .filter(|f| f.detail().contains(what))
            .count()
    };
    assert_eq!(count("a stale declaration"), 3, "{:?}", r.failures);
    assert_eq!(count("combinational cell(s)"), 3, "{:?}", r.failures);
    assert_eq!(count("must say `trivial-miter`"), 1, "{:?}", r.failures);
}

#[test]
fn row_6c_a_declaration_needs_an_exhaustive_row_in_every_set() {
    // mux-tree's real instance is too wide to enumerate: it may not stand on such a declaration
    let r = conform_in_place_of(&Wrap {
        collapsed: Some("not so"),
        ..Wrap::new(mux_tree::Brick)
    });
    assert!(
        r.failures.iter().any(|f| f.name() == "miter-collapsed"
            && f.detail().starts_with("n=8;w=4")
            && f.detail().contains("needs an `exhaustive` row")),
        "{:?}",
        r.failures
    );
}

#[test]
fn row_6c_the_stand_in_evidence_is_read_from_the_rows_and_the_sweeps() {
    let brick = input_sync::Brick;
    let text = kit::receipt(&brick, None).unwrap();
    let claims = verify_claims(&parse_receipt(&text).unwrap()).unwrap();
    let sweeps: Vec<SweepSummary> = brick
        .sets()
        .iter()
        .map(|s| SweepSummary {
            params: s.params.clone(),
            fully_enumerated: true,
            survivors: 0,
            equivalent: 0,
        })
        .collect();
    assert!(check_collapsed_miters(&brick, &claims, &sweeps).is_empty());
    // each way the exhaustive row of one set can fall short
    let native = hw_proof::labels::label_token(hw_proof::labels::LABEL_ENUM_FULL);
    for (from, to) in [
        ("method enumerated", "method sat-drat"),
        ("domain full", "domain restricted:x"),
        (native.as_str(), "block,_not_compared"),
    ] {
        let mut altered = claims.clone();
        for row in &mut altered[0].rows {
            if row.id.ends_with("/exhaustive") {
                row.text = row.text.replace(from, to);
                if from.starts_with("method") {
                    row.method = "sat-drat".to_string();
                }
            }
        }
        let found = check_collapsed_miters(&brick, &altered, &sweeps);
        assert_eq!(found.len(), 1, "{from}: {found:?}");
        assert!(found[0].detail().contains("needs an `exhaustive` row"));
    }
    // and each way its sweep can
    let damage: [fn(&mut SweepSummary); 3] = [
        |w| w.fully_enumerated = false,
        |w| w.survivors = 1,
        |w| w.equivalent = 1,
    ];
    for d in damage {
        let mut bad = sweeps.clone();
        d(&mut bad[0]);
        let found = check_collapsed_miters(&brick, &claims, &bad);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].detail().contains("needs a sweep"), "{found:?}");
    }
    let found = check_collapsed_miters(&brick, &claims, &sweeps[1..]);
    assert!(found[0].detail().contains("it was not swept"), "{found:?}");
}

#[test]
fn row_6c_a_brick_with_gates_may_not_declare_a_collapse() {
    let w = Wrap {
        collapsed: Some("wiring only, allegedly"),
        ..Wrap::new(Brick)
    };
    let text = kit::receipt(&Brick, None).unwrap();
    let claims = verify_claims(&parse_receipt(&text).unwrap()).unwrap();
    let found = check_collapsed_miters(&w, &claims, &[]);
    for s in Brick.sets() {
        let cells = Brick.build(&s.params).unwrap().cells.len();
        assert!(cells > 0);
        let want = format!("its netlist has {cells} combinational cell(s)");
        assert!(
            found
                .iter()
                .any(|f| f.detail().starts_with(&s.params) && f.detail().contains(&want)),
            "{found:?}"
        );
    }
}

#[test]
fn row_6c_the_contract_label_and_the_declaration_go_together() {
    let dir = Scratch::new("label");
    std::fs::create_dir_all(dir.path().join("contracts")).unwrap();
    let ctx = Ctx {
        program_dir: dir.path().to_path_buf(),
        ..real_ctx()
    };
    let write = |text: &str| {
        std::fs::write(dir.path().join("contracts/input-sync.md"), text).unwrap();
    };
    let declaring = Wrap {
        collapsed: Some("wiring only"),
        ..Wrap::new(input_sync::Brick)
    };
    let silent = Wrap::new(input_sync::Brick);
    // the label counts only under `## Evidence`
    write("## Assumes\n\ntrivial-miter\n\n## Evidence\n\nrows\n");
    let found = check_collapsed_label(&declaring, &ctx);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].detail().contains("must say `trivial-miter`"));
    assert!(check_collapsed_label(&silent, &ctx).is_empty());
    // an unquoted remark admits no declaration, and still counts against a silent brick
    write("## Evidence\n\nthis is not a trivial-miter\n");
    let found = check_collapsed_label(&declaring, &ctx);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].detail().contains("must say `trivial-miter`"));
    assert_eq!(check_collapsed_label(&silent, &ctx).len(), 1);
    write("## Evidence\n\nthe miter is `trivial-miter`\n\n## Named sabotage\n\nx\n");
    assert!(check_collapsed_label(&declaring, &ctx).is_empty());
    let found = check_collapsed_label(&silent, &ctx);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].detail().contains("declares no collapsed miter"));
}

#[test]
fn row_6c_the_wiring_sabotages_must_each_get_a_counterexample() {
    let brick = input_sync::Brick;
    let net = brick.build("width=3").unwrap();
    let mutants: Vec<_> = wiring_sabotages(&net).collect();
    // the two bugs of row 5d's kind are in the list: a skipped stage and two swapped bits
    let q0 = u32::try_from(net.first_flop_id()).unwrap();
    assert!(mutants.iter().any(|(_, m)| m.outputs[0].bits[0] == q0));
    assert!(mutants
        .iter()
        .any(|(_, m)| m.outputs[0].bits[0] == net.outputs[0].bits[1]
            && m.outputs[0].bits[1] == net.outputs[0].bits[0]));
    assert!(mutants.iter().all(|(_, m)| *m != net));

    let mut seen = 0;
    let _ = brick.prove(None, &mut |jobs: &[hw_proof::Job<'_>]| {
        let prefix = kit::claim_id(&brick, "width=3").unwrap();
        let of = |id: &str| {
            jobs.iter()
                .filter(|j| j.claim.id() == id)
                .map(|j| &j.claim)
                .collect::<Vec<_>>()
        };
        let step = of(&prefix);
        assert_eq!(step.len(), 1);
        assert_eq!(
            check_wiring_sabotages("width=3", &net, &step),
            Ok(mutants.len())
        );
        // the reset row reads no model and is not asked: on its own it rejects nothing
        let reset = of(&format!("{prefix}/reset"));
        assert_eq!(reset.len(), 1);
        let all = format!(
            "{0} of {0} wiring sabotages are not rejected",
            mutants.len()
        );
        for claims in [&reset[..], &[]] {
            let found = check_wiring_sabotages("width=3", &net, claims).unwrap_err();
            assert_eq!(found.name(), "miter-collapsed");
            assert!(found.detail().contains(&all), "{found:?}");
        }
        seen += 1;
        Err(kit::refusal("done"))
    });
    assert_eq!(seen, 1);
}

#[test]
fn row_6b_a_collapsed_miter_is_not_sat_evidence() {
    let brick = brick_proofs::bricks::vga_timing::Brick;
    let text = kit::receipt(&brick, None).unwrap();
    let claims = verify_claims(&parse_receipt(&text).unwrap()).unwrap();
    assert!(row6b_pattern(&brick, &claims).0.is_empty());
    let mut altered = claims.clone();
    let mut changed = 0;
    for row in altered.iter_mut().flat_map(|c| c.rows.iter_mut()) {
        if row.id.ends_with("/miter") && row.text.contains("collapsed no") {
            row.text = row.text.replace("collapsed no", "collapsed constant-fold");
            changed += 1;
        }
    }
    assert!(changed > 0);
    let found = row6b_pattern(&brick, &altered).0;
    assert!(
        found.iter().any(|f| f.name() == "pattern-failed"
            && f.detail().contains("no functional step row checked by SAT")),
        "{found:?}"
    );
}

#[test]
fn row_6c_reset_pins_are_rewired_and_the_step_claim_rejects_each() {
    let brick = input_sync::Brick;
    for (params, total) in [("width=3", 183), ("width=4", 314)] {
        let net = brick.build(params).unwrap();
        let q0 = u32::try_from(net.first_flop_id()).unwrap();
        let clk = net.flops[0].clk;
        let mutants: Vec<_> = wiring_sabotages(&net).collect();
        // no sabotage puts a flop `Q` or the clock on a reset pin, or makes an HNLF refusal
        for (name, m) in &mutants {
            assert!(hnl_flat::write(m).is_ok(), "{name}");
            assert!(m
                .flops
                .iter()
                .all(|f| f.r.is_some_and(|r| r < q0 && r != clk)));
        }
        // every reset pin gets the constants and every data input bit
        let pin0 = u32::try_from(2 + net.input_bits() - u64::from(net.inputs[2].width)).unwrap();
        for k in 0..net.flops.len() {
            for id in [0, 1].into_iter().chain(pin0..q0) {
                let name = format!("flop {k} R rewired to id {id}");
                let (_, m) = mutants.iter().find(|(n, _)| *n == name).expect(&name);
                assert_eq!(m.flops[k].r, Some(id));
            }
        }
        assert_eq!(mutants.len(), total, "{params}");
    }
    let r = row6c_wiring(&brick);
    assert!(r.0.is_empty(), "{:?}", r.0);
    assert_eq!(r.1.len(), 2);
}

/// `rst = 0 or pin_in = 0`.  Under it a step claim cannot see a first-stage reset pin tied low:
/// the pin that stage samples during reset is 0 anyway, and its `Q` feeds only a flop in reset.
struct QuietReset;

impl hw_proof::Pred for QuietReset {
    fn eval<D: hw_proof::BvDomain>(&self, d: &mut D, io: &hw_proof::SpecIo<D::V>) -> D::V {
        let zero = d.constant(3, 0);
        let quiet = d.eq(&io.inputs[2], &zero);
        let running = d.not(&io.inputs[1]);
        d.or(&running, &quiet)
    }
}

/// `input-sync`'s width-3 set with a step claim narrowed by [`QuietReset`], beside its full `reset`
/// claim: between them every wiring sabotage is rejected, and the step claim alone misses some.
struct NarrowStep;

impl BrickProof for NarrowStep {
    fn time_dependent(&self) -> bool {
        false
    }
    fn no_size_parameter(&self) -> bool {
        false
    }
    fn collapsed_miter_reason(&self, _params: &str) -> Option<&'static str> {
        Some("wiring only")
    }
    fn constrained_equivalents(&self, _params: &str) -> Option<(usize, String)> {
        None
    }
    fn name(&self) -> &str {
        input_sync::NAME
    }
    fn version(&self) -> u32 {
        1
    }
    fn kind(&self) -> hw_proof::BrickKind {
        hw_proof::BrickKind::Seq
    }
    fn sets(&self) -> Vec<kit::SetInfo> {
        input_sync::Brick
            .sets()
            .into_iter()
            .filter(|s| s.params == "width=3")
            .collect()
    }
    fn build(&self, p: &str) -> Result<hnl_flat::FlatNetlist, String> {
        input_sync::Brick.build(p)
    }
    fn hostile(&self) -> Vec<String> {
        Vec::new()
    }
    fn model_files(&self) -> Vec<(String, String)> {
        input_sync::Brick.model_files()
    }
    fn sabotages(&self) -> Vec<String> {
        Vec::new()
    }
    fn prove(
        &self,
        _sabotage: Option<usize>,
        engine: &mut kit::Engine<'_>,
    ) -> Result<String, Failure> {
        use brick_models::models::input_sync::{Fault, Params, SyncModel, SyncRst};
        let net = self.build("width=3").map_err(kit::refusal)?;
        let id = kit::claim_id(self, "width=3").map_err(|e| kit::refusal(e.to_string()))?;
        let model = SyncModel::wrong(Params { width: 3 }, Fault::None);
        let rst = SyncRst;
        let init = vec![false; net.flops.len()];
        let step =
            hw_proof::Claim::step(&id, "", &model).with_env("gate/t/quiet-reset", &QuietReset);
        let reset = hw_proof::Claim::reset(&format!("{id}/reset"), "", &rst, &init);
        let jobs = [
            Job {
                claim: step,
                net: &net,
            },
            Job {
                claim: reset,
                net: &net,
            },
        ];
        let receipt = engine(&jobs);
        drop(jobs);
        receipt
    }
}

#[test]
fn row_6c_a_sabotage_only_the_reset_claim_catches_is_a_failure() {
    let net = NarrowStep.build("width=3").unwrap();
    // the premise: the reset claim does reject what the narrowed step claim lets through
    let mut tied = net.clone();
    tied.flops[0].r = Some(0);
    let mut seen = 0;
    let _ = NarrowStep.prove(None, &mut |jobs: &[Job<'_>]| {
        let limits = kit::limits();
        hw_proof::prove(&jobs[0].claim, &net, &limits).unwrap();
        assert!(hw_proof::prove(&jobs[0].claim, &tied, &limits).is_ok());
        assert!(matches!(
            hw_proof::prove(&jobs[1].claim, &tied, &limits),
            Err(Failure::Counterexample(_))
        ));
        seen += 1;
        Err(kit::refusal("done"))
    });
    assert_eq!(seen, 1);
    let (found, notes) = row6c_wiring(&NarrowStep);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].detail().contains("flop 0 R rewired to id 0"),
        "{found:?}"
    );
    assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn row_6c_a_declaring_set_is_never_silently_dropped() {
    let declaring = || Wrap {
        collapsed: Some("wiring only"),
        ..Wrap::new(input_sync::Brick)
    };
    // version 0 has no claim id
    let (found, notes) = row6c_wiring(&Wrap {
        version: Some(0),
        ..declaring()
    });
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().all(|f| f.detail().contains("has no claim id")));
    assert!(notes.is_empty());
    // a netlist HNLF cannot write has no digest, so no claim is matched to it by `None == None`
    let mut net = input_sync::Brick.build("width=3").unwrap();
    net.flops[0].d = u32::MAX;
    let (found, notes) = row6c_wiring(&Wrap {
        net: Some(net),
        ..declaring()
    });
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().all(|f| f.detail().contains("has no digest")));
    assert!(notes.is_empty());
}

#[test]
fn row_6b_a_collapsed_row_is_not_sat_evidence_whatever_its_id() {
    let brick = brick_proofs::bricks::vga_timing::Brick;
    let text = kit::receipt(&brick, None).unwrap();
    let claims = verify_claims(&parse_receipt(&text).unwrap()).unwrap();
    let mut altered = claims.clone();
    let renamed = |id: &str| id.replace("/miter", "/other");
    let mut changed = 0;
    for c in &mut altered {
        for id in &mut c.line.requires {
            *id = renamed(id);
        }
        for row in &mut c.rows {
            row.id = renamed(&row.id);
            if row.id.ends_with("/other") && row.text.contains("collapsed no") {
                row.text = row.text.replace("collapsed no", "collapsed constant-fold");
                changed += 1;
            }
        }
    }
    assert!(changed > 0);
    let found = row6b_pattern(&brick, &altered).0;
    assert!(
        found
            .iter()
            .any(|f| f.detail().contains("no functional step row checked by SAT")),
        "{found:?}"
    );
}
