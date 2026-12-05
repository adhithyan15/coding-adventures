# V2 reach follows nested match types and arm binders

The reach-only R76 pass now walks nested match scrutinees and arm bodies in the scope produced by the existing pattern typer. This distinguishes nested matches that return `Result` from those that return `Bool`, and finds non-`Result` matches over names introduced by `ok` patterns. It remains reach analysis and does not implement `ir.data` execution.
