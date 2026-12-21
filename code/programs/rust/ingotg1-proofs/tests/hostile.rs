//! P10, tested (not a receipt row): hostile ROM images through the whole chip.
//!
//! Whatever bytes the ROM holds, the chip must stay inside its own contract: no panic and no
//! simulator error, the pins always legal, and the reserved bytes behave as no-ops.

use ingotg1_netlist::{build_top, TopGpu, SLOTS};
use ingotg1_proofs::blocks::{LANES, WIDTH};

fn xorshift(x: &mut u64) -> u64 {
    *x ^= *x << 13;
    *x ^= *x >> 7;
    *x ^= *x << 17;
    *x
}

#[test]
fn random_roms_never_break_the_chip() {
    let nl = build_top(LANES, WIDTH).unwrap();
    let mut x = 0xC0FF_EE00_DEAD_BEEFu64;
    let roms: Vec<[u8; SLOTS]> = (0..64)
        .map(|_| std::array::from_fn(|_| xorshift(&mut x) as u8))
        .collect();
    let mut gpu = TopGpu::new(&nl, &roms).unwrap();
    gpu.release().unwrap();
    for cycle in 0..4000u64 {
        gpu.tick().unwrap();
        if cycle % 97 == 0 {
            for lane in 0..64 {
                let uo = gpu.uo(lane).unwrap();
                assert!(uo < 256);
                gpu.colour(lane).unwrap();
                gpu.syncs(lane).unwrap();
            }
        }
    }
    // Reset again in the middle of anything: the image is back.
    gpu.assert_reset().unwrap();
    for lane in 0..64 {
        assert_eq!(gpu.uo(lane).unwrap(), 0x88, "lane {lane}");
    }
}

#[test]
fn reserved_bytes_are_no_ops_and_end_freezes_the_colour() {
    let nl = build_top(LANES, WIDTH).unwrap();
    let reserved: [u8; SLOTS] = std::array::from_fn(|i| 0xE6 + (i as u8 * 17) % 25);
    let ends = [0xFFu8; SLOTS];
    let mut gpu = TopGpu::new(&nl, &[reserved, ends]).unwrap();
    gpu.release().unwrap();
    gpu.run(3000).unwrap();
    for lane in 0..2 {
        assert_eq!(gpu.colour(lane).unwrap(), 0, "lane {lane}");
    }
}

#[test]
fn a_rom_count_outside_one_to_sixty_four_is_refused() {
    let nl = build_top(LANES, WIDTH).unwrap();
    assert!(TopGpu::new(&nl, &[]).is_err());
    assert!(TopGpu::new(&nl, &vec![[0u8; SLOTS]; 65]).is_err());
}
