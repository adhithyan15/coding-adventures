# MYCIN v2: presenter walkthrough

Open index.html locally for the recorded execution viewer. It makes no model or
network calls. This is an actual rerun of exposed synthetic controls, not a
clinical validation or a live diagnostic service.

1. Read the metadata note and show the exact byte spans. Mother's historical
   fever remains separate from the patient's current negative CSF result.
2. Show the bacteremia shorthand, raw and CPU-grounded frames, and actual ADJ.
   The adult research profile/exclusion flags are explicitly supplied.
3. Open the CPU-generated missing-evidence question and its hypothetical
   program hashes. These indicate model sensitivity, not a clinical test order.
4. Supply the typed answer 'absent'. Show the new accepted fact and removal of
   that question, with zero new neural calls. A leading hypothesis may stay the same.
5. Show the baseline and existing dependency-adjusted rulebook on a separate
   correlated-findings control. Extracted bytes stay identical; CAS registry and
   CPU result change. Neither version is established as clinically correct.
6. Show all five cold replay records: zero model calls, no neural runtime.
   The wrapper denies sockets; it does not prove complete OS confinement.

The uncertainty/query supplement shows saved controls from the earlier completed
evaluation, separately labeled. The new showcase made exactly three reader calls.

## Run the actual pipeline again

Keep this extraction private (umask 077). Select an existing local environment
with NumPy 2.2.6; no installer or dependency change is included. From runtime/:

```sh
PYTHONPATH=. OPENBLAS_NUM_THREADS=1 /path/to/local-venv/bin/python ../produce_showcase.py \
  --reader ../reader --clinical-root ../clinical-assets --output ../fresh-run \
  --cli /path/to/adj-lang-cli --verify /path/to/adj-verify
```

Use a new output directory. The producer needs /usr/bin/python3 and the existing
Linux socket-denial wrapper for cold replay. Saved cases pin exact native binary
hashes; other builds create fresh epochs. Native executables are not bundled.

For stdlib-only replay of an existing case, use its original binaries:

```sh
/usr/bin/python3 offline.py /usr/bin/python3 -m mycin_session.app \
  --cli /path/to/adj-lang-cli --verify /path/to/adj-verify \
  replay /absolute/private/showcase/run/typed-followup
```

All raw sources, frames, normalization, ADJ, CPU reports and CAS objects are
retained under run/. Source archive identities are in source-archives.json.
The reader is the unchanged 233,875-parameter v2 checkpoint. Replay verifies the
saved computation and citations, not medical truth. Review clinical premises and
the model's interpretation independently before any patient-care deployment.
