"""Unit tests for phase 2d (README 13): the warm-start trainer's configuration, the C3 ``O`` mask, the replay check,
and the pre-registered selection / stop rule.  No data files are read and no model is trained.

    python -m unittest test_silver2
"""

import copy
import os
import tempfile
import unittest

import adj106_core as C
import jax
import numpy as np
import select_2d as S
import train_silver2 as T2


class Configs(unittest.TestCase):
    """README 13.2: the three configurations are fixed in code exactly as pre-registered."""

    def test_pre_registered_values(self):
        self.assertEqual(T2.PEAK_LR, 2e-4)
        self.assertEqual((T2.STEPS, T2.CKPT_EVERY, T2.REPLAY_STEP), (1500, 250, 150))
        self.assertEqual(T2.CONFIGS["C1"]["mix"], dict(template=12, phee=10, real_naranjo=4, real_silver=6))
        self.assertEqual(T2.CONFIGS["C2"]["mix"], dict(template=12, phee=10, real_naranjo=8, real_silver=2))
        self.assertEqual(T2.CONFIGS["C3"]["mix"], T2.CONFIGS["C2"]["mix"])
        self.assertEqual([T2.CONFIGS[c]["mask_silver_o"] for c in ("C1", "C2", "C3")], [False, False, True])
        for c in T2.CONFIGS.values():
            self.assertEqual(sum(c["mix"].values()), C.HP["bs"])

    def test_c1_mix_is_phase_2c_mix(self):
        import train_silver as TS
        self.assertEqual(T2.CONFIGS["C1"]["mix"], TS.HP["mix"])

    def test_both_silver_windows_of_c2_c3_are_positive(self):
        # README 13.2: round(2 x 0.75) = 2, so the C3 mask never leaves a silver window with no loss at all
        self.assertEqual(int(round(2 * T2.hparams(T2.run_config("C3"))["silver_pos_frac"])), 2)

    def test_run_config_records_overrides(self):
        cfg = T2.run_config("C2")
        self.assertTrue(cfg["pre_registered"])
        self.assertEqual(cfg["overrides"], [])
        cfg = T2.run_config("C2", lr=1e-4, steps=300)
        self.assertFalse(cfg["pre_registered"])
        self.assertEqual(cfg["overrides"], ["lr", "steps"])
        self.assertEqual((cfg["peak_lr"], cfg["steps"]), (1e-4, 300))
        with self.assertRaises(ValueError):
            T2.run_config("C4")

    def test_hparams_change_only_mix_and_lr(self):
        import train_silver as TS
        hp = T2.hparams(T2.run_config("C2"))
        self.assertEqual(hp["lr"], 2e-4)
        self.assertEqual(hp["mix"]["real_silver"], 2)
        for k in ("wd", "warmup", "final_frac", "clip", "bs", "real_pos_frac", "silver_pos_frac"):
            self.assertEqual(hp[k], TS.HP[k])

    def test_parse_mix(self):
        self.assertEqual(T2.parse_mix("t=12,p=10,r=8,s=2"), T2.MIX_LOW)
        self.assertEqual(list(T2.parse_mix("s=2,r=8,p=10,t=12")), list(T2.MIX_2C))   # sampler order kept
        for bad in ("t=12,p=10,r=8", "t=12,p=10,r=8,s=3", "t=12,t=10,r=8,s=2", "t=12,p=10,r=8,x=2", "t=40,p=-8,r=0,s=0"):
            with self.assertRaises(ValueError):
                T2.parse_mix(bad)


