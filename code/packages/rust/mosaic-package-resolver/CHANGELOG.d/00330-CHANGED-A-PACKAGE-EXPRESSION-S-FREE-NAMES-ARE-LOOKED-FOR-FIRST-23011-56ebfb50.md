### Changed — a package expression's free names are looked for before the layout is validated (#23011)

`moslayout-compiler` now resolves every identifier inside an expression.
The resolver takes `compile` in its three steps (`parse_layout`,
`analyze`, `validate`) and runs its expression check before `validate`,
so a free name in a package expression is still
`UndeclaredExpressionIdentifier`, naming the package and component.
Everything else the validator refuses, a member read or a string inside an
index among them, still arrives as `NestedCompileError`. One test fixture
read `row.title`, which no layout may do now; it reads `row[0]`.
