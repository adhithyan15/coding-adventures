"""A tiny stateful backend makes restart position and RNG consumption observable."""

import unittest
from dataclasses import replace

from medical_training_loop import Candidate, Plan, Policy, State, run

IDENTITY = {n: str(i) * 64 for i, n in enumerate(("source", "data", "parent", "runtime"))}
PLAN = Plan(((2, 0), (1, -1), (2, 1), (0, 2), (1, 0)), 3)
POLICY = Policy(2, (0.0, 0.5), ("positive", "negative"))


class MemoryJournal:
    def __init__(self):
        self.saved = []
        self.reads = 0

    def latest(self):
        self.reads += 1
        return self.saved[-1] if self.saved else None

    def commit(self, checkpoint):
        self.saved.append(checkpoint)


class NumericSession:
    """Model, Adam-like accumulator and RNG counter are independently stateful."""

    def __init__(self, fail=None, eligible=True):
        self.calls = []
        self.fail = fail
        self.eligible = eligible
        self.n = 0
        self.model = 7
        self.optimizer = 0
        self.rng = 19
        self.batches = []

    def start(self):
        self.calls.append("start")

    def restore(self, state, step):
        self.calls.append(("restore", step))
        self.model, self.optimizer, self.rng = map(int, (state.model, state.optimizer, state.rng))
        self.n = step

    def update(self, indices):
        self.n += 1
        self.calls.append(("update", self.n))
        if self.n == self.fail:
            raise RuntimeError("simulated interruption")
        self.batches.append(indices)
        self.rng = (self.rng * 17 + 13) % 65521
        self.optimizer = self.optimizer * 2 + sum(indices) + self.rng
        self.model -= self.optimizer
        return 0.25

    def capture(self):
        return State(*(str(v).encode() for v in (self.model, self.optimizer, self.rng)))

    def development(self, thresholds):
        self.calls.append(("dev", self.n))
        return tuple(
            Candidate(t, (0.8,), (("positive", self.eligible), ("negative", True)))
            for t in thresholds
        )


