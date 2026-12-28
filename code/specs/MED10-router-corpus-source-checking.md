# MED10: independent finished-source router corpus checking

For #23885, recover complete two-expert reference labels from a bounded, explicitly
controlled source grammar. The caller supplies a closed alias catalog and source
bytes; no path, SDK, environment, process, clock, ambient random source, dataset or
model is acquired. This is a pure parser/semantic contract, not a clinical oracle.

Catalog entries bind expert, predicate, value and exact aliases. Reject duplicate
concept identities, ambiguous casefold aliases, unbounded names/populations and
unsupported registry/predicate combinations. Use the fixed ordered registry
(`mycin`, `medication_allergy`); aliases are shared lexicon, not new clinical concepts.

Parse only declared subject/time/state assertion forms in three separately named
surface families, or an explicit nonasserted-metadata form. Recover attributes and
original UTF-8 byte intervals from FINISHED source; reject unparsed/ambiguous text,
unknown aliases, contradictory structural metadata or invalid/oversized source.
Query/denial/uncertainty remain positives requiring expert interpretation. Metadata
quoted concepts are negative under this controlled source contract and have their
own canonical unordered concept-pair identity; absence of annotations elsewhere
must never establish a negative expert label.

The recovered result carries exact source bytes, facts, a complete-registry claim,
canonical seven-attribute positive meaning or quoted-pair negative meaning, family
and text/clause fingerprints. Explicit annotations are compared with recovered
source; the checker must not call the generator or model to recover gold. Meaning
identity ignores wording, ordinals and arbitrary record IDs, and sorted tuples retain
multiplicity. All variants of a meaning belong to one deterministic hash partition.

The application must separately prove every payload, positive/negative/mixed/metadata
quota, source-byte quote, registry identity, text/clause/meaning isolation and historical
TRAIN/heldout source identity. Existing source rows remain immutable. Reading old
answers for exclusion does not permit new TRAIN gold or rebranding old tests fresh.
Earlier raw/pipeline metric limitations, finite vocabulary and unreviewed synthetic
labels remain explicit. Parsing and corpus qualification do not train/promote a model,
validate medicine or grant storage authority; object-store/stream consumers supply bytes.
