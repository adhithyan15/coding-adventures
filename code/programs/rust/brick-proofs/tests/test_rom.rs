//! `rom-image` and `read-reg` on the proofs side (ING05 slice B2): registration, the image checked
//! on every address, the digest and the module names, each model sabotage rejected in every set,
//! **netlist** mutants rejected, and the one sabotage that needs a longer register.

use brick_models::models::read_reg::{Params, ReadRegCell, ReadRegModel};
use brick_models::models::rom_image::RomImageModel;
use brick_models::models::rom_model::RomModel;
use brick_proofs::bricks::{read_reg as reg_brick, rom_image as rom_brick};
use brick_proofs::kit::{self, BrickProof, Role};
use hnl_bricks_mem::{rom_image_module, RomRead};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, CellKind, FlatNetlist, FlopKind, Machine};
use hw_proof::{BrickKind, Claim, Failure, Job};

/// `width` bits of `v`, LSB first.
fn bits(v: u64, width: usize) -> Vec<bool> {
    (0..width).map(|k| (v >> k) & 1 == 1).collect()
}

fn word(v: &[bool]) -> u64 {
    v.iter().enumerate().map(|(k, &b)| u64::from(b) << k).sum()
}

fn bricks() -> [Box<dyn BrickProof>; 2] {
    [Box::new(reg_brick::Brick), Box::new(rom_brick::Brick)]
}

#[test]
fn registration_of_the_two_bricks() {
    let [reg, rom] = bricks();
    assert_eq!((reg.name(), rom.name()), ("read-reg", "rom-image"));
    assert_eq!((reg.kind(), rom.kind()), (BrickKind::Seq, BrickKind::Comb));
    for b in bricks() {
        assert!(b.invariants().is_empty() && !b.time_dependent());
        let sets = b.sets();
        assert_eq!(sets.len(), 2, "{}", b.name());
        assert_eq!((sets[0].role, sets[1].role), (Role::Real, Role::Twin));
        for s in &sets {
            assert!(s.obligations.contains(&"miter".to_string()));
            assert!(s.obligations.contains(&"exhaustive".to_string()));
        }
        assert!(kit::registry(&[b.as_ref()]).is_ok());
        for h in b.hostile() {
            assert!(b.build(&h).is_err(), "{} {h:?}", b.name());
        }
        for s in &sets {
            assert!(b.build(&s.params).is_ok());
            assert!(b.build(&format!("{};", s.params)).is_err());
        }
    }
    assert_eq!(reg_brick::Brick.sets()[0].module, "read_reg_w8");
}

#[test]
fn the_builder_and_brick_kit_compute_the_same_image_digest() {
    for (a, d) in [(8usize, 8usize), (3, 4), (5, 16), (2, 12)] {
        let mut image = rom_brick::image(a);
        image.truncate(1 << a);
        for w in &mut image {
            *w &= (1 << d) - 1;
        }
        image.push(0);
        image.truncate(1 << a);
        let cfg = hnl_bricks_mem::RomImageCfg {
            addr_w: a,
            data_w: d,
            image: image.clone(),
            read: RomRead::Async,
        };
        let blob = brick_kit::blob::image(&image, d as u32).unwrap();
        assert_eq!(cfg.image_digest().unwrap(), blob.digest(), "{a} {d}");
    }
    // and the params and module name of the registered sets carry it
    for s in rom_brick::Brick.sets() {
        let digest = s.params.split("image=sha256:").nth(1).unwrap();
        assert!(
            s.module.ends_with(&digest[..12]),
            "{} {}",
            s.module,
            s.params
        );
    }
}

#[test]
fn images_that_differ_in_one_word_get_different_module_names() {
    let mut cfg = rom_brick::cfg(8, 8);
    let mut names = std::collections::BTreeSet::new();
    names.insert(cfg.module_name().unwrap());
    for k in [0usize, 1, 127, 239, 255] {
        let mut image = rom_brick::image(8);
        image.resize(256, 0);
        image[k] ^= 1;
        cfg.image = image;
        assert!(names.insert(cfg.module_name().unwrap()), "word {k}");
    }
}

