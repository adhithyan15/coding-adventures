# Lamport, *The Part-Time Parliament* (1989; journal version 1998)

## Editions and scope

This experiment follows the 1989 DEC Systems Research Center Research Report
49, dated 1 September 1989, *The Part-Time Parliament*. It distinguishes that
report from Lamport's first journal submission in 1990, the May 1998 *ACM
Transactions on Computer Systems* article (16(2), pp. 133–169; DOI
10.1145/279227.279229), and the author's corrected copy dated 29 August 2000.
The 1989 report's §3.1, internal pp. 18–19, describes coalescing phase 1 across
decree numbers. The corrected author's copy's §§2.1, 2.3–2.4 and 3.1 provide
the parliament, ballot, promise and shared-phase context. The 2001 *Paxos Made
Simple* is recorded only as a later corroborating account. Edition identities
and locators are in [the citation record](../../specs/data/papers/citations/1989-09-lamport-part-time-parliament.json).

The record is citation-only. It contains no source text, PDF, OCR, excerpt or
source-derived byte anchors. The cited 1989 report's sheet 4 has conditional
permission language, which is not treated as affirmative redistribution
clearance.

## Small reproducible comparison

The experiment models four decree slots, three acceptors and two-acceptor
quorums. A baseline sends an independent prepare and accept round for each
slot. The comparison coalesces prepare for the still-open suffix at each
leadership epoch, then accepts slots in order. The eight rows exhaust all
three possible leadership-change boundaries. Each row records directed
requests and replies emitted by this fixed in-process model, plus the number
of slot promises touched; promise work is not counted as network traffic.

The baseline emits 32 messages for every row. Shared prepare emits
`16 + 4E`, where `E` is the number of leadership epochs. With one stable
leader, the model emits 20 instead of 32 messages, saving 12. Under a change
at every boundary, it emits 32 and saves zero. Across the equally weighted
eight masks, counts are 256 baseline messages and 208 shared-prepare messages;
promise touches are 64 and 112 respectively. These are exact logical counts
for the fixture, not latency or throughput measurements.

The stable row supports the deliberately overbroad claim that shared prepare
always saves messages. The all-change row refutes that universal claim. The
ADJ replay verifies that the saved evidence, rules and arithmetic were
replayed; the replay verdict does not establish the claim's truth.

## Recovery and safety

For each of the six ordered pairs of distinct two-acceptor quorums, an old
quorum accepts `X` at ballot 1 and its learner notification is dropped. A new
quorum intersects the old one, prepares at ballot 2 and receives per-acceptor
accepted-value records. The safe proposer carries forward the highest
accepted value, so ballot 2 also accepts `X`. The faulty control prefers a
fresh `Y` despite the returned `X`; the independent durable-vote oracle then
finds both `X` and `Y` chosen at different ballots. The learner starts empty
after the dropped notice and changes only when the modeled later notification
is delivered. Learner state is checked separately from the append-only
acceptor vote history.

This compact model does not represent deployed replicas, network timing,
latency, elections, catch-up, disk behavior or availability. Its message and
promise counts are fixture accounting, and its safety controls exercise the
specified quorum records rather than a live protocol implementation.

## Reproduction

From the repository root, run the model tests and canonical report/ADJ check:

```sh
PYTHONPATH=code/packages/python/test-bootstrap/src \
  python3 -B code/learning/papers/lamport_parliament_experiment_tests.py
python3 -B code/learning/papers/lamport_parliament_experiment.py --check
python3 -B code/learning/papers/lamport_parliament_experiment_adj.py --check
```

The canonical synthetic report is
[`report.json`](../../specs/data/papers/experiments/lamport-parliament-1998/report.json).
The adjacent dictionary, rulebook and query are generated from those exact
report bytes. With the repository's built `adj-lang-cli` and `adj-verify`,
run the query with `--explain`, then verify it against the experiment's
`snapshots/sha256/` directory. A shifted quote pin fails verification and localizes to
`input_quote/quote_missing`. Sensitive explain mode hides the fixture sentinel while
retaining the replay result. These controls use synthetic marker text only.
