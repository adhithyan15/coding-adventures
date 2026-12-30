### Added prediction-only asynchronous matrix execution

Execute the compiled matrix plan with the existing CPU default or a caller-owned
async backend, then materialize only the surviving named prediction columns.
Aliased outputs share one readback and each name receives its own column array.
The async trace API continues to return intermediate values.
Readbacks are copied from backend scratch storage, and every handle disposal
settles while any original execution error remains primary.
