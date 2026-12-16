"""Train the ADJ106 extractor and write checkpoints + the training block that goes into
every record.

    python train.py SEED STEPS CKPT_EVERY OUTPREFIX

Writes OUTPREFIX.step{N}.npz for every multiple of CKPT_EVERY (and the last step) and
OUTPREFIX.meta.json.  CPU only, single thread (see adj106_core's XLA flags).
"""
import json
import sys

import adj106_core as C

if __name__ == "__main__":
    seed, steps, every, out = int(sys.argv[1]), int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    p, meta = C.train(seed, steps, list(range(every, steps + 1, every)), out)
    with open(out + ".meta.json", "w") as fh:
        json.dump(meta, fh, indent=1, sort_keys=True)
    print("weights_sha256", meta["weights_sha256"])
