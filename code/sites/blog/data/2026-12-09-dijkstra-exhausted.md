---
title: Dijkstra, exhausted
date: 2026-12-09
excerpt: We checked our shortest-path function against every graph with up to four vertices and edge weights of 1 or 2, using a brute-force oracle and a SAT solver as two independent judges, plus a deliberately wrong claim that must be caught. Here is what that buys you, and what it very much does not.
---

# Dijkstra, exhausted

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

Dijkstra's algorithm finds the cheapest route between two points in a weighted graph. It is one of the most-taught algorithms there is, and it is also easy to get subtly wrong. Most tests for it check a few hand-picked graphs. We wanted to try something different for our Go implementation, `graph.ShortestPath` in `code/packages/go/graph`: instead of picking examples, check *every* graph in a small universe, and use two different kinds of judge so that one judge's blind spot is not the whole story.

This post is about that check, what "exhaustive" means when the universe is deliberately tiny, and why we are careful never to say the word "proved". Numbers below are as of `a96be59c993` on main (2026-12-08) and come from commands we ran.

## The universe: small on purpose

The check lives in its own test-only program, `code/programs/go/graph-shortest-path-sat`. Its README and the specification DT01 (`code/specs/DT01-go-shortest-path-sat-evidence.md`) define the domain exactly:

- 2, 3 or 4 vertices, with labels that matter (vertex 0 and vertex 1 are different, so swapping them counts as another graph).
- Between each pair of vertices, the edge is either absent, or present with weight 1, or present with weight 2. Three choices per pair.
- No self-loops, no parallel edges, no zero, negative or infinite weights.
- Every graph is built twice, once as an adjacency list and once as an adjacency matrix, since the library supports both representations.
- Every ordered pair of distinct start and end vertices is queried.

How many cases is that? With `n` vertices there are `n(n-1)/2` possible edges, each with three states. Two vertices have one possible edge: 3 graphs. Three vertices have three: 27. Four vertices have six: 729. Multiply by the ordered endpoint pairs (2, 6, and 12) and by the two layouts, and DT01's table gives:

| Vertices | Graphs | Ordered pairs | Layouts | Cases |
|---|---:|---:|---:|---:|
| 2 | 3 | 2 | 2 | 12 |
| 3 | 27 | 6 | 2 | 324 |
| 4 | 729 | 12 | 2 | 17,496 |
| **Total** | | | | **17,832** |

We re-derived that by hand (3×2×2 + 27×6×2 + 729×12×2 = 12 + 324 + 17,496), and the test asserts it at the end: `if checked != 17832 { t.Fatalf(...) }`. If someone shrinks the enumeration, the test fails instead of quietly checking less.

Why such a small universe? Because it is the biggest one we can check *completely* with a solver in about twenty seconds. The bet, sometimes called the small-scope hypothesis, is that most bugs in an algorithm like this show up on tiny inputs: a heavy edge that loses to two light ones, two equally cheap routes, a disconnected vertex. Weights of 1 and 2 are the smallest values where "one weight-2 edge" and "two weight-1 edges" tie. That is a heuristic about where bugs live, not a theorem, and the rest of this post is careful to keep it that way.

## Two judges who do not share a brain

A test that compares a function to a copy of itself proves nothing. So the harness uses two references that work in completely different ways, and neither one is Dijkstra.

**Judge 1: a brute-force oracle.** `enumerateSimplePaths` in `graph_sat_test.go` is a small depth-first search that lists every simple path (no repeated vertex) from start to end and adds up each one's cost. The cheapest is the answer. It is short enough to read in one sitting, and it is slow and obviously correct, which is what you want from an oracle. The test calls `graph.ShortestPath`, then replays the path it returned (is it a real path? does every hop use a real edge? what does it cost?) and requires its cost to equal the oracle's minimum. It compares cost and not the exact path, since tied routes are both fine.

**Judge 2: a SAT solver.** SAT is the question "is there a way to set these true/false variables so that all these rules hold?" The harness (`positional.go`) turns "is there a path from A to B with fewer than C total cost?" into such a question. For a path of exactly `k` edges, it creates variables saying "at step `i`, we are standing on vertex `v`" and "after step `i`, the total cost so far is exactly `c`", and adds rules: exactly one vertex per step, start and end are fixed, no vertex twice, each step must follow a real edge, and the cost goes up by that edge's weight. Ask the solver for a path cheaper than the one `ShortestPath` returned. If the answer is UNSAT (no such assignment exists), nothing cheaper exists. The repository's own `sat-solver` package does the solving.

