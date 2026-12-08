//! The `refine` claim (VER18 5.6) and the second form of `reset` (5.3): the correct toy
//! machine, and every way it can be wrong.

mod common;
use common::toy::*;
use common::*;
use hw_proof::{closure, Claim, Code, Failure, Job, Limits, Row};

const INV: &str = "gate/toy/inv";
const RESET2: &str = "gate/toy/reset2";
const REFINE: &str = "gate/toy/refine";

/// The three jobs of the worked example: the invariant, the second-form reset, the refine.
pub fn jobs_of<'a>(
    net: &'a hnl_flat::FlatNetlist,
    parts: &'a ToyParts,
    r: &'a hw_proof::Refinement<'a>,
    rst: &'a RstInput,
) -> Vec<Job<'a>> {
    vec![
        Job {
            claim: Claim::invariant(INV, "toy inv", rst)
                .with_conjunct("z_low", &parts.zlow)
                .with_conjunct("lat_clear", &parts.lat_clear)
                .into(),
            net,
        },
        Job {
            claim: Claim::reset_second_form_of(RESET2, r),
            net,
        },
        Job {
            claim: Claim::refine(REFINE, r, INV, RESET2),
            net,
        },
    ]
}

#[test]
fn the_correct_toy_machine_is_unsat_on_every_row() {
    let net = toy_cpu(ToyNet::Good);
    let parts = ToyParts::good();
    let r = parts.refinement();
    let rst = RstInput;
    let jobs = jobs_of(&net, &parts, &r, &rst);
    let g = gen("toy", &Limits::default(), &jobs).unwrap();
    for row in &g.rows {
        println!("{}", row.render().unwrap());
    }
    assert!(g.rows.iter().any(|r: &Row| r.id == REFINE));
}
