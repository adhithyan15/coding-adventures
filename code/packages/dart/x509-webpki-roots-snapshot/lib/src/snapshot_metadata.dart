// SPDX-License-Identifier: Apache-2.0
//
// Exact bytes of snapshot.json (601 bytes, trailing newline
// included, as with the reference `include_str!`).

/// The repository-pinned snapshot metadata (`snapshot.json`, exact bytes).
const String snapshotMetadataJson = '{\n'
    '  "format": "webpki-roots-canonical-v1",\n'
    '  "upstream_repository": "https://github.com/rustls/webpki-roots",\n'
    '  "upstream_release": "1.0.9",\n'
    '  "upstream_tag": "v/1.0.9",\n'
    '  "upstream_commit": "0a553dbc8b3f18ea05c4f881cffa3f2d005d0d30",\n'
    '  "crates_io_archive_sha256": "7dcd9d09a39985f5344844e66b0c530a33843579125f23e21e9f0f220850f22a",\n'
    '  "root_count": 121,\n'
    '  "root_set_sha256": "0aa729fbb339061e8aad2e49fefd83674cd6b2e45eeb586c0d456cf33b70dc01",\n'
    '  "reviewed_at": "2026-10-18",\n'
    '  "maximum_review_interval_days": 90,\n'
    '  "security_removal_review_days": 14,\n'
    '  "includes_os_enterprise_or_local_roots": false\n'
    '}\n';
