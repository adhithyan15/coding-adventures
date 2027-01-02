# `markov-chain` (Haskell)

Pure, deterministic DT28 order-`k` Markov chain for Haskell depending **only on
GHC boot libraries `base >= 4.14 && < 5` and `containers >= 0.6 && < 0.9`**.

## API

- `type State = String`
- `type Context = [State]`
- `newMarkovChain :: Int -> Double -> [State] -> Either MarkovError MarkovChain`
- `train :: [State] -> MarkovChain -> Either MarkovError MarkovChain`
- `trainString :: String -> MarkovChain -> Either MarkovError MarkovChain`
- `states :: MarkovChain -> [State]`
- `probability :: Context -> State -> MarkovChain -> Either MarkovError Double`
- `transitionMatrix :: MarkovChain -> Map Context (Map State Double)`
- `nextStateWithDraw :: Context -> Double -> MarkovChain -> Either MarkovError State`
- `generateWithDraws :: Context -> Int -> [Double] -> MarkovChain -> Either MarkovError [State]`
- `generateStringWithDraws :: String -> Int -> [Double] -> MarkovChain -> Either MarkovError String`
- `stationaryContextDistribution :: MarkovChain -> Either MarkovError (Map Context Double)`
- `stationaryDistribution :: MarkovChain -> Either MarkovError (Map State Double)`

## 5-Class Security Showcase

1. **Zero Ambient Authority (`capabilities: []`)**: No filesystem, network,
   clock, thread, process, or host RNG authority; sampling draws are injected by
   the caller.
2. **Collision-Free Context Keys**: Uses `Map Context (Map State Double)` with
   `Context = [State]` rather than `\x00`-joined strings, preventing state
   collision attacks.
3. **Resource Exhaustion Bounds (CWE-400)**: Enforces `maxOrder = 32`,
   `maxStates = 4096`, `maxContexts = 65536`, `maxSequenceLength = 100000`,
   `maxGenerateLength = 100000`, `maxSmoothing = 1e6`, and
   `maxPowerIterations = 10000` (with bounded lazy-list length checks).
4. **Ergodicity Verification**: `stationaryContextDistribution` and
   `stationaryDistribution` verify non-empty active contexts, stochastic row
   closure (`sum == 1`, successors in `V`), strong connectivity (forward +
   reverse BFS), and aperiodicity (`gcd == 1` over BFS tree level offsets).
5. **Zero Payload Reflection (Standing Rule #20)**: Closed 8-variant
   `MarkovError` ADT emits static codes and messages from `MarkovChain.Messages`
   without echoing caller state tokens, contexts, or numeric payloads.
