"""Does retraining from the record's training block reproduce the weights
bit-for-bit on CPU?  Runs train.py in fresh processes (same seed/steps) under
(A) the deterministic flags used throughout and (B) default XLA flags, and
compares weights SHA-256.

    python repro_check.py KIND SEED STEPS OUT.json [COMPARE_META.json]
COMPARE_META: an existing meta.json whose weights_sha256 the first
deterministic-flags run must match (full-length retrain test)."""
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
PY = sys.executable


def one(kind, seed, steps, flags):
    with tempfile.TemporaryDirectory() as d:
        return _run(kind, seed, steps, flags, d)


def _run(kind, seed, steps, flags, d):
    env = dict(os.environ)
    if flags is None:
        env["XLA_FLAGS"] = "--xla_cpu_multi_thread_eigen=true"   # default multi-threaded XLA CPU
        env.pop("OMP_NUM_THREADS", None)
    else:
        env.pop("XLA_FLAGS", None)
    subprocess.run([PY, os.path.join(HERE, "train.py"), kind, str(seed),
                    str(steps), d + "/m"], env=env, check=True,
                   capture_output=True, cwd=HERE)
    return json.load(open(d + "/m.meta.json"))["weights_sha256"]


def main():
    kind, seed, steps, outp = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
    res = dict(kind=kind, seed=seed, steps=steps)
    res["deterministic_flags"] = [one(kind, seed, steps, "det")
                                  for _ in range(1 if len(sys.argv) > 5 else 2)]
    res["bit_identical_det"] = len(set(res["deterministic_flags"])) == 1
    if len(sys.argv) > 5:
        ref = json.load(open(sys.argv[5]))["weights_sha256"]
        res["matches_recorded_weights"] = res["deterministic_flags"][0] == ref
    else:
        res["default_flags"] = [one(kind, seed, steps, None) for _ in range(2)]
        res["bit_identical_default"] = len(set(res["default_flags"])) == 1
        res["det_equals_default"] = res["default_flags"][0] == res["deterministic_flags"][0]
    json.dump(res, open(outp, "w"), indent=1)
    print(json.dumps(res, indent=1))


if __name__ == "__main__":
    main()
