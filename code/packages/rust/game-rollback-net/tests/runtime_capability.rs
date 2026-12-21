//! VER08b runtime capability conformance for `game-rollback-net`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! On Linux, the runner executes representative success and refusal paths inside
//! a manifest-derived minimal sandbox. On non-Linux hosts, it reports `NOT-LIVE`.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use game_rollback_net::{
    decode_sync_checksum, encode_sync_checksum, verify_peer_checksum, InputFrame, ReceiveOutcome,
    RollbackConfig, RollbackError, RollbackSession, RollbackSim, AXIS_COUNT,
    SYNC_PACKET_WIRE_BYTES,
};

struct GateSim(u64);

impl RollbackSim for GateSim {
    fn save_state(&self, out: &mut [u8]) -> Result<usize, RollbackError> {
        out[0..8].copy_from_slice(&self.0.to_le_bytes());
        Ok(8)
    }

    fn load_state(&mut self, bytes: &[u8]) -> Result<(), RollbackError> {
        self.0 = u64::from_le_bytes(bytes[0..8].try_into().unwrap());
        Ok(())
    }

    fn step_tick(&mut self, _tick: u64, inputs: &[InputFrame]) -> Result<(), RollbackError> {
        for inp in inputs {
            self.0 = self.0.wrapping_add(inp.buttons_mask);
        }
        Ok(())
    }
}

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    Box::new(|| {
        let mut checks = Vec::new();
        if let Ok(cfg) = RollbackConfig::new(2, 8, 0, 64, 8) {
            if let Ok(mut session) = RollbackSession::new(cfg) {
                let mut sim = GateSim(0);
                let mut stepped = true;
                for _ in 0..3_u64 {
                    if session
                        .submit_local_input(0, InputFrame::neutral())
                        .is_err()
                        || session.step_with_sim(&mut sim).is_err()
                    {
                        stepped = false;
                        break;
                    }
                }
                checks.push(check("session advances cleanly", stepped));

                if let Ok(inp) = InputFrame::new(1, [5; AXIS_COUNT]) {
                    let mis = matches!(
                        session.receive_remote_input(1, 0, inp),
                        Ok(ReceiveOutcome::Mispredicted {
                            earliest_dirty_tick: 0
                        })
                    );
                    checks.push(check("misprediction triggers rollback", mis));
                    let _ = session.submit_local_input(0, InputFrame::neutral());
                    let rolled = session.step_with_sim(&mut sim);
                    checks.push(check(
                        "bounded rollback resimulates and advances",
                        rolled.is_ok_and(|o| o.resimulated_steps == 3 && o.advanced),
                    ));
                }

                if let Ok(pkt) = session.build_sync_checksum() {
                    let mut wire = [0_u8; SYNC_PACKET_WIRE_BYTES];
                    if encode_sync_checksum(&pkt, &mut wire).is_ok() {
                        checks.push(check(
                            "GRB1 roundtrip verifies",
                            decode_sync_checksum(&wire) == Ok(pkt)
                                && verify_peer_checksum(&pkt.state_sha256, &wire) == Ok(pkt),
                        ));
                        wire[0] ^= 1;
                        checks.push(check(
                            "tampered GRB1 packet rejected",
                            decode_sync_checksum(&wire) == Err(RollbackError::ChecksumMismatch),
                        ));
                    }
                }
            }
        }
        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/game-rollback-net",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
