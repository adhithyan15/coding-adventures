//! Seeded fuzz: random call sequences with random widths, foreign signals and
//! random instance names.  The only assertion is the contract: **no panic**,
//! and an `Ok` netlist always validates.

mod common;

use common::Rng;
use hnl_builder::{Bus, NetlistBuilder, Sig};
use ingot4_netlist::*;

fn pick_bus(rng: &mut Rng, pool: &[Sig]) -> Bus {
    // Mostly the right sizes, sometimes wrong ones, sometimes empty.
    let len = match rng.below(10) {
        0 => 0,
        1 => rng.below(40) as usize,
        2..=4 => 4,
        5 | 6 => 8,
        7 => 12,
        _ => 1 + rng.below(17) as usize,
    };
    (0..len)
        .map(|_| pool[rng.below(pool.len() as u64) as usize])
        .collect()
}

const NAMES: [&str; 6] = ["u", "u_1", "bad name", "", "x;y", "ok_name"];

#[test]
fn hostile_random_call_sequences_never_panic() {
    let mut rng = Rng::new(99);
    let mut oks = 0;
    let mut errs = 0;
    for round in 0..3_000 {
        let mut other = NetlistBuilder::new("other");
        let foreign: Vec<Sig> = (0..40).map(|i| other.input_bit(&format!("f{i}"))).collect();
        let mut b = NetlistBuilder::new("top");
        let mut pool: Vec<Sig> = (0..24).map(|i| b.input_bit(&format!("i{i}"))).collect();
        for _ in 0..(1 + rng.below(8)) {
            if rng.below(12) == 0 {
                pool.push(foreign[rng.below(40) as usize]);
            }
            let s = |rng: &mut Rng, pool: &[Sig]| pool[rng.below(pool.len() as u64) as usize];
            let (a, x, c) = (s(&mut rng, &pool), s(&mut rng, &pool), s(&mut rng, &pool));
            let (b1, b2, b3) = (
                pick_bus(&mut rng, &pool),
                pick_bus(&mut rng, &pool),
                pick_bus(&mut rng, &pool),
            );
            let name = NAMES[rng.below(NAMES.len() as u64) as usize];
            match rng.below(14) {
                0 => {
                    alu(&mut b, &b1, &b2, &b3, a);
                }
                1 => {
                    alu_inst(&mut b, name, &b1, &b2, &b3, a);
                }
                2 => {
                    acc_cy(&mut b, &b1, a, x, c, a, x);
                }
                3 => {
                    acc_cy_inst(&mut b, name, &b1, a, x, c, a, x);
                }
                4 => {
                    let w = RegWrite {
                        we: a,
                        addr: b1.clone(),
                        data: b2.clone(),
                    };
                    regfile(&mut b, x, c, &w, &w, &b3);
                }
                5 => {
                    let w = RegWrite {
                        we: a,
                        addr: b1.clone(),
                        data: b2.clone(),
                    };
                    regfile_inst(&mut b, name, x, c, &w, &w, &b3);
                }
                6 => {
                    pc(&mut b, &b1, a, x, c, a);
                }
                7 => {
                    pc_inst(&mut b, name, &b1, a, x, c, a);
                }
                8 => {
                    return_stack(&mut b, a, x, &b1, c, a);
                }
                9 => {
                    return_stack_inst(&mut b, name, a, x, &b1, c, a);
                }
                10 => {
                    return_stack_n(&mut b, rng.below(40) as usize, a, x, &b1, c, a);
                }
                11 => {
                    decode(&mut b, &b1, a);
                }
                12 => {
                    decode_inst(&mut b, name, &b1, a);
                }
                _ => {
                    jcn_taken(&mut b, &b1, a, x, c);
                    pc_module(&mut b, rng.below(40) as usize);
                    return_stack_module(&mut b, rng.below(40) as usize);
                }
            }
        }
        match b.finish() {
            Ok(nl) => {
                oks += 1;
                // Valid builds still have to be valid netlists.  (Outputs are
                // not declared, so only structural validity is meaningful.)
                let r = nl.validate();
                assert!(r.ok(), "round {round}: {:?}", r.errors);
            }
            Err(e) => {
                errs += 1;
                assert!(e.to_string().len() < 600);
            }
        }
    }
    // The generator really does exercise both outcomes.
    assert!(oks > 50 && errs > 500, "oks={oks} errs={errs}");
}
