"""Train one ADJ104 model and write weights + the training meta block.
  train104.py ARM SEED STEPS OUTPREFIX [BATCH]     ARM in X|G|S1|S2
X = closed-output pointer extractor, G = generic char LM (same structured
output), S1 / S2 = "silent resolve" models trained on policy P1 / P2 answers."""
import json
import sys

import adj104_core as A

if __name__ == "__main__":
    arm, seed, steps, out = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    bs = int(sys.argv[5]) if len(sys.argv) > 5 else 32
    p, meta = A.train(arm, seed, steps, bs)
    A.C.save_weights(p, out + ".npz")
    json.dump(meta, open(out + ".meta.json", "w"), indent=1)
    print("weights_sha256", meta["weights_sha256"], "params", meta["param_count"])
