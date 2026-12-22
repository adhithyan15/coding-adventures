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

/// The `netlist` digest of the committed row of `receipts/top.txt` that starts `claim <id>`.
fn committed_netlist_hash(id: &str) -> String {
    let text = std::fs::read_to_string("receipts/top.txt").expect("receipts/top.txt");
    let row = text
        .lines()
        .find(|l| l.starts_with(&format!("claim {id} ")))
        .unwrap_or_else(|| panic!("no committed row for {id}"));
    let words: Vec<&str> = row.split_whitespace().collect();
    let at = words
        .iter()
        .position(|w| *w == "netlist")
        .expect("netlist field");
    words[at + 1].to_string()
}

fn hash_of(net: &hnl_flat::FlatNetlist) -> String {
    hnl_flat::identity(&hnl_flat::write(net).expect("valid HNLF"))
}

/// The lane rows of `receipts/top.txt` carry the hash of the CUT, not of the chip; the chip's
/// hash is only in the `top/reset` row. What ties the two is that `gen-top` and `check-top` cut the
/// lanes from the same `top` they hash for the reset row. This test pins both ends to the
/// committed file independently of the proof run, so a changed chip with stale receipts fails.
#[test]
fn the_committed_lane_rows_hold_the_hashes_of_cuts_of_the_chip_built_now() {
    let top = ingotg1_proofs::blocks::top_net().expect("the chip builds");
    assert_eq!(
        committed_netlist_hash(ingotg1_proofs::TOP_RESET_ID),
        hash_of(&top),
        "top/reset row is not the hash of the chip built now"
    );
    for k in 0..4 {
        let lc = ingotg1_proofs::blocks::lane_cut(&top, k).expect("the lane cut");
        let want = hash_of(&lc.cut.net);
        for kind in ["step", "mask"] {
            let id = format!("gate/ingotg1/top/lane{k}-{kind}/miter");
            assert_eq!(committed_netlist_hash(&id), want, "{id}");
        }
    }
}

/// The G1-10 rows bind to what they are about, by the same convention: a product row holds the hash
/// of the two-copy netlist built from the chip built now, the budget and display rows the hashes of
/// the cuts, and the structure record holds the hash of the chip itself.
#[test]
fn the_committed_g1_10_rows_hold_the_hashes_of_what_they_are_about() {
    let b = blocks();
    for (k, m) in b.ni.iter().enumerate() {
        let id = format!("{}/miter", ingotg1_proofs::noninterference::ni_id(k));
        assert_eq!(committed_netlist_hash(&id), hash_of(&m.net), "{id}");
    }
    assert_eq!(
        committed_netlist_hash("gate/ingotg1/top/budget/miter"),
        hash_of(&b.budget.net)
    );
    for (bit, c) in b.display.iter().enumerate() {
        let id = format!("{}/miter", ingotg1_proofs::display::display_id(bit));
        assert_eq!(committed_netlist_hash(&id), hash_of(&c.net), "{id}");
    }
    // The chip the products, cuts and the simulation are made from is the chip of the reset row.
    let chip = hash_of(&b.top);
    assert_eq!(committed_netlist_hash(ingotg1_proofs::TOP_RESET_ID), chip);
    let record = std::fs::read_to_string("receipts/structure.txt").expect("receipts/structure.txt");
    for id in [
        ingotg1_proofs::structure::NI_STRUCTURE_ID,
        ingotg1_proofs::structure::PIN_TIMING_ID,
    ] {
        let line = record
            .lines()
            .find(|l| l.starts_with(&format!("claim {id} ")))
            .unwrap_or_else(|| panic!("no record for {id}"));
        assert!(
            line.contains(&format!(" netlist {chip} ")),
            "{id} is not about the chip"
        );
    }
    let budget_line = record
        .lines()
        .find(|l| {
            l.starts_with(&format!(
                "claim {} ",
                ingotg1_proofs::structure::BUDGET_STRUCTURE_ID
            ))
        })
        .unwrap();
    assert!(budget_line.contains(&format!(" netlist {} ", hash_of(&b.budget.net))));
}