class Mask(unittest.TestCase):
    """README 13.2, C3: only layer-A ``O`` becomes ignore; the loss then ignores those bytes."""

    def windows(self):
        y = np.full((2, C.NLAYER, C.W), -2, np.int16)
        y[:, :, :100] = C.O_LABEL
        y[0, 0, 10] = C.b_label(0)
        y[0, 0, 11:30] = C.i_label(0)
        y[0, 0, 40:50] = -1
        x = np.zeros((2, C.W), np.int32)
        return dict(x=x, y=y, has_fact=np.array([True, False]), dropped=0, lost=0, tier=C.TIER_ID["real_naranjo"])

    def test_only_layer_a_o_changes(self):
        w = self.windows()
        m = T2.mask_silver_o(w)
        a0, a1 = w["y"][:, 0], m["y"][:, 0]
        self.assertTrue((a1[a0 == C.O_LABEL] == -1).all())
        self.assertTrue((a1[a0 != C.O_LABEL] == a0[a0 != C.O_LABEL]).all())    # B/I, -1, padding kept
        self.assertTrue((m["y"][:, 1] == w["y"][:, 1]).all())                  # layer B untouched
        self.assertEqual(m["masked_o_bytes"], int((a0 == C.O_LABEL).sum()))
        self.assertTrue((m["has_fact"] == w["has_fact"]).all())
        self.assertEqual(int((w["y"][:, 0] == -1).sum()), 10)                   # the input is not modified

    def test_masked_window_loss_is_the_quoted_bytes_only(self):
        # After the mask, C.loss_fn on a silver window is the plain mean cross entropy over its B/I bytes (10..29):
        # every O byte has weight 0, and layer B is unannotated for the silver pool's tier.
        p = C.init(jax.random.PRNGKey(0))
        w = T2.mask_silver_o(self.windows())
        tier = np.array([C.TIER_ID["real_naranjo"]], np.int32)
        b = dict(x=w["x"][:1], y=w["y"][:1].astype(np.int32), tier=tier)
        lg = np.asarray(C.forward(p, b["x"])[0][0], np.float64)               # layer A logits, (W, NLAB_A)
        y = b["y"][0, 0]
        idx = np.flatnonzero(y > 0)
        self.assertEqual(list(idx), list(range(10, 30)))
        lse = np.log(np.exp(lg[idx] - lg[idx].max(-1, keepdims=True)).sum(-1)) + lg[idx].max(-1)
        expect = float((lse - lg[idx, y[idx]]).mean())
        self.assertAlmostEqual(float(C.loss_fn(p, b)), expect, places=4)
        b3 = dict(b, y=self.windows()["y"][:1].astype(np.int32))              # unmasked: the O bytes count too
        self.assertNotAlmostEqual(float(C.loss_fn(p, b3)), expect, places=4)


class Init(unittest.TestCase):
    def test_pinned_v2_hashes(self):
        p, f, w = T2.load_init(T2.V2_INIT, T2.V2_INIT_FILE_SHA256, T2.V2_INIT_WEIGHTS_SHA256)
        self.assertEqual((f, w), (T2.V2_INIT_FILE_SHA256, T2.V2_INIT_WEIGHTS_SHA256))

    def test_refuses_other_weights(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "x.npz")
            C.save_weights(C.init(jax.random.PRNGKey(1)), path)
            with self.assertRaises(SystemExit):
                T2.load_init(path, T2.V2_INIT_FILE_SHA256, None)
            with self.assertRaises(SystemExit):
                T2.load_init(path, None, T2.V2_INIT_WEIGHTS_SHA256)
            T2.load_init(path, None, None)          # an unpinned --init is loaded (and its hashes recorded)


class Replay(unittest.TestCase):
    def meta(self):
        return dict(config=dict(name="C2"), init_seed=0, steps=1500, steps_run=1500, init=dict(file_sha256="a"),
                    training_data_files_sha256=dict(t="b"), hparams=dict(lr=2e-4), code_sha256="c",
                    code_sha256_at_end="c", trainers_sha256=dict(x="d"), trainers_sha256_at_end=dict(x="d"),
                    checkpoint_weights_sha256={"150": "w150", "1500": "w"}, weights_sha256="w",
                    checkpoint_batches_sha256={"150": "m150", "1500": "m"})

    def replay(self):
        r = self.meta()
        r.update(steps_run=150, weights_sha256="w150", checkpoint_weights_sha256={"150": "w150"},
                 checkpoint_batches_sha256={"150": "m150"})
        return r

    def test_identical(self):
        self.assertTrue(T2.replay_check(self.meta(), self.replay())["bit_identical"])

    def test_any_difference_fails(self):
        for mutate in (lambda r: r.update(weights_sha256="zz"),
                       lambda r: r["checkpoint_batches_sha256"].update({"150": "zz"}),
                       lambda r: r.update(config=dict(name="C3")),
                       lambda r: r.update(init=dict(file_sha256="zz")),
                       lambda r: r.update(code_sha256_at_end="zz"),
                       lambda r: r.update(trainers_sha256_at_end=dict(x="zz")),
                       lambda r: r.update(hparams=dict(lr=1e-3))):
            r = self.replay()
            mutate(r)
            self.assertFalse(T2.replay_check(self.meta(), r)["bit_identical"])


