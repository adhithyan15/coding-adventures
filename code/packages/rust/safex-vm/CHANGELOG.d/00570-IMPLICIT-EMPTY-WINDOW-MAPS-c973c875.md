### Changed - omit empty window maps during lowering

Sizing and emission skip allocating and filling the window membership map
when validation found no context nodes. Patterns with windows retain the
existing walk. Compile prices, diagnostics and matching budgets are unchanged.
