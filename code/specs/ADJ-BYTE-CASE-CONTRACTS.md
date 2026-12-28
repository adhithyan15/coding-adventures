# Byte-safe case and cohort contracts

Provide a portable, standard-library-only core for issue23821 and the semantic
negative-group correction in23825. ASCII original/lower/upper/mixed transforms
must preserve every UTF-8 byte offset and all non-ASCII bytes. Reject invalid
UTF-8, empty/overlong input, invalid or overlapping spans and mismatched source
quotes; never silently truncate or invent clinical labels.

A semantic key sorts the seven declared attribute tuples and retains repeated
frames. It deliberately ignores identifiers, rendering and byte coordinates.
An empty-frame negative needs a separately declared semantic identity; an ID or
reference ordinal must never stand in for meaning. A quoted-pair key requires
two distinct canonical predicate/value identities. Hash partitions are derived
from a validated SHA256 key before rendering or model evaluation.

The core has no filesystem, process, environment, network, random or numerical
package dependency. It does not recover clinical truth, check a model's accuracy,
train, publish, or replace any artifact. Source checked labels and context remain
caller obligations. Negative metadata contrast keys are not clinical meanings.

Preserve the running U1 epoch unchanged. This independently tested portable
implementation is not its optimizer, exact training-order identity or promotion
qualification. Bulk corpora/checkpoints stay outside Git. Tests must include all
ASCII case mappings, non-ASCII byte identity, repeated citations, Unicode cut
boundaries, wrong quotes, ambiguous negative identity, multiplicity, invalid
keys, and deterministic split assignment. Target >=95% branch coverage.
