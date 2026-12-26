The range judge's follow-ups (#22706). `kiln pilot run` no longer stalls on a
long built line without a quote, such as the inside of a multi-line template
literal, and a deeply nested raw coverage file is refused instead of costing
gigabytes. Verdicts are unchanged. KILN22 section 4.5 lists two more kinds of
skipped code that V8 reports as executed: a `do`-`while` condition the body
always leaves, and the update of a loop whose body never runs.
