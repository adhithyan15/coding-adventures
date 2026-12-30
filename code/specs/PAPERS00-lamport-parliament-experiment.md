# PAPERS00: Lamport Part-Time Parliament shared-prepare experiment

This is a bounded synthetic study of shared phase-1 work across a leader's remaining log slots. It compares message and logical promise counts with a per-slot prepare baseline, then checks one recovery path against persistent acceptor votes. It does not implement a production consensus service or claim to reconstruct an historical Paxos deployment.

## Edition and rights boundary

The historical source is Leslie Lamport, “The Part-Time Parliament,” *ACM Transactions on Computer Systems* 16(2), May 1998, pp. 133–169, DOI `10.1145/279227.279229`. The author publication notes identify a first submission in 1990. The queue's 1989 shorthand is supported by the earlier *Paxos* report, DEC Systems Research Center Research Report 49, dated 1 September 1989; it is a separate edition and must not be conflated with the later TOCS paper. The corrected author copy identifies corrections through 29 August 2000. Section and printed-page locators below refer to the editions they name.

The 1989 report is identified by two public mirrors, each reported as 325,539 bytes with SHA-256 `3472205d119f0712badbaaf9824c4449dd38e7de48a40509c87f3af3853ece54`. The corrected author copy is identified as 568,998 bytes with SHA-256 `cd9544e9615bcd417a2c10063671cecca0b28ad4bc5db3f64467a83ecc7028d3`. The report's sheet 4 contains conditional permission language; no affirmative redistribution clearance is asserted. Store citation metadata and edition identities only. Do not store a PDF, OCR, excerpt, source-derived byte pin, or claim text. A later account, *Paxos Made Simple* (2001), §3 is separate corroboration, not a substitute edition.

Lamport §2.1, internal p. 5, introduces the problem and parliament analogy; §§2.3–2.4, internal pp. 11–14, describe ballots, promises and accepted decrees; §3.1, internal pp. 18–19 of the 1989 report, describes sharing the first phase across multiple decree numbers. Credit phase-1 coalescing to the paper. The simulation compares costs and safety outcomes; it does not claim that coalescing is a new idea.

## Deterministic message-count comparison

Use one deterministic in-process log with three persistent acceptors `A`, `B` and `C`, a two-acceptor quorum, four ordered slots, one proposer at a time, and exactly four directed messages per phase round: two requests and two replies. The message metric counts prepare and accept requests/replies only. It excludes election, learning notification, replication catch-up, bytes and elapsed time.

The fixed active quorum pair by leader epoch is `AB → BC → CA → AB`, cycling for at most four epochs. Enumerate all eight subsets of the three boundaries between adjacent slots. A set bit means the leader changes before the next slot; each selected change increments the ballot/epoch and uses the next pair. With `E = 1 + number_of_changes`, the per-slot baseline sends a separate prepare round for each slot plus one accept round per slot. Its actual trace must contain 32 messages for every subset. The shared-prepare policy sends one prepare round per leader epoch, covering every remaining slot in that epoch, and one accept round per slot. Its expected count is `16 + 4E`, giving 20, 24, 28 or 32 messages for `E = 1, 2, 3, 4`. Tests count actual emitted directed messages and independently compare them with those expectations.

Count logical promise touches separately from messages. The per-slot baseline promises each slot at both acceptors: 8 touches. In the shared policy, each epoch's pair promises all slots remaining in that epoch. For boundary bits `b0`, `b1`, `b2`, the expected total is `2 × (4 + 3b0 + 2b1 + b2)`: 8 for stable leadership and 20 for a change at every boundary. For masks in textual order `000,001,010,011,100,101,110,111`, expected shared promise touches are `8,10,12,14,14,16,18,20`. Across all eight equally weighted masks, the aggregate message counts are 256 baseline and 208 shared; aggregate promise touches are 64 baseline and 112 shared. These counts are not latency or throughput measures.

The stable mask has baseline 32, shared 20, and 12 fewer directed messages. The dense-turnover mask has 32 in both policies and saves zero. Retain all eight masks, exact message traces or deterministic trace summaries, epoch assignments, promise counts and a fixed expected value per slot. A zero-change case and the all-change case are the named saved-work and no-saving witnesses.

## Recovery and independent vote oracle

The recovery scenario starts with persistent acceptors `A` and `B` each accepting `X` for slot 1 at ballot 1. A learner notification is dropped; the acceptor records remain. Ballot 2 prepares quorum `BC`. The prepare response must expose `B`'s highest accepted `(ballot 1, X)`, and a proposer that prefers `Y` must carry `X` forward. The correct ballot-2 accepts from `B` and `C` therefore preserve `X`. In the intentionally faulty comparator schedule, the proposer prefers fresh `Y` despite the returned accepted `X`; it executes the ballot-2 accepts for `Y`. The independent vote oracle then sees `X` chosen at ballot 1 by `A/B` and `Y` chosen at ballot 2 by `B/C`, exposing a safety violation.

The vote oracle derives choice only from append-only tuples `(slot, ballot, value, voter)`. A value is chosen at a ballot only when at least two distinct acceptors have accepted that same slot, ballot and value. It must not consume the learner's notification, proposer decision or report's claimed verdict. Keep duplicate-voter de-duplication and a one-vote no-quorum case. Reject a second different proposal for an already-used `(slot, ballot)` before adding an acceptance. Tests check both safe carry-forward and the faulty `Y` schedule against the same independent oracle, plus shortage and conflicting-proposal controls.

## Generated evidence and ADJ

The report is generated from synthetic state and contains the eight leader-change rows, measured message and promise totals, recovery histories, and independent choice verdicts. The report bytes are the only source for ADJ evidence; pin their SHA-256 into one dictionary, rulebook and query under `code/specs/data/papers/experiments/lamport-parliament-1998/`. Store one current digest-addressed snapshot beside them. Re-running generation must produce the same report bytes and all ADJ files must be checked without rewriting them.

The intentionally overbroad `shared_prepare_always_saves_messages` query is supported by the stable case's recorded subtraction `32 - 20 = 12`; the high-turnover case is separately pinned as a zero-saving counterexample. Replay success is not the semantic verdict. Choice safety, message savings, and replay status are separate report/query fields. Include the established shifted-pin failure, benign-marker ordinary-versus-sensitive explanation, and deliberately wrong geometry regression in the affected CLI verification.

## Verification and exclusions

Use the repository Python test-bootstrap, Ruff, deterministic double-render checks, report/ADJ freshness check, and cached ADJ CLI/`adj-verify` binaries if their dependency identity matches current package inputs. The test suite independently recomputes all eight message totals and promise touches, verifies directed message counts from traces, tests recovery state and vote oracle, and exercises independent negative controls. No new Cargo build is part of this study.

No source text or bytes, CAS admission, networked or distributed service, production consensus implementation, elapsed-time benchmark, election or catch-up simulation, or claim of historical deployment behavior is in scope. Do not edit the shared paper README/INDEX queue while adjacent studies are active; the eventual note links directly to this spec and its local report.
