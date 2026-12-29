## Unreleased: a dispatched word charges a bounded count

- The fast-form translator emits `COUNT` words so that no flush segment
  charges more than its words' `c(w)` allow (`op::charge`, at most 4).