class LoopTests(unittest.TestCase):
    def test_real_loop_partial_batch_ties_and_complete_coverage(self):
        backend, journal = NumericSession(), MemoryJournal()
        result = run(PLAN, IDENTITY, POLICY, backend, journal)
        self.assertEqual(PLAN.coverage_step, 2)
        self.assertEqual(result.status, "selected_development")
        self.assertEqual((result.step, result.draws), (5, 9))
        self.assertEqual((result.best.step, result.best.threshold), (2, 0.0))
        self.assertEqual(backend.batches, [(2, 0), (1,), (2, 1), (0, 2), (1, 0)])
        self.assertEqual([c.step for c in journal.saved], [2, 4, 5])
        self.assertEqual(
            [c[1] for c in backend.calls if isinstance(c, tuple) and c[0] == "dev"], [2, 4, 5]
        )

    def test_crash_resume_preserves_model_optimizer_rng_and_best(self):
        uninterrupted, full = NumericSession(), MemoryJournal()
        run(PLAN, IDENTITY, POLICY, uninterrupted, full)
        interrupted, journal = NumericSession(fail=3), MemoryJournal()
        with self.assertRaisesRegex(RuntimeError, "interruption"):
            run(PLAN, IDENTITY, POLICY, interrupted, journal)
        self.assertEqual(journal.saved[-1].step, 2)
        resumed = NumericSession()
        result = run(PLAN, IDENTITY, POLICY, resumed, journal)
        self.assertEqual(resumed.calls[0], ("restore", 2))
        self.assertEqual(resumed.capture(), uninterrupted.capture())
        self.assertEqual(result.best.step, 2)
        self.assertEqual(journal.saved[-1], full.saved[-1])
        already = NumericSession()
        self.assertEqual(run(PLAN, IDENTITY, POLICY, already, journal), result)
        self.assertEqual(already.calls, [])

    def test_rejects_without_test_and_delays_development_until_coverage(self):
        plan = Plan(((0,), (1,), (2,)), 3)
        b, journal = NumericSession(eligible=False), MemoryJournal()
        result = run(plan, IDENTITY, Policy(1, (0.0,), ("positive", "negative")), b, journal)
        self.assertEqual(result.status, "rejected_no_eligible_development")
        self.assertIsNone(result.best)
        self.assertEqual(journal.saved[0].observations, ())
        self.assertEqual(
            [x for x in b.calls if isinstance(x, tuple) and x[0] == "dev"], [("dev", 3)]
        )

    def test_corrupt_resume_fails_before_start_or_restore(self):
        b, journal = NumericSession(), MemoryJournal()
        run(PLAN, IDENTITY, POLICY, b, journal)
        cp = journal.saved[-1]
        corrupt = [
            None,
            "checkpoint",
            replace(cp, binding="a" * 64),
            replace(cp, step=True),
            replace(cp, step=6),
            replace(cp, step=3),
            replace(cp, state=State(b"changed", cp.state.optimizer, cp.state.rng)),
            replace(cp, state_hash="bad"),
            replace(cp, observations=()),
            replace(cp, observations=cp.observations[::-1]),
        ]
        for bad in corrupt[1:]:
            with self.subTest(bad=bad):
                j, target = MemoryJournal(), NumericSession()
                j.saved = [bad]
                with self.assertRaises(ValueError):
                    run(PLAN, IDENTITY, POLICY, target, j)
                self.assertEqual(target.calls, [])
        changed = dict(IDENTITY, data="f" * 64)
        with self.assertRaises(ValueError):
            run(PLAN, changed, POLICY, NumericSession(), journal)

    def test_bad_development_and_nonfinite_loss_are_not_committed(self):
        class BadDevelopment(NumericSession):
            def development(self, thresholds):
                return self.answer

        bad = [
            (),
            [],
            (Candidate(0.0, (0.8,), (("positive", True),)),),
            (Candidate(0.0, (0.8,), (("positive", True), ("negative", True))),) * 2,
            (
                Candidate(0.0, (float("nan"),), (("positive", True), ("negative", True))),
                Candidate(0.5, (0.8,), (("positive", True), ("negative", True))),
            ),
            (
                Candidate(0.0, (0.8,), (("positive", 1), ("negative", True))),
                Candidate(0.5, (0.8,), (("positive", True), ("negative", True))),
            ),
        ]
        for answer in bad:
            b, j = BadDevelopment(), MemoryJournal()
            b.answer = answer
            with self.assertRaises(ValueError):
                run(PLAN, IDENTITY, POLICY, b, j)
            self.assertEqual(j.saved, [])

        class InvalidLoss(NumericSession):
            def update(self, indices):
                return self.bad_loss

        for value in (float("nan"), float("inf"), True, "0.5"):
            b, j = InvalidLoss(), MemoryJournal()
            b.bad_loss = value
            with self.assertRaises(ValueError):
                run(PLAN, IDENTITY, POLICY, b, j)
            self.assertEqual(j.saved, [])

    def test_constructor_boundaries_and_changed_plan(self):
        for batches, count in [
            ((), 1),
            (((-1,),), 1),
            (((0, -1, 1),), 2),
            (((0, 3),), 2),
            (((True,),), 1),
            (((0,),), 2),
            ([[0]], 1),
            (((0,),), True),
            (((0,),), 0),
        ]:
            with self.assertRaises(ValueError):
                Plan(batches, count)
        for every, thresholds, gates in [
            (0, (0.0,), ("positive",)),
            (True, (0.0,), ("positive",)),
            (1, (), ("positive",)),
            (1, (True,), ("positive",)),
            (1, (0.0, 0.0), ("positive",)),
            (1, (2.0,), ("positive",)),
            (1, (0.0,), ()),
            (1, (0.0,), ("a", "a")),
        ]:
            with self.assertRaises(ValueError):
                Policy(every, thresholds, gates)
        for model, opt, rng in [(b"", b"1", b"2"), ("1", b"2", b"3")]:
            with self.assertRaises(ValueError):
                State(model, opt, rng)
        for identity in ({}, dict(IDENTITY, source="bad"), dict(IDENTITY, unexpected="a" * 64)):
            b = NumericSession()
            with self.assertRaises(ValueError):
                run(PLAN, identity, POLICY, b, MemoryJournal())
            self.assertEqual(b.calls, [])
        _, journal = NumericSession(), MemoryJournal()
        run(PLAN, IDENTITY, POLICY, NumericSession(), journal)
        with self.assertRaises(ValueError):
            run(
                Plan(((0, 2), (1, -1), (2, 1), (0, 2), (1, 0)), 3),
                IDENTITY,
                POLICY,
                NumericSession(),
                journal,
            )


