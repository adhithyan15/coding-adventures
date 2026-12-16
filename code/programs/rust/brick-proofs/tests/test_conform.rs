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
    let r = conform(&Brick, &real_ctx());
    assert!(r.validated(), "{:?}", r.failures);
    assert_eq!(r.passed.len(), 10, "{:?}", r.passed);
    // K4, K5 and the repository gates are reported, and never as a pass.
    assert_eq!(r.pending.len(), 3);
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
    // a private copy of the manifests, with the two forbidden edges planted
    let pk = Scratch::new("pk");
    for (krate, extra) in [
        (
            "brick-models",
            "hnl-builder = { path = \"../hnl-builder\" }\n",
        ),
        (
            "hnl-bricks-comb",
            "brick-models = { path = \"../brick-models\" }\n",
        ),
    ] {
        std::fs::create_dir_all(pk.path().join(krate)).unwrap();
        let mut m =
            std::fs::read_to_string(packages_root().join(krate).join("Cargo.toml")).unwrap();
        m.push_str(&format!("\n[dev-dependencies]\n{extra}"));
        std::fs::write(pk.path().join(krate).join("Cargo.toml"), m).unwrap();
    }
    // (the model files are still on disk in the private copy)
    let models = pk.path().join("brick-models/src/models");
    std::fs::create_dir_all(&models).unwrap();
    std::fs::write(models.join("dummy_adder.rs"), model_text()).unwrap();
    ctx.packages_root = pk.path().to_path_buf();
    let r = conform(&d, &ctx);
    assert_eq!(names(&r), ["manifest-edge", "manifest-edge"]);
    let d0 = r.failures[0].detail().to_string();
    let d1 = r.failures[1].detail().to_string();
    assert!(d0.contains("brick-models depends on hnl-builder"), "{d0}");
    assert!(
        d1.contains("hnl-bricks-comb depends on brick-models"),
        "{d1}"
    );
    // the manifest of brick-models itself missing is refused too, not skipped
    ctx.packages_root = pk.path().join("nowhere");
    assert_eq!(
        names(&conform(&d, &ctx)),
        ["model-files-mismatch", "manifest-edge"]
    );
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
    ];
    let mut seen = std::collections::BTreeSet::new();
    for r in &all {
        assert!(seen.insert(r.name()), "{} twice", r.name());
        assert!(r.to_string().starts_with(r.name()));
    }
    assert_eq!(seen.len(), 23);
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
}

impl<B: BrickProof> Wrap<B> {
    fn new(inner: B) -> Wrap<B> {
        Wrap {
            inner,
            extra_sabotage: None,
            not_implemented: false,
        }
    }
}

impl<B: BrickProof> BrickProof for Wrap<B> {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn version(&self) -> u32 {
        self.inner.version()
    }
    fn kind(&self) -> hw_proof::BrickKind {
        self.inner.kind()
    }
    fn sets(&self) -> Vec<kit::SetInfo> {
        self.inner.sets()
    }
    fn build(&self, p: &str) -> Result<hnl_flat::FlatNetlist, String> {
        self.inner.build(p)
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
    for planted in [
        "struct M;\nimpl<D> Spec for M { fn eval() {} }\n",
        "fn f(c: Claim) { c.with_native(|io| out(io)); }\n",
        "fn f(c: Claim) { c.with_native(move |io| out(io)); }\n",
    ] {
        std::fs::write(&src, planted).unwrap();
        let r = conform(&d, &ctx);
        assert_eq!(names(&r), ["model-in-brick"], "{planted}");
    }
    // a native model made by `brick-models` is fine; so is a trait bound
    std::fs::write(
        &src,
        "fn f<S: Spec>(c: Claim, w: usize) { c.with_native(native(w)); }\n",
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
