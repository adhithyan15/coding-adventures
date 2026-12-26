# mosaic-agent

The in-process agent surface for Mosaic, version 0
([UI96](../../../specs/UI96-fake-platforms-and-host-ports.md) sections 5.4 to
5.7, brick 8). An agent reads what a screen means and asks an element to do
something. It gets no pixels, clicks or keys.

**Agents are untrusted input.** This crate is where they are decided about.

## Where it fits

```text
  composition root ── GrantSpec ──► Grant (sealed, budgeted)
                   └─ host, clock, audit ──► AgentSurface (owns the host)
                                                  │ bind(grant)
  transport (host code) ◄── &mut dyn AgentPort ───┘
       │  snapshot()          act(reference, action)
     agent (sends numbers and a closed word; no text goes in)
```

It depends on `mosaic-semantics` (the tree) and `mosaic-kit` (the dispatch
contract and the eligibility rule), and on nothing that renders the reader
transcript, which holds every name.

## What is in it

| Item | What it is |
|---|---|
| `GrantSpec`, `Grant`, `Budget` | authority: one window, maybe one subtree, text classes, actions, risk ceiling, expiry, rates and size limits. No default, no "all". **Sealed against the transport** |
| `AgentSurface` | owns the host; `act` and `snapshot` |
| `ActOutcome` | `Done`, `RefusedDisabled`, `Stale`, `Blocked`, `NeedsConfirmation`, `OutOfGrant`, `BudgetExceeded` |
| `AgentPort` | the only thing to hand a transport |
| `AgentHost`, `AgentClock`, `AuditSink` | the three collaborators, injected |
| `AgentStamp` | the only way to say "an agent did it"; constructible here alone |

See the crate documentation for a full example.

## The order of checks

`budget` → `record can be written` → `reference` → `grant scope, action, risk`
→ `hidden, disabled, lost name, modal` → perform → record the outcome.

| Answer | When |
|---|---|
| `BudgetExceeded` | the grant's window is full; refused and allowed requests both fill it, budget refusals do not |
| `OutOfGrant` | expired, another window, action not granted, not offered, not performed by v0, or no event bound |
| `Stale` | removed, renamed, replaced, hidden, forged, foreign, or outside the grant's subtree: one answer for all. Also a modal **outside** a subtree grant |
| `NeedsConfirmation` | an action, `Mutating` or `Irreversible`, above the ceiling. Nothing is dispatched |
| `RefusedDisabled`, `Blocked` | from `mosaic_kit::eligibility`, read at the time of the act |

A `HostButton`'s `invoke` declares no risk class, so it is `Irreversible`, and
a grant must say `max_risk: Irreversible` to press one.

## Focus is not harmless

Focus decides what a person's next Enter or Space does. So:

- `focus` is refused unless the grant covers **every** activation action the
  target offers: `OutOfGrant` when one is not named, `NeedsConfirmation` when
  one is above the risk ceiling. `act` answers the same way, and a snapshot
  offers focus only where it would be allowed.
- `AgentHost::focus` is told the actor. A host marks agent-placed focus and
  dispatches the person's next key activation as `Actor::PersonAtAgentFocus`.
  Tab and other relative navigation keep the mark; only absolute placement by
  the person, or that activation, clears it. **An app that requires real confirmation must
  refuse that**, as it refuses `Actor::Agent`. The surface cannot enforce this
  for a host; `mosaic-kit-fake` shows how.

## Snapshots

`snapshot` returns the granted part of `agent_view`, in reading order: hidden
elements are absent; disabled ones are present, marked, and offer no action;
relations to anything outside the snapshot are removed; a name borrowed from a
label that is not itself in the snapshot's tree (hidden, or outside the
subtree) is withheld; only actions that could be asked for are
listed (an irreversible one stays listed and answers `NeedsConfirmation`). Past
the node or text budget it is `TooLarge`, never truncated.

## Weakness matrix (UI96 F13)

Each negative control was run: the check was removed or broken and the named
tests failed.

