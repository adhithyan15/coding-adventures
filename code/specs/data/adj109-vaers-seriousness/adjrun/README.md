# adjrun -- ADJ109's Adj-Lang runner

`adjrun` reads an Adj-Lang program on stdin, compiles it, and asks every query in it. It
prints each answer as a ground term, one per line, sorted and de-duplicated. It is the
Adj-Lang half of the ADJ109 equivalence test (`../README.md`, section 14). That test checks
that the Horn-clause rulebook `../rulebook/seriousness.adj` gives the same decision as the
Python rulebook `../rulebook/seriousness.py` on every generated case.

```
cat ../rulebook/seriousness.adj cases.adj | adjrun
```

It refuses to print a partial answer set. A compile error, or a search that hit its depth
limit (`dag.truncated`), exits non-zero with a message on stderr.

## Where it sits

- `adj-lang` parses the program and lowers it into a knowledge base and a list of queries.
- `logic-engine`'s `enumerate_all` returns every proof of a query, and `resolve` grounds each answer.
- `rulebook/equivalence.py` drives it in batches of 10 cases (SLD is quadratic in batch size).

## Tests

`cargo test` runs 5 tests against the real rulebook (`include_str!` of
`../rulebook/seriousness.adj`):
- an affirmed patient death is serious;
- the first failed gate is the reason, and an ER admission is rejected as hospitalisation;
- uncertainty alone abstains, and turning that gate off lets the fact through;
- a case with no facts is not serious;
- a compile error is reported, not swallowed.
