//! VER39 — Warrant-to-`constraint-vm` obligation verification and mutant counterexample synthesis
//! for `code/specs/contracts/filesystem/filesystem.warrant`.
//!
//! Replay three bounded filesystem model queries and the overwrite negative
//! control. The certificates attest to the submitted formulas. TypeScript
//! conformance tests independently exercise the implementation's behavior.

use constraint_engine::SolverResult;
use constraint_instructions::parse_program;
use constraint_vm::Vm;

/// Pure FIPS 180-4 SHA-256 digest (lowercase 64-hex) so the integration test
/// computes exact `program_sha256` and `proof_sha256` pins with zero extra
/// Cargo dependencies.
fn sha256_hex(bytes: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (bytes.len() as u64) * 8;
    let mut padded = bytes.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (dst, add) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *dst = dst.wrapping_add(add);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

/// Obligation 1 (`QF_BV`, 16-bit): Compliant overwrite quota & entry conservation.
///
/// Pre-state representation invariants (values bounded below 16384 (`#x4000`) so 16-bit
/// bit-vector arithmetic is overflow-free across `used - old_sz + new_sz`):
/// - `max_file <= max_total <= #x4000`
/// - `max_entries >= 1` and `max_entries <= #x1000`
/// - `used <= max_total`, `entries <= max_entries`
/// - `existed => (old_sz <= used ∧ old_sz <= max_file ∧ entries >= 1)`
/// - `(not existed) => (old_sz == 0)`
///
/// Accepted `writeFile` step:
/// - `new_sz <= max_file`
/// - `next_used = ite(existed, (used - old_sz) + new_sz, used + new_sz)`
/// - `next_entries = ite(existed, entries, entries + 1)`
/// - Guards pass: `next_used <= max_total ∧ next_entries <= max_entries`
///
/// Negated post-invariant (must be `UNSAT`):
/// - `next_used > max_total` OR `next_entries > max_entries`
///   OR `(existed ∧ next_entries != entries)`
///   OR `(existed ∧ (next_used + old_sz != used + new_sz))`.
///   The pre-state bounds prevent wraparound on both sides of the last equality.
pub const OB1_QFBV_OVERWRITE_QUOTA_CONSERVATION: &str = "\
(set-logic QF_BV)
(declare-var used (BitVec 16))
(declare-var old_sz (BitVec 16))
(declare-var new_sz (BitVec 16))
(declare-var max_file (BitVec 16))
(declare-var max_total (BitVec 16))
(declare-var entries (BitVec 16))
(declare-var max_entries (BitVec 16))
(declare-var existed Bool)
(declare-var next_used (BitVec 16))
(declare-var next_entries (BitVec 16))
(assert (bvule max_total #x4000))
(assert (bvule max_file max_total))
(assert (bvule new_sz #x4000))
(assert (bvuge max_entries #x0001))
(assert (bvule max_entries #x1000))
(assert (bvule used max_total))
(assert (bvule entries max_entries))
(assert (=> existed (and (bvule old_sz used) (bvule old_sz max_file) (bvuge entries #x0001))))
(assert (=> (not existed) (= old_sz #x0000)))
(assert (= next_used (ite existed (bvadd (bvsub used old_sz) new_sz) (bvadd used new_sz))))
(assert (= next_entries (ite existed entries (bvadd entries #x0001))))
(assert (bvule new_sz max_file))
(assert (bvule next_used max_total))
(assert (bvule next_entries max_entries))
(assert (or
  (bvugt next_used max_total)
  (bvugt next_entries max_entries)
  (and existed (distinct next_entries entries))
  (and existed (distinct (bvadd next_used old_sz) (bvadd used new_sz)))))
(check-sat)
";

/// Defective Mutant `m4` (`QF_BV`, 16-bit): Naive overwrite adds `new_sz` to `used` without
/// subtracting `old_sz` (`mutant_next_used = bvadd used new_sz`).
///
/// Asserts that a legal same-size or fitting overwrite exists where the compliant model accepts
/// (`compliant_used <= max_total`) while mutant `m4` corrupts `used_bytes` past `max_total`
/// (or falsely rejects with `QUOTA_EXCEEDED`). Must return `SAT` with a concrete counterexample!
pub const MUTANT_M4_NAIVE_OVERWRITE_QUOTA: &str = "\
(set-logic QF_BV)
(declare-var used (BitVec 16))
(declare-var old_sz (BitVec 16))
(declare-var new_sz (BitVec 16))
(declare-var max_file (BitVec 16))
(declare-var max_total (BitVec 16))
(declare-var compliant_used (BitVec 16))
(declare-var mutant_used (BitVec 16))
(assert (= max_total #x000a))
(assert (= max_file #x0008))
(assert (bvule used max_total))
(assert (bvuge old_sz #x0001))
(assert (bvule old_sz used))
(assert (bvule old_sz max_file))
(assert (bvule new_sz max_file))
(assert (= compliant_used (bvadd (bvsub used old_sz) new_sz)))
(assert (= mutant_used (bvadd used new_sz)))
(assert (bvule compliant_used max_total))
(assert (bvugt mutant_used max_total))
(check-sat)
(get-model)
";

/// Obligation 2 (`QF_BV`, 16-bit): All-or-nothing rollback atomicity on rejected `writeFile`.
///
/// Whenever `too_large` (`new_sz > max_file`), `over_quota` (`cand_used > max_total`), or
/// `over_entries` (`cand_entries > max_entries`) holds, `rejected` is true and the implementation
/// commits `(final_used, final_entries, final_sz) = (used, entries, old_sz)`.
/// Negating post-state equality under `rejected` must be `UNSAT`.
pub const OB2_QFBV_ROLLBACK_ATOMICITY: &str = "\
(set-logic QF_BV)
(declare-var used (BitVec 16))
(declare-var old_sz (BitVec 16))
(declare-var new_sz (BitVec 16))
(declare-var max_file (BitVec 16))
(declare-var max_total (BitVec 16))
(declare-var entries (BitVec 16))
(declare-var max_entries (BitVec 16))
(declare-var existed Bool)
(declare-var cand_used (BitVec 16))
(declare-var cand_entries (BitVec 16))
(declare-var rejected Bool)
(declare-var final_used (BitVec 16))
(declare-var final_entries (BitVec 16))
(declare-var final_sz (BitVec 16))
(assert (bvule max_total #x4000))
(assert (bvule max_file max_total))
(assert (bvule new_sz #x4000))
(assert (bvule used max_total))
(assert (bvuge max_entries #x0001))
(assert (bvule max_entries #x1000))
(assert (bvule entries max_entries))
(assert (=> existed (and (bvule old_sz used) (bvule old_sz max_file) (bvuge entries #x0001))))
(assert (=> (not existed) (= old_sz #x0000)))
(assert (= cand_used (ite existed (bvadd (bvsub used old_sz) new_sz) (bvadd used new_sz))))
(assert (= cand_entries (ite existed entries (bvadd entries #x0001))))
(assert (= rejected (or (bvugt new_sz max_file) (bvugt cand_used max_total) (bvugt cand_entries max_entries))))
(assert (= final_used (ite rejected used cand_used)))
(assert (= final_entries (ite rejected entries cand_entries)))
(assert (= final_sz (ite rejected old_sz new_sz)))
(assert rejected)
(assert (or (distinct final_used used) (distinct final_entries entries) (distinct final_sz old_sz)))
(check-sat)
";

/// Obligation 3 (`QF_Bool`): Outcome partition totality and mutual exclusivity for `writeFile`.
///
/// Ordered guard cascade (`W3701` / `W3707`):
/// 1. `g_bad_path`    -> `out_invalid_path`
/// 2. `g_not_dir`     -> `out_not_a_dir`
/// 3. `g_no_parent`   -> `out_not_found`
/// 4. `g_is_dir`      -> `out_is_a_dir`
/// 5. `g_too_large`   -> `out_file_too_large`
/// 6. `g_over_entries`-> `out_entry_limit`
/// 7. `g_over_quota`  -> `out_quota_exceeded`
/// 8. otherwise       -> `out_ok`
///
/// Asserts that zero outcomes fire, any pair overlaps, or `out_ok` fires while
/// a rejection guard holds. Each pair appears once, grouped by earlier outcome.
pub const OB3_QFBOOL_ERROR_CODE_EXCLUSIVITY: &str = "\
(set-logic QF_Bool)
(declare-var g_bad_path Bool)
(declare-var g_not_dir Bool)
(declare-var g_no_parent Bool)
(declare-var g_is_dir Bool)
(declare-var g_too_large Bool)
(declare-var g_over_entries Bool)
(declare-var g_over_quota Bool)
(declare-var out_invalid_path Bool)
(declare-var out_not_a_dir Bool)
(declare-var out_not_found Bool)
(declare-var out_is_a_dir Bool)
(declare-var out_file_too_large Bool)
(declare-var out_entry_limit Bool)
(declare-var out_quota_exceeded Bool)
(declare-var out_ok Bool)
(declare-var no_outcome Bool)
(declare-var rejected_success Bool)
(declare-var invalid_path_overlap Bool)
(declare-var not_a_dir_overlap Bool)
(declare-var not_found_overlap Bool)
(declare-var is_a_dir_overlap Bool)
(declare-var too_large_overlap Bool)
(declare-var entry_limit_overlap Bool)
(declare-var quota_exceeded_overlap Bool)
(assert (= out_invalid_path g_bad_path))
(assert (= out_not_a_dir (and (not g_bad_path) g_not_dir)))
(assert (= out_not_found (and (not g_bad_path) (not g_not_dir) g_no_parent)))
(assert (= out_is_a_dir (and (not g_bad_path) (not g_not_dir) (not g_no_parent) g_is_dir)))
(assert (= out_file_too_large (and (not g_bad_path) (not g_not_dir) (not g_no_parent) (not g_is_dir) g_too_large)))
(assert (= out_entry_limit (and (not g_bad_path) (not g_not_dir) (not g_no_parent) (not g_is_dir) (not g_too_large) g_over_entries)))
(assert (= out_quota_exceeded (and (not g_bad_path) (not g_not_dir) (not g_no_parent) (not g_is_dir) (not g_too_large) (not g_over_entries) g_over_quota)))
(assert (= out_ok (and (not g_bad_path) (not g_not_dir) (not g_no_parent) (not g_is_dir) (not g_too_large) (not g_over_entries) (not g_over_quota))))
(assert (= no_outcome (not (or out_invalid_path out_not_a_dir out_not_found out_is_a_dir out_file_too_large out_entry_limit out_quota_exceeded out_ok))))
(assert (= rejected_success (and out_ok (or g_bad_path g_not_dir g_no_parent g_is_dir g_too_large g_over_entries g_over_quota))))
(assert (= invalid_path_overlap (and out_invalid_path (or out_not_a_dir out_not_found out_is_a_dir out_file_too_large out_entry_limit out_quota_exceeded out_ok))))
(assert (= not_a_dir_overlap (and out_not_a_dir (or out_not_found out_is_a_dir out_file_too_large out_entry_limit out_quota_exceeded out_ok))))
(assert (= not_found_overlap (and out_not_found (or out_is_a_dir out_file_too_large out_entry_limit out_quota_exceeded out_ok))))
(assert (= is_a_dir_overlap (and out_is_a_dir (or out_file_too_large out_entry_limit out_quota_exceeded out_ok))))
(assert (= too_large_overlap (and out_file_too_large (or out_entry_limit out_quota_exceeded out_ok))))
(assert (= entry_limit_overlap (and out_entry_limit (or out_quota_exceeded out_ok))))
(assert (= quota_exceeded_overlap (and out_quota_exceeded out_ok)))
(assert (or no_outcome rejected_success invalid_path_overlap not_a_dir_overlap not_found_overlap
  is_a_dir_overlap too_large_overlap entry_limit_overlap quota_exceeded_overlap))
(check-sat)
";

fn check_filesystem_models() -> Vec<String> {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let mut proof_records = Vec::new();
    for (id, src) in [
        ("qfbv_overwrite_quota_conservation", OB1_QFBV_OVERWRITE_QUOTA_CONSERVATION),
        ("qfbv_rollback_atomicity", OB2_QFBV_ROLLBACK_ATOMICITY),
        ("qfbool_error_code_exclusivity", OB3_QFBOOL_ERROR_CODE_EXCLUSIVITY),
    ] {
        let prog = parse_program(src).unwrap_or_else(|e| panic!("{id}: parse failed: {e}"));
        let mut vm = Vm::new();
        let out = vm.execute(&prog).unwrap_or_else(|e| panic!("{id}: vm failed: {e}"));
        assert!(
            matches!(out.last_sat_result(), Some(SolverResult::Unsat)),
            "{id}: expected certified Unsat, got {:?}",
            out.last_sat_result()
        );
        let cert = out
            .last_unsat_certificate()
            .unwrap_or_else(|| panic!("{id}: missing drat-check certificate"));
        let (lemmas, rat_lemmas) = cert
            .verify_lemma_counts()
            .unwrap_or_else(|e| panic!("{id}: independent drat-check failed: {e}"));
        let prog_sha = sha256_hex(src.as_bytes());
        let cnf_sha = sha256_hex(cert.dimacs_cnf.as_bytes());
        let proof_sha = sha256_hex(cert.drat_proof.as_bytes());
        proof_records.push(format!(
            "proof {id}: unsat engine=constraint-vm-0.1.0 drat_verified=true program_sha256={prog_sha} proof_sha256={proof_sha}"
        ));
        println!(
            "VER39_PROOF {id}: lemmas={lemmas} rat_lemmas={rat_lemmas} cnf_bytes={} proof_bytes={} program_sha256={prog_sha} cnf_sha256={cnf_sha} proof_sha256={proof_sha}",
            cert.dimacs_cnf.len(),
            cert.drat_proof.len(),
        );
    }

    // Mutant m4 counterexample synthesis: must be SAT with concrete BV witnesses!
    let m4_prog = parse_program(MUTANT_M4_NAIVE_OVERWRITE_QUOTA).expect("m4 program valid");
    let mut vm = Vm::new();
    let m4_out = vm.execute(&m4_prog).expect("m4 executes");
    assert!(
        matches!(m4_out.last_sat_result(), Some(SolverResult::Sat(_))),
        "mutant m4 must produce SAT counterexample, got {:?}",
        m4_out.last_sat_result()
    );
    let model = m4_out.last_model().expect("m4 model extracted");
    let used = model.get("used").unwrap().as_bv_u128().unwrap();
    let old_sz = model.get("old_sz").unwrap().as_bv_u128().unwrap();
    let new_sz = model.get("new_sz").unwrap().as_bv_u128().unwrap();
    let compliant_used = model.get("compliant_used").unwrap().as_bv_u128().unwrap();
    let mutant_used = model.get("mutant_used").unwrap().as_bv_u128().unwrap();
    assert!(old_sz >= 1 && old_sz <= used);
    assert!(old_sz <= 8 && new_sz <= 8);
    assert!(compliant_used <= 10);
    assert!(mutant_used > 10);
    println!(
        "VER39_MUTANT_M4_COUNTEREXAMPLE: used={used} old_sz={old_sz} new_sz={new_sz} compliant_used={compliant_used}<=10 mutant_used={mutant_used}>10"
    );
    proof_records
}

#[test]
fn ver39_filesystem_obligations_certify_unsat_and_synthesize_mutant_counterexample() {
    let cert_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../typescript/filesystem-memory-implementation/filesystem-memory-implementation.warrant.cert");
    let cert_text = std::fs::read_to_string(&cert_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", cert_path.display()));
    let sealed_proofs: Vec<_> = cert_text.lines().filter(|line| line.starts_with("proof ")).collect();
    assert_eq!(sealed_proofs, check_filesystem_models());
}

#[test]
#[ignore = "explicit certificate issuance runs this evidence generator"]
fn issue_ver39_model_evidence() {
    for record in check_filesystem_models() {
        println!("VER39_CERT_PROOF {record}");
    }
}
