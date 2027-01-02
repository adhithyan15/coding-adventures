//! The ROM and read-register models on their own: the `BvDomain` form against the native form on
//! every address or state, every wrong model different from the right one, and the bounds.

use brick_models::models::{read_reg, rom_image, rom_model::RomModel};
use hw_proof::{BvDomain, Concrete, NativeIo, Pred, Spec, SpecIo};

fn lanes(v: u64, n: usize) -> Vec<u64> {
    (0..n).map(|k| (v >> k) & 1).collect()
}

fn word(v: &[u64]) -> u64 {
    v.iter().enumerate().map(|(k, l)| (l & 1) << k).sum()
}

fn rom_read(m: &rom_image::RomImageModel, addr_w: usize, addr: u64) -> u64 {
    let mut d = Concrete::new();
    let io = SpecIo {
        inputs: vec![lanes(addr, addr_w)],
        state: Vec::new(),
    };
    let out = m.eval(&mut d, &io);
    assert!(d.fault().is_none() && out.next.is_none());
    word(&out.outputs[0])
}

fn sample() -> RomModel {
    RomModel::new(3, 4, &[9, 0, 6, 15, 1, 5]).unwrap()
}

#[test]
fn rom_model_reads_the_list_and_zero_past_it() {
    let m = sample();
    assert_eq!((m.addr_w(), m.data_w(), m.programmed()), (3, 4, 6));
    let all: Vec<u64> = (0..8).map(|a| m.read(a)).collect();
    assert_eq!(all, [9, 0, 6, 15, 1, 5, 0, 0]);
    assert_eq!(m.read(8 + 2), 6, "only addr_w bits of the address exist");
    assert_eq!(m.read(u64::MAX), 0);
    let zeros = RomModel::new(2, 8, &[0, 0]).unwrap();
    assert_eq!(zeros.programmed(), 0);
}

#[test]
fn rom_model_bounds_are_errors_never_panics() {
    for (a, d, words) in [
        (0, 4, vec![]),
        (17, 4, vec![]),
        (u64::MAX, 4, vec![]),
        (3, 0, vec![]),
        (3, 17, vec![]),
        (3, u64::MAX, vec![]),
        (1, 4, vec![0; 3]),
        (3, 4, vec![16]),
        (3, 16, vec![u64::MAX]),
    ] {
        assert!(RomModel::new(a, d, &words).is_err(), "{a} {d} {words:?}");
    }
    assert!(RomModel::new(16, 16, &vec![0xFFFF; 1 << 16]).is_ok());
}

#[test]
fn rom_forms_agree_and_every_fault_differs() {
    let rom = sample();
    let right = rom_image::RomImageModel::new(&rom);
    let native = rom_image::native(&rom);
    for a in 0..8 {
        let n = native(&NativeIo {
            inputs: vec![a],
            state: 0,
        });
        assert_eq!(n.outputs, [rom.read(a)]);
        assert_eq!(rom_read(&right, 3, a), rom.read(a), "{a}");
    }
    use rom_image::Fault::*;
    for (fault, wrong_at) in [
        (OneWordChanged, vec![3]),
        (TopAddressBitIgnored, vec![4, 5, 6, 7]),
        (UnlistedReadsOne, vec![6, 7]),
    ] {
        let wrong = rom_image::RomImageModel::wrong(&rom, fault);
        let differs: Vec<u64> = (0..8)
            .filter(|&a| rom_read(&wrong, 3, a) != rom.read(a))
            .collect();
        assert_eq!(differs, wrong_at, "{fault:?}");
    }
}

#[test]
fn rom_files_list_the_model_and_its_import() {
    let names: Vec<&str> = rom_image::FILES.iter().map(|(n, _)| *n).collect();
    assert_eq!(names, ["rom_image.rs", "rom_model.rs"]);
}

fn step(m: &read_reg::ReadRegModel, w: usize, i: [u64; 4], state: u64) -> (u64, u64) {
    let mut d = Concrete::new();
    let io = SpecIo {
        inputs: vec![
            lanes(i[0], 1),
            lanes(i[1], 1),
            lanes(i[2], 1),
            lanes(i[3], w),
        ],
        state: lanes(state, w),
    };
    let out = m.eval(&mut d, &io);
    assert!(d.fault().is_none());
    (word(&out.outputs[0]), word(&out.next.expect("sequential")))
}

#[test]
fn read_reg_forms_agree_and_every_fault_differs() {
    use read_reg::{Fault, Params, ReadRegCell, ReadRegModel};
    for width in [1u64, 2, 3] {
        let p = Params { width };
        let w = width as usize;
        let right = ReadRegModel::new(p);
        let native = read_reg::native(p);
        let faults = [
            Fault::EnableIgnored,
            Fault::ResetMissing,
            Fault::ReadThrough,
        ];
        let mut differed = [false; 3];
        for state in 0..(1u64 << w) {
            for code in 0..(1u64 << (3 + w)) {
                let i = [0, code & 1, (code >> 1) & 1, code >> 2 & ((1 << w) - 1)];
                let got = step(&right, w, i, state);
                let n = native(&NativeIo {
                    inputs: i.to_vec(),
                    state,
                });
                assert_eq!(got, (n.outputs[0], n.next), "{state} {i:?}");
                let mut cell = ReadRegCell::new();
                cell.clock(false, true, state, width);
                assert_eq!(cell.output(i[1] == 1), got.0);
                cell.clock(i[1] == 1, i[2] == 1, i[3], width);
                assert_eq!(cell.output(false), got.1);
                for (k, f) in faults.iter().enumerate() {
                    differed[k] |= step(&ReadRegModel::wrong(p, *f), w, i, state) != got;
                }
            }
        }
        assert_eq!(differed, [true; 3], "width {width}");
    }
    let mut d = Concrete::new();
    let io = SpecIo {
        inputs: vec![vec![0], vec![1]],
        state: Vec::new(),
    };
    assert_eq!(read_reg::ReadRegRst.eval(&mut d, &io), vec![1]);
}

#[test]
fn read_reg_bounds_refuse() {
    use read_reg::{Params, ReadRegCell, ReadRegModel};
    for width in [0, 17, 64, u64::MAX] {
        let p = Params { width };
        assert!(p.check().is_err());
        assert!(std::panic::catch_unwind(|| ReadRegModel::new(p)).is_err());
        assert!(std::panic::catch_unwind(|| {
            let _ = read_reg::native(p);
        })
        .is_err());
        assert!(
            std::panic::catch_unwind(|| ReadRegCell::new().clock(false, true, 1, width)).is_err()
        );
    }
    assert_eq!(Params { width: 16 }.state_bits(), 16);
}
