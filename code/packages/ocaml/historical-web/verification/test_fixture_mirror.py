"""Synthetic stale-mirror controls for the portable fixture checker."""

import unittest

from check_fixture_mirror import expected_module, is_current


class FixtureMirrorTests(unittest.TestCase):
    def test_exact_embedded_bytes_match(self):
        source = b'{"schema_version": 1}\n'
        mirror = expected_module(source)
        self.assertTrue(is_current(mirror, source))

    def test_stale_mirror_differs_after_canonical_edit(self):
        old_source = b'{"schema_version": 1}\n'
        edited_source = b'{"schema_version": 2}\n'
        old_mirror = expected_module(old_source)
        self.assertFalse(is_current(old_mirror, edited_source))


if __name__ == "__main__":
    unittest.main()
