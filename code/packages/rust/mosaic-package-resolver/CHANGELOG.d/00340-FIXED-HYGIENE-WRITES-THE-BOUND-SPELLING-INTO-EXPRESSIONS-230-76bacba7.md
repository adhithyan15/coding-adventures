### Fixed — hygiene writes the bound spelling into expressions (#23011)

A callee binder renamed to `row-in1` was written that way into expression
text, which React reads as `row - in1`. Expressions now get `rowIn1`, and a
loop's scope knows both spellings, so `noteType` reads `as: note-type`.
Fixtures that used `slot:` inside an expression, which no layout may do now,
read the camelCase name instead.
