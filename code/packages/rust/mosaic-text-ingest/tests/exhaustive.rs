//! The length bounds on a small domain, completely: every string of up to
//! three of the pieces, every byte cap from 0 to 13, every char cap from 0 to
//! 4, every shape and overflow policy. The longest such string is 12 bytes, so
//! the byte caps cover every position it could be cut at, and one past.

mod common;

use common::{policies, promises_hold, PIECES};

#[test]
fn every_small_input_at_every_small_cap() {
    let mut inputs = vec![String::new()];
    let mut layer = vec![String::new()];
    for _ in 0..3 {
        layer = layer
            .iter()
            .flat_map(|head| PIECES.iter().map(move |piece| format!("{head}{piece}")))
            .collect();
        inputs.extend(layer.iter().cloned());
    }
    let pieces = PIECES.len();
    assert_eq!(inputs.len(), 1 + pieces + pieces.pow(2) + pieces.pow(3));
    let mut cases = 0_u32;
    for raw in &inputs {
        for max_bytes in 0..=13 {
            for max_chars in 0..=4 {
                for limits in policies(max_bytes, max_chars) {
                    promises_hold(raw.as_bytes(), &limits);
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, inputs.len() as u32 * 14 * 5 * 6);
    println!("exhaustive: {} inputs, {cases} cases", inputs.len());
}
