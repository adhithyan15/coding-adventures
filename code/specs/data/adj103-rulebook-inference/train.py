"""Train one ADJ103 model and write weights + training meta (the "training
block" that goes into every record).  Usage:
  train.py KIND SEED STEPS OUTPREFIX [BATCH]   KIND in cls|ptr|lm|eptr|ptr2
Writes OUTPREFIX.npz and OUTPREFIX.meta.json."""
import json
import sys

import adj103_core as C

if __name__ == "__main__":
    kind, seed, steps, out = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    bs = int(sys.argv[5]) if len(sys.argv) > 5 else 32
    p, meta = C.train(kind, seed, steps, bs)
    C.save_weights(p, out + ".npz")
    json.dump(meta, open(out + ".meta.json", "w"), indent=1)
    print("weights_sha256", meta["weights_sha256"])
