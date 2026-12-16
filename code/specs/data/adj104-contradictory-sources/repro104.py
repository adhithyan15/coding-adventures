"""Does retraining from the record's training block reproduce the weights
bit-for-bit on CPU, and does replay reproduce outputs bit-for-bit across
processes?  (ADJ103's repro_check, for the ADJ104 arms.)

    python repro104.py train ARM SEED STEPS OUT.json [COMPARE_META.json]
        fresh processes under the deterministic XLA flags (and, without
        COMPARE_META, under default multi-threaded flags) -> weights SHA-256
    python repro104.py replay WEIGHTS_DIR OUT.json
        two fresh processes decode the same 300 queries (X: logits hashes of
        every extraction; G: output text; S1: output text + logits hash);
        the digests must be identical
"""
import hashlib
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
PY = sys.executable


def train_once(arm, seed, steps, flags, bs=64):
    with tempfile.TemporaryDirectory() as d:
        env = dict(os.environ)
        if flags is None:
            env["XLA_FLAGS"] = "--xla_cpu_multi_thread_eigen=true"
            env.pop("OMP_NUM_THREADS", None)
        else:
            env.pop("XLA_FLAGS", None)
        subprocess.run([PY, os.path.join(HERE, "train104.py"), arm, str(seed), str(steps),
                        d + "/m", str(bs)], env=env, check=True, capture_output=True, cwd=HERE)
        return json.load(open(d + "/m.meta.json"))["weights_sha256"]


def replay_digest(wdir):
    import adj104_core as A
    import evaluate104 as E
    import pipeline104 as P
    items = E.make_eval(scale=0.2)[:300]
    pX, mX = E.load_arm(wdir, "X")
    pG, _ = E.load_arm(wdir, "G")
    pS, mS = E.load_arm(wdir, "S1")
    recs, _ = P.run_X(pX, mX, items, "P1_reliability", with_hash=True)
    h = hashlib.sha256()
    for r in recs:
        h.update(r["record_sha256"].encode())
    dx = h.hexdigest()
    gc = {}
    E.run_G(pG, items, gc)
    dg = hashlib.sha256("".join(gc[k]["text"] for k in sorted(gc)).encode()).hexdigest()
    sr, _ = P.run_S(pS, mS, items, "P1_reliability", with_hash=True)
    ds = hashlib.sha256("".join(r["record_sha256"] for r in sr).encode()).hexdigest()
    del A
    return dict(X_records=dx, G_texts=dg, S1_records=ds, n_queries=len(items))


def main():
    mode = sys.argv[1]
    if mode == "replay-child":
        print(json.dumps(replay_digest(sys.argv[2])))
        return
    if mode == "replay":
        outs = [json.loads(subprocess.run([PY, __file__, "replay-child", sys.argv[2]],
                                          capture_output=True, text=True, check=True,
                                          cwd=HERE).stdout.strip().splitlines()[-1])
                for _ in range(2)]
        res = dict(runs=outs, bit_identical=outs[0] == outs[1])
        json.dump(res, open(sys.argv[3], "w"), indent=1)
        print(json.dumps(res, indent=1))
        return
    arm, seed, steps, outp = sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5]
    res = dict(arm=arm, seed=seed, steps=steps)
    cmp_ = len(sys.argv) > 6
    bs = json.load(open(sys.argv[6]))["batch_size"] if cmp_ else 64
    res["deterministic_flags"] = [train_once(arm, seed, steps, "det", bs)
                                  for _ in range(1 if cmp_ else 2)]
    res["bit_identical_det"] = len(set(res["deterministic_flags"])) == 1
    if cmp_:
        ref = json.load(open(sys.argv[6]))["weights_sha256"]
        res["matches_recorded_weights"] = res["deterministic_flags"][0] == ref
    else:
        res["default_flags"] = [train_once(arm, seed, steps, None, bs) for _ in range(2)]
        res["bit_identical_default"] = len(set(res["default_flags"])) == 1
        res["det_equals_default"] = res["default_flags"][0] == res["deterministic_flags"][0]
    json.dump(res, open(outp, "w"), indent=1)
    print(json.dumps(res, indent=1))


if __name__ == "__main__":
    main()
