//! The whole chip: what the P8 reset claim is about, and the documented reset image.

mod common;

use common::{blocks, step_at};
use ingotg1_proofs::reset_spec::{RESET_PINS, TOP_RST_N};

#[test]
fn the_reset_pin_index_is_the_position_of_rst_n_in_the_port_list() {
    let top = &blocks().top;
    let names: Vec<&str> = top.inputs.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["ui_in", "uio_in", "clk", "rst_n", "ena"]);
    assert_eq!(names[TOP_RST_N.0], "rst_n");
    assert_eq!(top.inputs[TOP_RST_N.0].width, 1);
}

#[test]
fn the_chip_has_229_flops_all_asynchronously_reset() {
    let top = &blocks().top;
    assert_eq!(top.flops.len(), 229);
    assert!(ingotg1_proofs::blocks::all_dff_r(top));
}

#[test]
fn the_documented_flop_groups_exist_and_add_up() {
    let top = &blocks().top;
    // GPU00 section 3.5: per lane 45 flops (r0..r3 x 8, moff, c x 6, d x 6); front 9; lead 12;
    // brick h 10, v 10, hs, vs.
    let count = |p: &str| {
        top.symbols
            .iter()
            .filter(|s| {
                s.name.starts_with(p) && ingotg1_proofs::cutnet::flop_index_of(top, s.id).is_some()
            })
            .count()
    };
    assert_eq!(count("u_front_done"), 1);
    assert_eq!(count("u_front_ir"), 8);
    assert_eq!(count("u_vga_h"), 10);
    assert_eq!(count("u_vga_v"), 10);
    assert_eq!(count("u_lead_f"), 8);
    for k in 0..4 {
        let lane = |suffix: &str| count(&format!("u_lane{k}_{suffix}"));
        assert_eq!(lane("moff"), 1, "lane {k}");
        assert_eq!(lane("c"), 6, "lane {k}");
        assert_eq!(lane("d"), 6, "lane {k}");
        assert_eq!(top.flops.len(), 229);
    }
}

#[test]
fn the_reset_image_pins_are_the_documented_constants_for_any_inputs() {
    let pins = &blocks().top_pins;
    let n_i = hnl_aig::import(pins).unwrap().i.len();
    assert_eq!(n_i, 19);
    let mut x = 0x0DDB_1A5E_5BAD_5EEDu64;
    for _ in 0..500 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let i: Vec<bool> = (0..n_i)
            .map(|k| (x.rotate_left(k as u32 % 64) >> 3) & 1 == 1)
            .collect();
        let (o, _) = step_at(pins, &i, &[]);
        let word = |lo: usize| (0..8).fold(0u64, |a, k| a | (u64::from(o[lo + k]) << k));
        assert_eq!((word(0), word(8), word(16)), RESET_PINS);
    }
}

#[test]
fn the_reset_pins_have_both_syncs_high_and_no_colour() {
    let (uo, uio, oe) = RESET_PINS;
    assert_eq!(uo >> 7 & 1, 1, "hsync_n");
    assert_eq!(uo >> 3 & 1, 1, "vsync_n");
    assert_eq!(uo & !0x88, 0, "colour bits");
    assert_eq!(uio, 0);
    assert_eq!(oe, 0x3F);
}