def row(step, template=0.90, real=0.77, phee=0.52, silver=0.0):
    return dict(step=step, thresholds=dict(item=0.9, other=0.5), weights_sha256=f"w{step}",
                val_item_f1_template=template, val_item_f1_real=real, val_other_f1_phee=phee, val_item_f1_silver=silver)


V2 = [dict(row(4000, *[S.V2_REFERENCE[k] for k in ("template", "real", "phee", "silver")]))]


class Selection(unittest.TestCase):
    """README 13.3 / 13.4 on hand-made validation rows."""

    def test_reference_must_reproduce(self):
        bad = copy.deepcopy(V2)
        bad[0]["val_item_f1_real"] = 0.77
        with self.assertRaises(ValueError):
            S.decide(bad, {"C1": [row(250)]})

    def test_guard_rail_boundaries(self):
        ref = S.V2_REFERENCE
        at = dict(template=ref["template"] - 0.02, real=ref["real"] - 0.02, phee=ref["phee"] - 0.03, silver=0.0)
        self.assertTrue(all(S.guard_rails(at).values()))
        for k in ("template", "real", "phee"):
            below = dict(at, **{k: at[k] - 1e-9})
            self.assertFalse(S.guard_rails(below)[k])

    def test_negative_when_gain_too_small(self):
        res = S.decide(V2, {"C1": [row(250, silver=0.049)], "C2": [row(250, silver=0.03)]})
        self.assertEqual(res["verdict"], "negative")
        self.assertIsNone(res["selected"])
        self.assertEqual(res["replay_config"], "C1")

    def test_a_high_silver_checkpoint_that_breaks_a_guard_rail_does_not_count(self):
        res = S.decide(V2, {"C1": [row(250, silver=0.02), row(500, silver=0.30, real=0.70)]})
        self.assertEqual(res["configs"]["C1"]["candidate_step"], 250)
        self.assertEqual(res["verdict"], "negative")

    def test_positive_picks_highest_silver_then_mean_then_config(self):
        res = S.decide(V2, {"C1": [row(250, silver=0.06), row(500, silver=0.08)],
                            "C2": [row(250, silver=0.08, template=0.91)],
                            "C3": [row(250, silver=0.08, template=0.91)]})
        self.assertEqual(res["verdict"], "positive")
        self.assertEqual(res["configs"]["C1"]["candidate_step"], 500)
        self.assertEqual(res["selected"]["config"], "C2")        # same silver as C1, higher mean; C2 before C3
        self.assertEqual(res["replay_config"], "C2")

    def test_exactly_the_margin_passes(self):
        res = S.decide(V2, {"C3": [row(1500, silver=0.05)]})
        self.assertTrue(res["configs"]["C3"]["passes"])
        self.assertEqual(res["selected"]["step"], 1500)

    def test_no_guard_rail_met_anywhere(self):
        res = S.decide(V2, {"C2": [row(250, phee=0.40, silver=0.5)], "C3": [row(250, real=0.5, silver=0.5)]})
        self.assertEqual(res["verdict"], "negative")
        self.assertEqual(res["replay_config"], "C1")
        self.assertIsNone(res["configs"]["C2"]["candidate"])

    def test_tie_on_silver_and_mean_takes_earlier_step(self):
        res = S.decide(V2, {"C1": [row(500, silver=0.1), row(250, silver=0.1)]})
        self.assertEqual(res["configs"]["C1"]["candidate_step"], 250)


if __name__ == "__main__":
    unittest.main()
