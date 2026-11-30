# D202a: Require admitted fuzz work for negative-control attribution

Internal fuzz negative controls now retain each candidate's actual admitted
input count. A zero-admission campaign cannot add its name to `caught_by`, even
if its ordinary failure is registered; the generator continues to later
candidates. The public positive/faulted fuzz verdicts and manifest schema stay
unchanged. The generated-writer regression covers scoped selection, unscoped
collection, and a zero-admission-only operation. This lower bound does not
classify admitted failure causes; that broader D202b work remains open.
