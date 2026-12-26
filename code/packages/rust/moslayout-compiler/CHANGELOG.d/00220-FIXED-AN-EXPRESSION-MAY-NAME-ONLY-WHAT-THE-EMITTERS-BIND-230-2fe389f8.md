### Fixed — an expression may name only what the emitters bind (#23011)

Security review. Emitters bind a slot or `For` binding in camelCase and copy
expression text as written, so `( selected-index )` emitted a subtraction of
two free names, and `( Label )` or `( row[I] )` read nothing. Inside an
expression a name must now be in the bound form; the error says which to
write. `index: I` binds `i`. `slot:` / `emit:` inside an expression are
refused (they were copied out as invalid JavaScript). A backtick in a string
literal is escaped in diagnostics, so it cannot close the quoted span.