if __name__ == "__main__":
    unittest.main()


class IntegrationBoundaryTests(unittest.TestCase):
    def test_journal_failure_propagates_and_never_claims_completion(self):
        class DiskFull(MemoryJournal):
            def commit(self, checkpoint):
                raise OSError("disk full")

        b = NumericSession()
        with self.assertRaisesRegex(OSError, "disk full"):
            run(PLAN, IDENTITY, POLICY, b, DiskFull())
        self.assertEqual(b.n, 2)

    def test_rank_dimensions_and_metadata_tampering_are_rejected(self):
        class ChangedRank(NumericSession):
            def development(self, thresholds):
                return tuple(
                    Candidate(
                        t,
                        (0.8,) * (1 if self.n == 2 else 2),
                        (("positive", True), ("negative", True)),
                    )
                    for t in thresholds
                )

        with self.assertRaisesRegex(ValueError, "dimensions"):
            run(PLAN, IDENTITY, POLICY, ChangedRank(), MemoryJournal())
        j = MemoryJournal()
        run(PLAN, IDENTITY, POLICY, NumericSession(), j)
        old = j.saved[-1]
        obs = old.observations
        changed = replace(
            obs[0], candidates=tuple(replace(c, score=(0.99,)) for c in obs[0].candidates)
        )
        j.saved[-1] = replace(old, observations=(changed,) + obs[1:])
        target = NumericSession()
        with self.assertRaisesRegex(ValueError, "metadata"):
            run(PLAN, IDENTITY, POLICY, target, j)
        self.assertEqual(target.calls, [])

    def test_invalid_capture_and_differing_threshold_dimensions(self):
        class InvalidCapture(NumericSession):
            def capture(self):
                return b"no optimizer"

        with self.assertRaisesRegex(ValueError, "capture"):
            run(PLAN, IDENTITY, POLICY, InvalidCapture(), MemoryJournal())

        class InvalidDimension(NumericSession):
            def development(self, thresholds):
                return tuple(
                    Candidate(t, (0.8,) * (i + 1), (("positive", True), ("negative", True)))
                    for i, t in enumerate(thresholds)
                )

        with self.assertRaisesRegex(ValueError, "incomparable"):
            run(PLAN, IDENTITY, POLICY, InvalidDimension(), MemoryJournal())
        with self.assertRaises(ValueError):
            run(None, IDENTITY, POLICY, NumericSession(), MemoryJournal())
        with self.assertRaisesRegex(ValueError, "budget"):
            run(
                Plan(((0,),) * 1001, 1),
                IDENTITY,
                Policy(1, (0.0,), ("positive",)),
                NumericSession(),
                MemoryJournal(),
            )
        with self.assertRaisesRegex(ValueError, "batch"):
            Plan(((),), 1)

        class HugeLoss(NumericSession):
            def update(self, indices):
                return 10**1000

        with self.assertRaises(ValueError):
            run(PLAN, IDENTITY, POLICY, HugeLoss(), MemoryJournal())