/// Every address of the real and twin netlists, simulated, against the image.
#[test]
fn the_registered_netlists_read_the_image_on_every_address() {
    for (s, (a, d)) in rom_brick::Brick.sets().iter().zip([(8, 8), (3, 4)]) {
        let net = rom_brick::Brick.build(&s.params).unwrap();
        let rom = RomModel::new(a, d, &rom_brick::image(a as usize)).unwrap();
        let m = Machine::new(&net).unwrap();
        let mut checked = 0;
        for addr in 0..1u64 << a {
            let out = m.outputs(&bits(addr, a as usize)).unwrap();
            assert_eq!(word(&out), rom.read(addr), "{addr}");
            checked += 1;
        }
        assert_eq!(checked, 1 << a);
    }
}

#[test]
fn every_model_sabotage_is_rejected_by_a_counterexample_in_every_set() {
    for b in bricks() {
        assert!(b.sabotages().len() >= 3);
        for i in 0..b.sabotages().len() {
            let mut verdicts = Vec::new();
            let result = b.prove(Some(i), &mut |jobs: &[Job<'_>]| {
                for job in jobs {
                    let r = hw_proof::prove(&job.claim, job.net, &kit::limits());
                    verdicts.push((job.claim.id().to_string(), r.map(|_| ())));
                }
                Err(kit::refusal("probe finished"))
            });
            assert!(result.is_err());
            assert_eq!(verdicts.len(), 2, "one functional claim per set");
            for (id, v) in verdicts {
                let what = &b.sabotages()[i];
                let err = v.expect_err(&format!("{what} accepted for {id}"));
                assert!(
                    matches!(err, Failure::Counterexample(_)),
                    "{what} {id}: not a counterexample: {err}"
                );
            }
        }
        assert!(b.prove(Some(99), &mut |_| panic!("no engine")).is_err());
    }
}

// ------------------------------------------------------------------------ netlist sabotage --

/// Whether the engine finds a counterexample for `claim` against `net`.
fn counterexample(claim: &Claim<'_>, net: &FlatNetlist) -> bool {
    net.validate().expect("the mutant is still a netlist");
    match hw_proof::prove(claim, net, &kit::limits()) {
        Ok(_) => false,
        Err(e) => {
            assert!(matches!(e, Failure::Counterexample(_)), "{e}");
            true
        }
    }
}

/// The netlist of a ROM with another image, as the top.
fn rom_with(image: Vec<u64>) -> FlatNetlist {
    let mut cfg = rom_brick::cfg(8, 8);
    cfg.image = image;
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = rom_image_module(&mut b, &cfg);
    let mut nl = b.finish().unwrap();
    nl.top = name;
    from_netlist(&nl).unwrap()
}

#[test]
fn rom_netlist_mutants_are_rejected() {
    let rom = RomModel::new(8, 8, &rom_brick::image(8)).unwrap();
    let spec = RomImageModel::new(&rom);
    let claim = Claim::comb("gate/brick/test/rom", "", &spec);
    let good = rom_with(rom_brick::image(8));
    assert!(!counterexample(&claim, &good));

    // one image word changed (a different netlist, built by the same builder)
    let mut image = rom_brick::image(8);
    image[100] ^= 0x10;
    assert!(counterexample(&claim, &rom_with(image)));
    // an unprogrammed word reading 1
    let mut image = rom_brick::image(8);
    image.resize(256, 0);
    image[250] = 1;
    assert!(counterexample(&claim, &rom_with(image)));

    // the top address bit ignored: everything that read addr[7] reads constant 0
    let mut m = good.clone();
    let top = 2 + 7u32;
    let mut rewired = 0;
    for c in &mut m.cells {
        for slot in &mut c.ins {
            if *slot == top {
                *slot = 0;
                rewired += 1;
            }
        }
    }
    assert!(rewired > 0);
    assert!(counterexample(&claim, &m));

    // one multiplexer with its legs swapped
    let mut m = good.clone();
    let mux = m
        .cells
        .iter()
        .position(|c| c.kind == CellKind::Mux2)
        .unwrap();
    m.cells[mux].ins.swap(0, 1);
    assert!(counterexample(&claim, &m));
}

