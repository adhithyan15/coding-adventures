//! VER08b runtime capability conformance for `game-replay-checkpoint`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! On Linux, the runner executes representative success and refusal paths inside
//! a manifest-derived minimal sandbox. On non-Linux hosts, it reports `NOT-LIVE`.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use game_replay_checkpoint::{
    decode_replay_into, encode_replay_into, hash_bytes_sha256, verify_desync, CheckpointStore,
    ReplayError, ReplayFrame, ReplayHeader, ReplayLog, AXIS_COUNT,
};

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
        let digest_res = hash_bytes_sha256(b"rcg-init");
        checks.push(check("sha256 pure hashing works", digest_res.is_ok()));

        if let Ok(init_sha) = digest_res {
            let hdr_res = ReplayHeader::new(1, 7, 16_666_667, 2, init_sha);
            checks.push(check("header constructed", hdr_res.is_ok()));
            if let Ok(hdr) = hdr_res {
                if let (Ok(mut src), Ok(mut dst)) = (ReplayLog::new(hdr, 8), ReplayLog::new(hdr, 8))
                {
                    let frame = ReplayFrame::new(0, 1, 0x5, [0; AXIS_COUNT], Some(init_sha));
                    if let Ok(frame) = frame {
                        let pushed = src.push_frame(frame).is_ok();
                        checks.push(check("push_frame succeeds", pushed));
                        let mut wire = [0_u8; 512];
                        if let Ok(n) = encode_replay_into(&src, &mut wire) {
                            let dec_ok = decode_replay_into(&wire[..n], &mut dst).is_ok();
                            checks.push(check("encode/decode roundtrip", dec_ok && dst == src));
                            wire[0] ^= 1;
                            checks.push(check(
                                "tampered wire rejected",
                                matches!(
                                    decode_replay_into(&wire[..n], &mut dst),
                                    Err(ReplayError::ChecksumMismatch)
                                ),
                            ));
                        }
                    }
                }
            }
        }

        if let Ok(mut ckpt) = CheckpointStore::new(2, 64) {
            if let Ok(slot) = ckpt.save_checkpoint(10, b"ckpt-payload") {
                let mut out = [0_u8; 64];
                checks.push(check(
                    "checkpoint save/load verifies sha256",
                    ckpt.load_checkpoint_into(slot, &mut out).is_ok(),
                ));
            }
        }

        checks.push(check(
            "verify_desync catches mismatch",
            matches!(
                verify_desync(&[0; 32], &[1; 32]),
                Err(ReplayError::DesyncDetected)
            ),
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/game-replay-checkpoint",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
