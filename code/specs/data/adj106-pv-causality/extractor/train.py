"""Train the ADJ106 extractor (v2, two label layers) and write checkpoints + the training block
that goes into every record.

    python train.py SEED STEPS CKPT_EVERY OUTPREFIX [--stop-at N]

Writes OUTPREFIX.step{N}.npz for every multiple of CKPT_EVERY, for step REPLAY_STEP (150, the
replay check of README 10.5) and for the last step run, and OUTPREFIX.meta.json.  ``--stop-at N``
runs the same schedule as a STEPS-step run but stops after N steps (the replay run).
CPU only, single thread (see adj106_core's XLA flags).
"""
import json
import sys

import adj106_core as C

REPLAY_STEP = 150

if __name__ == "__main__":
    args = sys.argv[1:]
    stop_at = None
    if "--stop-at" in args:
        i = args.index("--stop-at")
        stop_at = int(args[i + 1])
        del args[i:i + 2]
    seed, steps, every, out = int(args[0]), int(args[1]), int(args[2]), args[3]
    ckpts = sorted(set(range(every, steps + 1, every)) | ({REPLAY_STEP} if steps >= REPLAY_STEP else set()))
    p, meta = C.train(seed, steps, ckpts, out, stop_at=stop_at)
    with open(out + ".meta.json", "w") as fh:
        json.dump(meta, fh, indent=1, sort_keys=True)
    print("weights_sha256", meta["weights_sha256"])