The README is explicit that these are independent: the DFS lists paths, the SAT side never lists them, and neither shares code with Dijkstra. If the solver says SAT, the harness reads the assignment back as a path and replays it against the original edge list, so a bug in the encoder cannot hide behind a made-up path.

For pairs with no route at all, `ShortestPath` must return nothing, and the solver must say UNSAT for every possible path length.

## The negative control: a claim that must fail

An UNSAT answer is the *absence* of something, and absence is cheap: a broken encoder that always says UNSAT would pass every "no cheaper path exists" check. So for each reachable case, the harness also makes a false claim on purpose: "there is a path cheaper than (best cost + 1)". That is plainly true, because the real best path qualifies. The solver must answer SAT, and its witness must replay as a valid path with cost below the bound. If the encoder were secretly always-UNSAT, this check would catch it on the first case.

I wanted to see the whole apparatus notice a real bug too. So in a scratch edit (reverted immediately; `git status` was clean afterwards) I changed line 222 of `algorithms.go`, the line that adds an edge's weight to the running distance, so that every edge cost 1. The test failed on its first bad graph:

```
--- FAIL: TestShortestPathAgainstPositionalSAT (0.36s)
    graph_sat_test.go:164: representation=adjacency_list vertices=4 topology=123
    edges=[{0 2 2} {0 3 1} {1 2 1} {1 3 1}] endpoints=0->1:
    ShortestPath path=[v0 v2 v1] cost=3 replay_error=<nil> oracle_min=2
    oracle_paths=[{[0 2 1] 3} {[0 3 1] 2}]
```

Vertex 0 reaches vertex 1 either through vertex 2 (cost 2 + 1 = 3, two hops) or through vertex 3 (cost 1 + 1 = 2, also two hops). A function that counts hops instead of weights cannot tell them apart and picks the wrong one. The failure message prints the graph, the layout and the endpoints, so the failing case is reproducible without any random seed. That mutation is our own demonstration, not a test in the repository, but it shows the harness has teeth.

## Running it

```sh
cd code/programs/go/graph-shortest-path-sat
go test -race -count=1 -v -cover ./...
```

At the commit above this printed, among the usual lines:

```
graph_sat_test.go:197: positional SAT checks: 17832 ordered graph/layout/endpoint cases
--- PASS: TestShortestPathAgainstPositionalSAT (19.67s)
--- PASS: FuzzPositionalSATAgainstOracle (0.00s)
coverage: 90.7% of statements
ok   .../graph-shortest-path-sat   20.687s
```

The `FuzzPositionalSATAgainstOracle` line is the four fixed seed inputs of a Go native fuzz target, which maps random bytes into the same small universe. The README describes it as complementary: the exhaustive test is the finite claim, and fuzzing stays inside the same bounds.

## What this does and does not tell you

Here is the claim we are willing to make: **for every graph in the universe above, in both layouts, for every ordered pair of endpoints, `graph.ShortestPath` returned a legal path whose cost equals the minimum found by an independent brute-force search, and an independent SAT encoding agreed that nothing cheaper exists.** That is a lot more than a handful of unit tests, and it is the sort of claim that is very hard to give for a hand-written algorithm any other way.

Here is what we are not claiming, and the README and DT01 say the same:

- **It is not a proof of correctness.** It covers at most four vertices and weights 1 and 2. A bug that needs five vertices, or a weight of 3, or a path of four hops, is outside it.
- **The solver's UNSAT is not independently checked.** The README states plainly that the solver returns UNSAT without a DRAT certificate (a machine-checkable record of why there is no solution), so this is "bounded solver-backed evidence, not an independently checked proof". If the solver itself were wrong in the same way as the encoder, we would not know. That is why the DFS oracle exists as a second opinion, and why the negative control exists.
- **Floats are out of scope.** Weights are small integers that convert exactly to `float64`. Rounding, huge weights and cumulative overflow, zero or negative weights, loops and parallel edges are all explicitly excluded.
- **It checks the Go implementation only.** Other languages in the repository have their own graph packages and are not covered by this harness.

What exhaustive bounded checking buys you is the elimination of an entire class of embarrassment: the one-vertex-too-many graph you did not think to test, the tie you did not imagine, the matrix layout that disagrees with the list layout. It cannot rule out bugs that need more room than the box allows. We have found it a useful way to think about testing: pick the largest box you can afford, check all of it, then write down where the box ends.
