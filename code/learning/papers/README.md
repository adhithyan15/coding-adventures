# Research papers

A reading march through computer science history, oldest first. One paper
per piece. Each piece is small: an insight note here plus a wayback card,
then tiny reusable implementations in later pieces.

## Queue (working, chronological)

| # | Year | Paper | State |
|---|------|-------|-------|
| 1 | 1936 | Turing, On Computable Numbers | [noted](./1936-01-turing-computable-numbers.md) |
| 2 | 1965 | Corbató and Vyssotsky, Multics overview | [reading and sources](./1965-01-multics.md) |
| 3 | 1973 | Hewitt et al., Actor formalism | [read and experiment](./1973-01-actor.md) |
| 4 | 1984 | Birrell and Nelson, Implementing RPCs | [read and experiment](./1984-01-rpc.md) |
| 5 | 1986 | Accetta et al., Mach | [read and experiment](./1986-mach.md) |
| 6 | 1987 | Ungar and Smith, Self | [1991-revision synthetic experiment; 1987 original gap open](./1987-self.md) |
| 7 | 1987–89 | Sun: XDR, ONC RPC, NFSv2 | [synthetic range-read experiment and counterexample](./1987-89-sun-nfsv2.md) |
| 8 | 1988 | Fidge and Mattern, vector clocks | queued |
| 9 | 1989/98 | Lamport, The Part-Time Parliament | queued |
| 10 | 1995 | Engler et al., Exokernel | queued |
| 11 | 1995 | Pike et al., Plan 9 from Bell Labs | queued |

Fidge and Mattern's [1988–89 vector-time note and synthetic comparison](./1988-01-fidge-mattern-vector-clocks.md) documents the #8 study without changing the adjacent Sun work item.

Rule: finish the current piece before starting the next. Complexity grows
one piece at a time.

Every piece follows the same shape: read the paper, write the note
(what it does, intuitions, gaps with open-or-closed-by status, the lost
future plus its constraint showcase), add or graduate the wayback card,
then implement the smallest reusable block. Testing uses our own
test-bootstrap libraries only, never third-party runners.