| CWE | Where it could bite | Test (in `tests/`) | Negative control |
|---|---|---|---|
| 862, 863 missing or wrong authorisation | actions, risk, window, expiry, subtree | `surface.rs`: `an_action_outside_the_grant_is_refused`, `an_irreversible_action_needs...`, `another_window_or_an_expired_grant...`, `outside_the_subtree...` | drop each check |
| 367 state changed since it was looked at | disabled, hidden, modal | `a_disabled_element_is_refused_and_read_at_the_time_of_the_act` | drop the disabled answer |
| 203, 209 an id as an oracle | bad references | `every_bad_reference_reads_the_same` | answer `OutOfGrant` for hidden or out-of-subtree |
| 672 use after removal | stale ids | the same; `mosaic-semantics`' generations | |
| 770, 400, 799 flood | act and snapshot budgets | `a_flood_is_refused_and_the_window_slides`, `refused_requests_cost_budget_too`, `snapshots_are_budgeted_apart_from_acts` | skip the budget; fixed window |
| 778 missing record | audit | `faults.rs`: `no_record_no_action_and_no_reason`, `a_lost_outcome...` | perform when the write fails |
| 200, 359 text past the grant | snapshot | `snapshot.rs`: `only_authored_text...`, `hidden_is_absent...`, `the_rest_of_the_tree...` | show all text; keep hidden nodes; keep outside relations |
| 290 an agent passed off as a person | actor | `a_granted_invoke_dispatches_once_as_the_agent`; compile-fail doctests on `AgentStamp` | |
| 269 authority widened or duplicated | grants | compile-fail doctests on `Grant` | |
| 190, 613 time | expiry, windows | `the_ends_of_time`, `an_expired_grant_is_not_revived...`, `another_surface_does_not_renew_a_grant` | trust a clock that goes back |
| 248, 129 panics | hostile sequences | `properties.rs`: a property and a fuzz test against a second statement of the rules | none of its own |

Not applicable: 22, 59 (no paths); 74, 79, 94 (no text goes in and none is
emitted as code); 362 (every change takes `&mut`); 918 (no network).

## Fault plan (UI96 F14)

| Fault | Outcome |
|---|---|
| a flood | one refusal of each kind (act budget, snapshot budget, clock) is written per budget window; the rest are counted in the next record's `suppressed`, counted by kind, saturating |
| audit write fails | nothing is done; `Unrecorded`, whatever the answer would have been |
| audit finish fails | `OutcomeUnrecorded`; the record stays `Started` |
| the host fails to dispatch or focus | `Host`, recorded `HostFailed`, never retried |
| the host panics | unwinds; the record stays `Started` |
| the clock fails | `Clock`, nothing done, no budget spent |
| the clock goes back | budgets refill nothing and expiry does not return: the latest time is kept in the grant |
| the clock jumps forward | grants expire and windows empty early |
| the tree is empty or at its limits | `OutOfGrant`; or served within the size budget |

## What still shows through

- **A modal outside a subtree.** The agent is not told `Blocked`, but its
  snapshot still loses its actions while the modal is up, so it can tell that
  something it cannot see is in the way.
- **Renames.** Renaming an element gives it a new id, so a held reference goes
  `Stale` and a snapshot shows a new one. An agent that may not read a name
  can still tell that it changed, and when. Renaming a label restamps what it
  labels, too.
- **A renamed or replaced subtree root ends the grant**: its id is gone, so
  snapshots are `OutOfGrant` and every reference `Stale`. It fails closed; the
  composition root issues a new grant.

## Limits of version 0

- Only `invoke` and `focus` are performed. No values are set.
- No confirmation tickets, so nothing binds an approval to a description yet.
  **A future `Confirmation` port must run every check again at confirm time**
  (reference, grant, eligibility): what was eligible when the person was asked
  may not be when they answer.
- A grant is sealed against the transport, not against the code that issues it:
  `Grant::issue(grant.spec().clone())` is a second budget. Trusted code must
  issue one per agent.
- No change stream, and no depth budget (the tree's own limit bounds depth).
- A grant cannot be narrowed after it is issued; drop it to revoke it.
- A flood that stops leaves its last counts in the grant and not in the log.
  A host **must** end a grant with `Grant::close`, which returns them by kind,
  and keep what it returns. Dropping a grant loses them. A sink must still bound what it
  keeps over time.
- `AgentSurface::host_mut` is for the code that renders the screen. Anyone who
  holds the surface holds the host; hand a transport `bind(grant)` only.
- A label that is itself hidden still names a visible element for a screen
  reader. An agent is not given those words.
- This is an in-process API. Nothing here authenticates a remote caller.

## Development

```sh
cargo test -p mosaic-agent --locked
cargo clippy -p mosaic-agent --locked --all-targets -- -D warnings
```
