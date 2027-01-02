//! `rom-image` and `read-reg` (ING05 slice B2), simulated against the image itself: every address
//! of every shape, inline and instance form, the digest in the module name, and hostile
//! parameters.

use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;
use hnl_bricks_mem::{
    read_reg, read_reg_inst, read_reg_module, rom_image, rom_image_inst, rom_image_module,
    rom_table, RomClock, RomImageCfg, RomRead, READ_REG_MAX_WIDTH, ROM_MAX_ADDR_W, ROM_MAX_NODES,
};
use hnl_builder::NetlistBuilder;

/// A deterministic pseudo-random stream (xorshift), so a failure reproduces.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn set(sim: &mut HnlSimulator64, name: &str, width: usize, v: u64) {
    let lanes: Vec<u64> = (0..width)
        .map(|i| u64::from((v >> i) & 1 == 1) * u64::MAX)
        .collect();
    sim.set_input_lanes(name, &lanes).unwrap();
}

fn read(sim: &HnlSimulator64, name: &str) -> u64 {
    sim.read_lane(name, 0).unwrap()
}

fn cfg(addr_w: usize, data_w: usize, image: Vec<u64>, read: RomRead) -> RomImageCfg {
    RomImageCfg {
        addr_w,
        data_w,
        image,
        read,
    }
}

fn random_image(rng: &mut Rng, words: usize, data_w: usize) -> Vec<u64> {
    (0..words)
        .map(|_| rng.next() & ((1u64 << data_w) - 1))
        .collect()
}

fn rom_netlist(c: &RomImageCfg, instance: bool) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let clock = (c.read == RomRead::Sync1).then(|| {
        let clk = b.input_bit("clk");
        let rst = b.input_bit("rst");
        let en = b.input_bit("en");
        RomClock { en, clk, rst }
    });
    let addr = b.input("addr", c.addr_w);
    let data = if instance {
        rom_image_inst(&mut b, "u0", c, &addr, clock).unwrap()
    } else {
        rom_image(&mut b, c, &addr, clock).unwrap()
    };
    b.output_bus("data", &data);
    b.finish().expect("builds")
}

fn word_at(image: &[u64], a: u64) -> u64 {
    image.get(a as usize).copied().unwrap_or(0)
}

