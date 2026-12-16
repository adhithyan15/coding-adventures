"""Does retraining reproduce the weights bit-for-bit on CPU?

    python repro_check.py compare A.meta.json B.meta.json OUT.json
        two full trainings (same seed/steps/code/data, separate processes, deterministic flags)
        must agree on EVERY checkpoint's weights sha256
    python repro_check.py short SEED STEPS OUT.json
        fresh-process trainings of STEPS steps: twice under the deterministic flags and twice under
        default multi-threaded XLA CPU flags, to show what the flags buy (ADJ103's experiment)
"""
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))


def one(seed, steps, det):
    env = dict(os.environ)
    if det:
        env.pop("XLA_FLAGS", None)
    else:
        env["XLA_FLAGS"] = "--xla_cpu_multi_thread_eigen=true"
        env.pop("OMP_NUM_THREADS", None)
    with tempfile.TemporaryDirectory() as d:
        subprocess.run([sys.executable, os.path.join(HERE, "train.py"), str(seed), str(steps), str(steps), d + "/m"],
                       env=env, check=True, capture_output=True, cwd=HERE)
        return json.load(open(d + "/m.meta.json"))["weights_sha256"]


def main():
    if sys.argv[1] == "compare":
        a, b = (json.load(open(p)) for p in sys.argv[2:4])
        keys = sorted(set(a["checkpoint_weights_sha256"]) | set(b["checkpoint_weights_sha256"]), key=int)
        res = dict(steps=a["steps"], seed=a["init_seed"], code_sha256=(a["code_sha256"], b["code_sha256"]),
                   checkpoints={k: a["checkpoint_weights_sha256"].get(k) == b["checkpoint_weights_sha256"].get(k) for k in keys},
                   final_a=a["weights_sha256"], final_b=b["weights_sha256"],
                   batches_identical=a["training_data_manifest_sha256"] == b["training_data_manifest_sha256"])
        res["bit_identical"] = all(res["checkpoints"].values()) and a["weights_sha256"] == b["weights_sha256"]
    else:
        seed, steps = int(sys.argv[2]), int(sys.argv[3])
        res = dict(seed=seed, steps=steps, deterministic_flags=[one(seed, steps, True) for _ in range(2)],
                   default_flags=[one(seed, steps, False) for _ in range(2)])
        res["bit_identical_det"] = len(set(res["deterministic_flags"])) == 1
        res["bit_identical_default"] = len(set(res["default_flags"])) == 1
        res["det_equals_default"] = res["deterministic_flags"][0] == res["default_flags"][0]
    json.dump(res, open(sys.argv[-1], "w"), indent=1, sort_keys=True)
    print(json.dumps(res, indent=1))


if __name__ == "__main__":
    main()
