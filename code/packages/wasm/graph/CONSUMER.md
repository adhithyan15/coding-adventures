# Node.js consumer verification

This consumer builds the actual `graph-wasm` package and exercises its public
wasm-bindgen `WasmGraph.withRepresentation`, `addEdge`, additive `tryShortestPath`,
additive `tryShortestPathWithOverflow`, and legacy `shortestPath` exports from Node.js.

Requirements: Rust with `wasm32-unknown-unknown`, `wasm-pack`, and Node.js.
From this directory, run `./run-consumer.sh`. Cargo dependency resolution is
locked by the package's `Cargo.lock`.

The script checks that `tryShortestPath` reports invalid-weight errors and
keeps the overflow empty-array behavior, while `tryShortestPathWithOverflow`
distinguishes connected overflow from genuine disconnection. It also checks the
legacy empty-array fallback and a finite alternate route for both graph
representations.
