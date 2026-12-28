import unittest
from hashlib import sha256

from _base import BASE

from medical_responsive_html import RESULT_SHA, overlay_receipt, responsive_html


class OverlayTests(unittest.TestCase):
    def test_exact_real_source_and_behavior_preserved(self):
        result = responsive_html(BASE)
        self.assertEqual(sha256(result).hexdigest(), RESULT_SHA)
        for start, end in ((b"<script>", b"</script>"), (b"<textarea", b"</textarea>")):
            self.assertEqual(
                result.split(start, 1)[1].split(end, 1)[0],
                BASE.split(start, 1)[1].split(end, 1)[0],
            )
        self.assertIn(b'aria-describedby="budget-help"', result)
        self.assertIn(b'tabindex="0" role="region"', result)
        self.assertIn(b'aria-describedby="raw-help"', result)
        self.assertIn(b"use arrow keys", result)
        self.assertIn(b"One slot demonstrates paging and eviction", result)
        self.assertNotIn(b"fixed engineering counters", result)
        self.assertNotIn(b"ENGINEERING FIXTURE", result)
        self.assertNotIn(b"overflow:hidden", result)
        self.assertIn(b".metric{grid-template-columns:1fr}", result)

    def test_corrupt_unknown_and_double_overlay_refused(self):
        for raw in (
            BASE + b"x",
            b"",
            BASE.replace(b"Pool of Experts", b"Unknown"),
            responsive_html(BASE),
            BASE.decode(),
        ):
            with self.assertRaises(ValueError):
                responsive_html(raw)

    def test_independent_output_receipt_refuses_content_and_unknown_patch(self):
        good = responsive_html(BASE)
        self.assertFalse(overlay_receipt(BASE, good)["model_selection"])
        for base, result in (
            (b"unknown", good),
            (BASE, "str"),
            (BASE, b"x" * 16385),
            (BASE, b"<html>"),
            (BASE, good.replace(b"const $=", b"const X=")),
            (BASE, good.replace(b"Patient has fever.", b"Patient has chills")),
            (BASE, good + b" "),
        ):
            with self.assertRaises(ValueError):
                overlay_receipt(base, result)


if __name__ == "__main__":
    unittest.main()
