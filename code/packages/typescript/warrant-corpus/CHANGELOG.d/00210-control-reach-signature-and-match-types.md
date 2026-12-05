# V2 reach analysis includes complete signatures and typed matches

Control reach now includes every target parameter type and its return type in every phase, including pre rewrites, without exposing the result as a pre-rewrite value. Expression reach also asks the existing typer for match scrutinee types and records `ir.data` when R76 requires it for non-`Result` matches. This is reach analysis only; it adds no `ir.data` execution support.
