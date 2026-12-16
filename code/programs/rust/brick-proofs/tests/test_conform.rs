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
    std::fs::write(ctx.versions_path(), "brick-versions 1\nbrick-version other-brick v1 params width=4 module-sha hnlf-sha256:0000000000000000000000000000000000000000000000000000000000000000\n").unwrap();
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
    assert_eq!(names(&conform(&d, &ctx)), ["manifest-edge"]);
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
    assert_eq!(names(&r), ["sabotage-accepted", "sabotage-accepted"]);
    assert!(r.failures[0].detail().contains("carry-in-inverted"));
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
