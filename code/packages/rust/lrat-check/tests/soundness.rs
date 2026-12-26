//! Soundness: no proof of any kind is accepted for a satisfiable formula.
//!
//! The formulas are random small CNFs, classified by brute force. For every
//! satisfiable one we throw random LRAT at the checker: random lemmas, random
//! hint lists, random deletions, including the empty clause with random hints.
//! A single acceptance would be a false UNSAT. For the unsatisfiable ones we
//! only check the checker agrees with brute force that *a* proof exists in the
//! easy case: a formula with the empty clause, or two contradicting units.
//!
//! This file is a smoke test: random hints rarely get a step through, so it
//! says little about the kernel. The real pressure is in `tests/kernel.rs`
//! (guided hint chains, near misses, a brute-force oracle).

use lrat_check::check;

/// A tiny deterministic generator (xorshift): the tests need reproducible
/// "random", not good random.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn satisfiable(nv: usize, clauses: &[Vec<i32>]) -> bool {
    (0..1u32 << nv).any(|m| {
        clauses.iter().all(|c| {
            c.iter()
                .any(|&l| ((m >> (l.unsigned_abs() - 1)) & 1 == 1) == (l > 0))
        })
    })
}

fn dimacs(nv: usize, clauses: &[Vec<i32>]) -> String {
    let mut s = format!("p cnf {nv} {}\n", clauses.len());
    for c in clauses {
        for l in c {
            s.push_str(&format!("{l} "));
        }
        s.push_str("0\n");
    }
    s
}

#[test]
fn no_random_proof_certifies_a_satisfiable_formula() {
    let mut rng = Rng(0x9e3779b97f4a7c15);
    let (mut sat_formulas, mut tries) = (0, 0u64);
    for _ in 0..300 {
        let nv = 2 + rng.below(4) as usize;
        let nc = 1 + rng.below(10) as usize;
        let clauses: Vec<Vec<i32>> = (0..nc)
            .map(|_| {
                (0..1 + rng.below(3))
                    .map(|_| {
                        let v = 1 + rng.below(nv as u64) as i32;
                        if rng.below(2) == 0 {
                            v
                        } else {
                            -v
                        }
                    })
                    .collect()
            })
            .collect();
        if !satisfiable(nv, &clauses) {
            continue;
        }
        sat_formulas += 1;
        let f = dimacs(nv, &clauses);
        for _ in 0..200 {
            tries += 1;
            let mut proof = String::new();
            let mut id = nc as u64;
            for _ in 0..1 + rng.below(6) {
                if rng.below(4) == 0 {
                    proof.push_str(&format!("{id} d "));
                    for _ in 0..rng.below(3) {
                        proof.push_str(&format!("{} ", 1 + rng.below(id + 2)));
                    }
                    proof.push_str("0\n");
                } else {
                    id += 1 + rng.below(2);
                    proof.push_str(&format!("{id} "));
                    for _ in 0..rng.below(3) {
                        let v = 1 + rng.below(nv as u64);
                        proof
                            .push_str(&format!("{}{v} ", if rng.below(2) == 0 { "" } else { "-" }));
                    }
                    proof.push_str("0 ");
                    for _ in 0..rng.below(5) {
                        proof.push_str(&format!("{} ", 1 + rng.below(id)));
                    }
                    proof.push_str("0\n");
                }
            }
            // always finish with an empty clause and random hints
            id += 1;
            proof.push_str(&format!("{id} 0 "));
            for _ in 0..rng.below(6) {
                proof.push_str(&format!("{} ", 1 + rng.below(id)));
            }
            proof.push_str("0\n");
            assert!(
                check(&f, &proof).is_err(),
                "FALSE UNSAT on\n{f}\nwith proof\n{proof}"
            );
        }
    }
    assert!(
        sat_formulas > 50 && tries > 10_000,
        "{sat_formulas} formulas, {tries} proofs"
    );
}

#[test]
fn a_satisfiable_formula_with_a_hand_made_fake_proof_is_rejected() {
    // (x1 v x2) is satisfiable. The "proof" claims the empty clause follows from it.
    let f = "p cnf 2 1\n1 2 0\n";
    for proof in [
        "2 0 1 0\n",
        "2 1 0 1 0\n3 0 2 1 0\n",
        "2 0 0\n",
        "2 -1 0 1 0\n3 -2 0 1 2 0\n4 0 2 3 1 0\n",
    ] {
        assert!(check(f, proof).is_err(), "{proof:?}");
    }
}

#[test]
fn small_unsat_formulas_have_checkable_proofs() {
    // two contradicting units
    assert!(check("p cnf 1 2\n1 0\n-1 0\n", "3 0 1 2 0\n").is_ok());
    // a chain: x1, x1 -> x2, x2 -> x3, -x3
    let f = "p cnf 3 4\n1 0\n-1 2 0\n-2 3 0\n-3 0\n";
    assert!(check(f, "5 2 0 1 2 0\n6 3 0 5 3 0\n7 0 6 4 0\n").is_ok());
}
