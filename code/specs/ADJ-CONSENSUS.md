# ADJ-CONSENSUS: several rulebooks must reach the same answer

**Status:** Approved design, not implemented.
Owner approval 2026-12-22. Facts about today's code were checked at `origin/main`
`ffa2444fc9`.

Depends on [ADJ-PACKAGES](ADJ-PACKAGES.md) (imports, qualified names, hashes). See also
[ADJ-ANNOTATIONS](ADJ-ANNOTATIONS.md). Each is proposed in its own pull request, so a
link resolves once that request merges. Overview: [ADJ-OVERVIEW](ADJ-OVERVIEW.md).

**Precondition:** this construct must not ship before `adj-verify` checks defeat (§5).

## 1. What it is, and is not

A `consensus` query would ask several rulebooks the same question over the same facts. It would give
an answer only when enough of them agree, and otherwise say who disagreed and why.

It is **unrelated** to the old `trust consensus` tier. That is an author's label on a
citation, which under ADJ-ANNOTATIONS becomes an annotation the language ignores, renamed to
`secondary` (section 7.1 there). This
construct never reads any annotation.

## 2. Syntax

Proposed:

```
consensus_decl = "consensus" "of" LBRACK IDENT { COMMA IDENT } RBRACK
                 "on" QUESTION term
                 [ "quorum" NUMBER "of" NUMBER ]
                 [ "tolerance" tol { COMMA tol } ] ;
tol            = IDENT NUMBER ;                     % IDENT names a numeric query variable
```

`consensus`, `of`, `on`, `quorum` and `tolerance` are IDENT-matched literals, so no new
reserved words. Members are import aliases.

```
import package "triage/er-a" version "1.0" as a
import package "triage/er-b" version "2.1" as b
import package "triage/er-c" version "0.4" as c

observe troponin(high)
observe chest_pain(exertional)

consensus of [a, b, c] on ? mi
consensus of [a, b, c] on ? dose($D) quorum 2 of 3 tolerance D 0.5
```

The default is **unanimous**. `quorum k of n` requires `n` to equal the number of members
and `k > n/2`, so two groups of members that do not overlap can never both reach quorum.

## 3. Semantics

### 3.1 Isolation

For each member `m`, build a separate knowledge base from:

1. the case: the root program's `observe`, `relate`, `let` and `define` clauses;
2. member `m`'s package and its dependencies. Nothing else.

No member sees another's clauses, priors, `context_order`, `priority` or defeats. **No
root rule is shared across members.** In a program with `consensus`, the root may contain
only `import`, `use`, `observe`, `relate`, `let`, `define` and queries. Everything else,
including `rule`, `prior`, `contributes`, `interacts`, `uncertain`, `functional`,
`context_order`, `table`, `formulabook` and `rulebook`, is an error, because it would add
one opinion to every voter. (A clause addressed to one member, `a::...`, is also refused.)
Logic the members should share goes in a common package they depend on, where it is
reported.

**Shared words.** Members must be asked about the same thing. A case fact or query written
unqualified binds, in each member, to that member's export of that `name/arity`. A member
without it is an error for that member (`NotAsked`), not a "no". Members that use different
predicate names need an adapter package; the construct does not guess.

### 3.2 A member's result

Each member is evaluated exactly as an ordinary program would be, giving one of:

| Result | Contents |
|---|---|
| `answers` | recall or governing query: the **set** of governing bindings |
| `decision` | LR query: decision type, leader, posterior |
| `abstain` | no grounded answer, `empty`, `indeterminate` |
| `failed` | compile, lowering or runtime error, truncation, budget exhausted |

A member with several hypotheses must be asked through the same differential as the
others: the query names the hypotheses (`? {mi, pe, gerd}` once LR differentials over an
explicit set are expressible; in v1 a single hypothesis or a binding query).

### 3.3 "Same answer"

Two members agree when **all** hold:

- same result kind;
- for `decision`: same decision type and same leader, and **nothing else**. Posteriors are
  reported per member and never compared: different rulebooks are not calibrated to each
  other;
- for `answers`: the same set of binding tuples. Order and duplicates do not matter.
  A subset is disagreement;
- numbers in bindings: exact equality on ADJ exact values, including unit and currency. No
  unit conversion. `tolerance D e` allows `max - min <= e`, same unit only.

Tolerance is on the whole group (`max - min`), not pairwise, so agreement cannot chain
from 1.0 to 1.4 to 1.8 under a tolerance of 0.5. Proofs, citations and annotations are
never compared. `abstain` and `failed` never count toward agreement: three members that
all abstain give no consensus.

### 3.4 Outcome

| Outcome | When |
|---|---|
| `determinate` | at least `k` members are in one agreeing group |
| `kickback` | two or more members gave different usable answers and no group reaches `k` |
| `indeterminate` | otherwise: too many abstentions or failures |

**Failure is disagreement.** A `failed` (erroring) or truncated member stays in `n`, so it
counts against agreement; it never shrinks `n`, and it cannot vote.
Under unanimity it blocks. Under `2 of 3` the other two can still agree, and the failure
is reported in the result, never dropped.

With tolerance, several groups of size `k` could exist. Then the outcome is `kickback`; no
group is picked. A determinate numeric answer reports every member's value and the range.
It does not average.