#[test]
fn read_reg_netlist_mutants_are_rejected() {
    let spec = ReadRegModel::new(Params { width: 8 });
    let claim = Claim::step("gate/brick/test/read-reg", "", &spec);
    let good = reg_brick::Brick.build("width=8").unwrap();
    assert!(!counterexample(&claim, &good));

    // enable ignored: every recirculating mux takes d on both legs
    let mut m = good.clone();
    let mut changed = 0;
    for c in m.cells.iter_mut().filter(|c| c.kind == CellKind::Mux2) {
        c.ins[0] = c.ins[1];
        changed += 1;
    }
    assert_eq!(changed, 8);
    assert!(counterexample(&claim, &m));

    // reset missing
    let mut m = good.clone();
    for f in &mut m.flops {
        f.kind = FlopKind::Dff;
        f.r = None;
    }
    assert!(counterexample(&claim, &m));
}

/// "Captures one clock late" (ING05 4.1) needs a second register, so the state width differs and
/// no step claim can be made of it.  Co-simulation with the behavioural cell catches it
/// (`tested`, on this stimulus).
#[test]
fn a_capture_one_clock_late_disagrees_with_the_cell() {
    let good = reg_brick::Brick.build("width=8").unwrap();
    // a second stage: q is the delayed copy of the first register
    let mut late = good.clone();
    let first_q = u32::try_from(late.first_flop_id()).unwrap();
    let flops = late.flops.len() as u32;
    let mut stage_two = late.flops.clone();
    for (k, f) in stage_two.iter_mut().enumerate() {
        f.d = first_q + k as u32;
    }
    late.flops.extend(stage_two);
    // the new flops sit after the old ones, so every cell id moves up by their number
    let shift = |id: &mut u32| {
        if *id >= first_q + flops {
            *id += flops;
        }
    };
    for c in &mut late.cells {
        c.ins.iter_mut().for_each(shift);
    }
    for f in &mut late.flops {
        shift(&mut f.d);
        shift(&mut f.clk);
        if let Some(r) = &mut f.r {
            shift(r);
        }
    }
    for o in &mut late.outputs {
        o.bits.iter_mut().for_each(shift);
    }
    for (k, bit) in late.outputs[0].bits.iter_mut().enumerate() {
        *bit = first_q + flops + k as u32;
    }
    // symbols name ids; drop them rather than renumber (they carry no behaviour)
    late.symbols.clear();
    late.validate().expect("still a netlist");

    let disagreements = |net: &FlatNetlist| {
        let mut m = Machine::new(net).unwrap();
        let mut cell = ReadRegCell::new();
        let mut bad = 0;
        for t in 0..64u64 {
            let (rst, en, d) = (t == 0, t % 3 != 0, (t * 37 + 5) & 0xFF);
            // inputs, in order: clk, rst, en, d[8]
            let mut u = vec![false, rst, en];
            u.extend(bits(d, 8));
            if word(&m.step(&u).unwrap()) != cell.output(rst) {
                bad += 1;
            }
            cell.clock(rst, en, d, 8);
        }
        bad
    };
    assert_eq!(disagreements(&good), 0);
    assert!(disagreements(&late) > 0);
}

/// The external vote (`hnl-verilog-votes`, run locally) is about **this** module: its record names
/// the module digest of the real set's claim, and its equivalence with the image's `case` table
/// passed.  A changed ROM netlist with a stale record fails here.
#[test]
fn the_verilog_vote_is_about_the_claimed_module() {
    let real = &rom_brick::Brick.sets()[0];
    let net = rom_brick::Brick.build(&real.params).unwrap();
    let digest = kit::module_digest(&net).unwrap();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../hnl-verilog-votes/results")
        .join(format!("{}.json", real.module));
    let record = std::fs::read_to_string(&path).expect("the committed vote record");
    let hex = digest.strip_prefix("hnlf-sha256:").unwrap();
    assert!(record.contains(&format!("\"hnlf_sha256\": \"{hex}\"")));
    assert!(record.contains("\"yosys_equiv\": {\"outcome\": \"pass\""));
}
