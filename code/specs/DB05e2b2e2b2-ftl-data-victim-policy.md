# DB05e2b2e2b2 — Select a data victim within current device fences

Compose the metadata layout, retirement ledger, current page roles
and erase budgets into a read-only reclamation decision. The
selector returns a victim and its eligible external copy capacity.
The protected lifecycle applies these rules again when it starts
and performs the copies.
[Reclamation view](DB05e2b2e2b1-ftl-reclamation-evidence.md) · [Split ranking](DB05e2b2e2a-ftl-victim-destination-fences.md)

```go
func SelectDataVictim(
    device ftlnandrelocation.Device,
    layout ftlmetadatalayout.Layout,
    ledger ftlallocationretirement.Ledger,
) (ftlerasevictim.CopyAwareVictim, bool, error)
```

Use the same composition and geometry errors as the existing data
operations in `ftl-metadata-device`. Check layout and ledger
composition first. Require the device's configured block count and
width to match the resulting fences. Then refuse an already active
evacuation with `ftlnandrelocation.ErrEvacuationActive`. At most one
reclamation lifecycle can be active in the current raw device.

Assess the current block progress and ceiling with the admitted
erase-budget package and forward any refusal. Combine the metadata
and retirement exclusions with incomplete erase quarantine for
both roles. For the victim mask, also exclude every block whose
erase budget classification is other than `Ready`. An exhausted
complete block may still contain valid free destinations. Pass
the independent masks and current ascending physical roles to
the admitted split-mask selector. Keep its ranking, output fields,
and found indicator. A refusal returns a zero victim and false.
[Data guards](DB05e2b2e1-ftl-protected-data-erase.md) · [Erase budget](DB05d1-ftl-erase-budget.md)

Check accepted layouts against an independent evaluator that counts
each candidate's destinations and compares exact scores. Include
metadata, retirement, active and incomplete states, exhausted blocks
with spare pages, signed and maximum geometry, and simultaneous
validation failures. Cross-check the chosen victim's live pages and
copy feasibility with a fenced plan for the same immutable device.
Preserve the six-page witness where the existing raw lifecycle
would copy to a reserved page. Verify retained inputs, both
command lists, deterministic bounded and seeded cases, guided fuzz,
named mutation controls, race, vet, architecture and emitted builds.

## Go verification

An independent public model matched 64,740 decisions, including
6,464 selected victims with verified fenced plans, 18,072 empty
results and 40,204 reservation conflicts. Seven separate precedence
cases and 128 concurrent calls on an immutable device passed under
race. The runtime SHA-256 is
`40cbedc69ad313e698f93bbf71992c68a3a98f5a100b141b224162aeb1e4ec1f`.

Both command lists passed with race, vet and 95.7% package statement
coverage. The entry point reached 90.9%. Its remaining defensive
refusals rely on the admitted device geometry and erase-budget
contracts. Two guided targets completed 100,000 inputs each, and
all 22 mutation controls failed at their assigned assertions after
the clean control passed. Linux/386 ran in QEMU and Windows/amd64
cross-compiled. Native Windows execution remains pending.

The emitted recipe passed from a path with spaces. Only the
metadata device gained two direct dependency edges across 5,979
package records. All 5,978 Linux recipes matched exactly.