```json
{"consensus":{"query":"mi","required":2,"of":3,"outcome":"kickback",
  "members":[
   {"member":"a","package":{"name":"triage/er-a","hash":"sha256:..."},
    "result":"decision","type":"determinate","leader":"mi","posterior":0.91,"proof":[]},
   {"member":"b","result":"abstain","reason":"no_support","proof":[]},
   {"member":"c","result":"decision","type":"determinate","leader":"not_mi","proof":[]}],
  "disagreement":[{"between":["a","c"],"field":"leader"}],
  "shared":[{"package":"facts/anatomy","hash":"sha256:...","members":["a","c"]}]}}
```

The CLI exit code for a non-determinate consensus follows whatever an ordinary
indeterminate or kickback run uses (today 0, with the outcome in the JSON). A consensus
result **cannot be used in a rule body** in v1.

## 4. Independence

A vote is only worth something if it is a different opinion.

| Check | Action |
|---|---|
| Two members have the same content hash (any names or aliases) | error `DuplicateMember` |
| Two members' own deciding clauses (rules, priors, contributions, formulas, tables reached by the query) lower to the same canonical set | error `DuplicateMember`: a renamed copy is one vote |
| One member depends on another | error `DependentMember` |
| Members share a dependency | allowed, listed in `shared`, with a flag when a shared clause appears in the agreeing proofs |

These catch copies, not correlation. Rulebooks written from the same guideline, by the
same author or the same model will agree and be wrong together. ADJ cannot detect that.
The output says `independence: "not_established"` beyond the checks above, and the
documentation says so plainly.

## 5. Proof and verification

Every member's proof is kept in full, including members that lost or abstained.
`adj-verify`:

1. recomputes each package hash against the lockfile;
2. rebuilds each isolated knowledge base and re-checks every member's proof with the
   existing step checker;
3. re-applies sections 3.3, 3.4 and 4 to the re-derived results and compares with the
   reported outcome;
4. reports `verified: false` if any member, step or comparison is unchecked. It never
   reports success because nothing was checked.

Today `adj-verify` re-derives from the program rather than reading a saved proof, does not
check defeat, and can report `verified: true` when it checked nothing. **Consensus must not
ship before `adj-verify` checks defeat** and fails closed on zero checks. It must list
anything it does not check in `unchecked`. As in ADJ-PACKAGES, it checks the program against
the lock it is given and does not attest an earlier run's output.

## 6. Relation to other mechanisms

- **N-version programming** runs independently built implementations and votes. Its known
  weakness is correlated failure across versions; section 4 is the same warning.
- **Ensembles and committees** combine outputs by weighting or averaging. This does
  neither: no weights, no average, no learned combiner. (Comparisons from general
  knowledge; check citations before using them in a paper.)
- **ADJ defeat and arguments** resolve a conflict inside one knowledge base using the
  author's precedence: one side wins. Consensus **never** resolves a conflict. It has no
  priority between members, and a member's `mandatory` rule has no effect outside that
  member. Disagreement is the result.

## 7. Security and bounds

`n` members cost about `n` times the work.

| Risk (CWE) | Control |
|---|---|
| Resource use (400, 674) | at most 16 members and 32 consensus queries per program; one total step budget split evenly, plus the existing depth limits per member. An exhausted member is `failed`; it cannot take another's share |
| Hostile package forcing agreement or blocking | it has exactly one vote, in an isolated knowledge base; it cannot add clauses elsewhere. It can always block unanimity, which fails closed |
| Hostile package padded to look distinct (349) | section 4 compares reached clauses, not only hashes. A determined author can still write an equivalent different-looking copy: the host must choose members |
| Name capture | members are root imports, chosen by the root program only; a package may not declare `consensus` over packages in v1 |
| Partial output read as agreement | outcome is computed after all members finish; a crash yields no consensus object |
| Output injection (116) | member reasons and errors are escaped as other output is |

## 8. Tests

- unanimous agree, disagree, one abstains, all abstain;
- `2 of 3`; `k <= n/2` rejected; `of n` mismatch rejected;
- one member errors, truncates, or exhausts its budget: visible and never a vote;
- isolation: a member's prior, `context_order` or `mandatory` rule changes no other result;
- shuffling member order changes nothing but list order;
- numbers: exact, within, outside, the 1.0/1.4/1.8 chain, unit mismatch;
- answer sets: equal in another order; subset;
- duplicates: same hash, renamed copy, dependent member; shared dependency reported;
- root rule with `consensus` rejected;
- `adj-verify` mutation: alter one member's step, the outcome, or a hash, and it fails;
- independent oracle: run each member as a standalone program and compare results.

## 9. Decisions (owner, 2026-12-22)

1. **Unanimous by default.** A quorum applies only when written.
2. **A quorum must satisfy `k > n/2`.**
3. **An erroring or truncated member counts against agreement.** It does not shrink `n`.
4. **Agreement compares the decision type and the leader only.** Posteriors are not
   compared. (Binding-query answers are compared as sets, with the optional per-variable
   numeric `tolerance` of §2.)
5. **No root rules shared across members.** Shared logic goes in a common package.
6. **No declaring or nesting consensus inside packages in v1.**
7. **Consensus results cannot be used in rule bodies in v1.** Add that only with a proof
   step kind the verifier checks.
8. **The keyword stays `consensus`,** with the old tier value renamed to `secondary`.
9. **Consensus does not ship before `adj-verify` checks defeat.**

## 10. Implementation status

Nothing in this document is implemented. There is no `consensus` construct (the word is
today only one of the `trust` tier values), no isolated per-member evaluation, no duplicate
check and no consensus verification in `adj-verify`. It also depends on ADJ-PACKAGES, which
is itself not implemented. The tests in §8 and the controls in §7 are requirements, not
results. The comparisons in §6 are from general knowledge and have not been checked against
sources.
