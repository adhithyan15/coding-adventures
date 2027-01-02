# Markov Chain Conformance Corpus (`markov-chain-v1`)

Language-neutral conformance corpus for DT28 order-`k` Markov chains with
deterministic caller-injected sampling draws (no ambient host RNG).

## Frozen Semantics

1. **Alphabet & Context Keys**: States are Unicode strings (`String`);
   `states()` preserves deduplicated first-seen registration/training insertion
   order. `train_string` / `generate_string` segment by Unicode scalar value (so
   astral characters such as `"😀"` are single states). Order-`k` contexts are
   ordered sequences of `k` state tokens (`Context = [State]`), never
   `\u0000`-joined strings.
2. **Smoothing & Normalization**: Counts accumulate across repeated `train`
   calls. With smoothing `alpha >= 0`:
   `P(t | ctx) = (count(ctx, t) + alpha) / (sum_u count(ctx, u) + alpha * |alphabet|)`.
   With `alpha > 0`, pre-registered order-1 states with zero observed outgoing
   counts yield uniform probability `1 / |alphabet|`.
3. **Deterministic Sampling**: `next_state(ctx, draw)` requires
   `0.0 <= draw < 1.0` and scans target states in **ascending Unicode scalar
   order**, returning the first state whose cumulative probability exceeds
   `draw` (with last positive-probability state fallback for float rounding).
4. **Ergodic Stationary Distribution**: Over active contexts `V` (`[[s] | s <- alphabet]`
   for `order == 1`, observed contexts for `order > 1`), `stationaryDistribution`
   / `stationaryContextDistribution` verifies:
   - `V` is non-empty,
   - every `u in V` has a row summing to `1` whose positive-probability
     successors stay inside `V`,
   - strong connectivity (irreducibility via forward + reverse traversal), and
   - aperiodicity (`gcd` of BFS level cycle offsets equals `1`).
   Power iteration runs until `L_inf` delta `< 1e-10` (cap `10000`).
5. **Closed Errors**: `invalidOrder`, `invalidSmoothing`, `invalidLength`,
   `invalidDraw`, `seedTooShort`, `unknownState`, `notErgodic`,
   `resourceLimitExceeded`.

## Files

- `schema.json` — JSON Schema for `cases.json`.
- `cases.json` — 37 literal conformance vectors.
- `CHANGELOG.d/` — Sharded CI-S20 changelog entries.