#[test]
fn every_address_reads_the_image_in_both_forms() {
    let mut rng = Rng(0x5eed);
    for (addr_w, data_w) in [(1, 1), (3, 4), (8, 8), (5, 16), (9, 2)] {
        // a full image, a short one (reads 0 past the end), an empty one and all ones
        let full = 1usize << addr_w;
        for image in [
            random_image(&mut rng, full, data_w),
            random_image(&mut rng, full / 2 + 1, data_w),
            Vec::new(),
            vec![(1u64 << data_w) - 1; full],
        ] {
            for instance in [false, true] {
                let c = cfg(addr_w, data_w, image.clone(), RomRead::Async);
                let mut sim = HnlSimulator64::new(&rom_netlist(&c, instance)).unwrap();
                for a in 0..full as u64 {
                    set(&mut sim, "addr", addr_w, a);
                    assert_eq!(
                        read(&sim, "data"),
                        word_at(&image, a),
                        "{addr_w}/{data_w} {a}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_sync1_read_answers_the_captured_address() {
    let mut rng = Rng(77);
    let image = random_image(&mut rng, 12, 6);
    for instance in [false, true] {
        let c = cfg(4, 6, image.clone(), RomRead::Sync1);
        let mut sim = HnlSimulator64::new(&rom_netlist(&c, instance)).unwrap();
        let mut held = 0u64;
        for t in 0..300 {
            let rst = u64::from(t == 0 || rng.next() & 31 == 0);
            let en = rng.next() & 1;
            let a = rng.next() & 15;
            set(&mut sim, "rst", 1, rst);
            set(&mut sim, "en", 1, en);
            set(&mut sim, "addr", 4, a);
            if rst == 1 {
                held = 0;
            }
            assert_eq!(read(&sim, "data"), word_at(&image, held), "t={t}");
            sim.tick("clk").unwrap();
            if rst == 0 && en == 1 {
                held = a;
            }
        }
    }
}

#[test]
fn read_reg_holds_until_enabled_in_both_forms() {
    for width in [1, 3, 8, READ_REG_MAX_WIDTH] {
        for instance in [false, true] {
            let mut b = NetlistBuilder::new("top");
            let clk = b.input_bit("clk");
            let rst = b.input_bit("rst");
            let en = b.input_bit("en");
            let d = b.input("d", width);
            let q = if instance {
                read_reg_inst(&mut b, "u0", &d, en, clk, rst).unwrap()
            } else {
                read_reg(&mut b, &d, en, clk, rst).unwrap()
            };
            b.output_bus("q", &q);
            let nl = b.finish().expect("builds");
            let mut sim = HnlSimulator64::new(&nl).unwrap();
            let mut rng = Rng(5 + width as u64);
            let mut held = 0u64;
            for t in 0..200 {
                let rst = u64::from(t == 0 || rng.next() & 15 == 0);
                let en = rng.next() & 1;
                let d = rng.next() & ((1u64 << width) - 1);
                set(&mut sim, "rst", 1, rst);
                set(&mut sim, "en", 1, en);
                set(&mut sim, "d", width, d);
                if rst == 1 {
                    held = 0;
                }
                assert_eq!(read(&sim, "q"), held, "w={width} t={t}");
                sim.tick("clk").unwrap();
                if rst == 0 && en == 1 {
                    held = d;
                }
            }
        }
    }
}

#[test]
fn one_changed_word_gives_another_module_name_and_both_live_in_one_netlist() {
    let a = cfg(3, 8, vec![1, 2, 3, 4], RomRead::Async);
    let mut changed = a.clone();
    changed.image[2] = 7;
    assert_ne!(a.module_name().unwrap(), changed.module_name().unwrap());
    let mut b = NetlistBuilder::new("top");
    let addr = b.input("addr", 3);
    let x = rom_image_inst(&mut b, "u0", &a, &addr, None).unwrap();
    let y = rom_image_inst(&mut b, "u1", &changed, &addr, None).unwrap();
    // the same image asked for twice shares one module
    let z = rom_image_inst(&mut b, "u2", &a, &addr, None).unwrap();
    b.output_bus("x", &x);
    b.output_bus("y", &y);
    b.output_bus("z", &z);
    let nl = b.finish().expect("builds");
    assert_eq!(nl.modules.len(), 3, "top and two ROM modules");
    let mut sim = HnlSimulator64::new(&nl).unwrap();
    set(&mut sim, "addr", 3, 2);
    assert_eq!(
        (read(&sim, "x"), read(&sim, "y"), read(&sim, "z")),
        (3, 7, 3)
    );
}

#[test]
fn the_name_carries_the_shape_the_read_form_and_the_digest() {
    let c = cfg(8, 8, vec![1, 0, 2, 0, 0], RomRead::Async);
    let name = c.module_name().unwrap();
    let digest = c.image_digest().unwrap();
    assert_eq!(name, format!("rom_image_a8_d8_async_{}", &digest[..12]));
    // trailing zeros read alike, so they share the digest
    let trimmed = cfg(8, 8, vec![1, 0, 2], RomRead::Async);
    assert_eq!(trimmed.module_name().unwrap(), name);
    // the shape and the read form are not in the digest, so they are in the name
    for other in [
        cfg(9, 8, c.image.clone(), RomRead::Async),
        cfg(8, 7, c.image.clone(), RomRead::Async),
        cfg(8, 8, c.image.clone(), RomRead::Sync1),
    ] {
        assert_ne!(other.module_name().unwrap(), name);
    }
}

#[test]
fn hostile_parameters_are_typed_errors_never_panics() {
    let refused = [
        cfg(0, 8, vec![], RomRead::Async),
        cfg(ROM_MAX_ADDR_W + 1, 8, vec![], RomRead::Async),
        cfg(usize::MAX, 8, vec![], RomRead::Async),
        cfg(4, 0, vec![], RomRead::Async),
        cfg(4, 17, vec![], RomRead::Async),
        cfg(4, usize::MAX, vec![], RomRead::Async),
        cfg(2, 8, vec![0; 5], RomRead::Async),
        cfg(2, 4, vec![16], RomRead::Async),
        cfg(2, 16, vec![u64::MAX], RomRead::Async),
    ];
    for c in refused {
        assert!(c.check().is_err(), "{c:?}");
        assert!(c.image_digest().is_err());
        assert!(c.module_name().is_err());
        let mut b = NetlistBuilder::new("top");
        assert_eq!(rom_image_module(&mut b, &c), "");
        assert!(!b.is_ok());
        let mut b = NetlistBuilder::new("top");
        let addr = b.input("addr", 2);
        assert!(rom_table(&mut b, &c, &addr).is_none());
        assert!(rom_image_inst(&mut b, "u0", &c, &addr, None).is_none());
    }
    for width in [0, READ_REG_MAX_WIDTH + 1] {
        let mut b = NetlistBuilder::new("top");
        read_reg_module(&mut b, width);
        assert!(!b.is_ok());
    }
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let d = b.input("d", 17);
    assert!(read_reg(&mut b, &d, clk, clk, clk).is_none());
    let mut b = NetlistBuilder::new("top");
    let clk = b.input_bit("clk");
    let d = b.input("d", 17);
    assert!(read_reg_inst(&mut b, "u0", &d, clk, clk, clk).is_none());
}

#[test]
fn a_wrong_address_width_or_clock_is_refused() {
    let c = cfg(3, 4, vec![1], RomRead::Async);
    let mut b = NetlistBuilder::new("top");
    let addr = b.input("addr", 2);
    assert!(rom_image(&mut b, &c, &addr, None).is_none());
    assert!(!b.is_ok());

    let clock = |b: &mut NetlistBuilder| {
        let s = b.input_bit("s");
        RomClock {
            en: s,
            clk: s,
            rst: s,
        }
    };
    for (read, given) in [(RomRead::Async, true), (RomRead::Sync1, false)] {
        let c = cfg(3, 4, vec![1], read);
        let mut b = NetlistBuilder::new("top");
        let addr = b.input("addr", 3);
        let k = given.then(|| clock(&mut b));
        assert!(rom_image(&mut b, &c, &addr, k).is_none());
        let mut b = NetlistBuilder::new("top");
        let addr = b.input("addr", 3);
        let k = given.then(|| clock(&mut b));
        assert!(rom_image_inst(&mut b, "u0", &c, &addr, k).is_none());
    }
}

#[test]
fn a_table_past_the_node_cap_is_refused_not_truncated() {
    let mut rng = Rng(123);
    let big = cfg(16, 16, random_image(&mut rng, 1 << 16, 16), RomRead::Async);
    assert!(big.check().is_ok(), "the parameters are in range");
    let mut b = NetlistBuilder::new("top");
    let addr = b.input("addr", 16);
    assert!(rom_table(&mut b, &big, &addr).is_none());
    let why = format!("{:?}", b.error().expect("a typed error"));
    assert!(why.contains(&ROM_MAX_NODES.to_string()), "{why}");

    // a structured image of the widest shape needs almost no cells: address bit 3 on every bit
    let flat: Vec<u64> = (0..1u64 << 16).map(|a| ((a >> 3) & 1) * 0xFFFF).collect();
    let c = cfg(16, 16, flat, RomRead::Async);
    let nl = rom_netlist(&c, false);
    let cells: usize = nl.modules.iter().map(|m| m.1.instances.len()).sum();
    assert!(cells <= 16, "{cells}");
}
