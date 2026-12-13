# NN53: Gradient Tracking Context Semantics

Status: Python `ml-framework-core` reference contract.

## Scope

NN53 defines how `Function.apply` and the core `no_grad()` context interact.
It does not redefine `requires_grad` on existing tensors, alter tensor factory
functions, or change operations that do not use `Function.apply`.

## Tracking policy

Gradient tracking is enabled by default. `is_grad_enabled()` reports the
current context state. Calling `no_grad()` disables tracking for operations
entered in its body; it does not stop forward computation.

With tracking enabled, `Function.apply` attaches the function and marks its
result as requiring gradients exactly when at least one Tensor input requires
gradients. With tracking disabled, it attaches no function and produces a
result that does not require gradients. If a custom forward returns a Tensor
that already carries `requires_grad` or a `grad_fn`, `apply` returns a detached
copy. This prevents a forward that returns an input alias from changing that
input leaf or its graph.

`no_grad()` scopes nest synchronously. Exiting an inner scope restores the
outer disabled state; leaving the outermost scope restores enabled tracking.
Exception unwinding restores the same prior state. The state is process-global,
not thread-local or task-local; overlapping use from concurrent threads or
async tasks is outside this contract.

Tensor constructors and factory methods continue to honor their explicit
`requires_grad` argument inside `no_grad()`. `Parameter` remains an explicitly
gradient-requiring leaf. The context controls operation graph construction,
not user-authored leaf creation.

## Examples and negative controls

For `x = Tensor([2.0], (1,), requires_grad=True)`, `x * 3` inside `no_grad()`
has data `[6.0]`, `requires_grad == False`, and `grad_fn is None`; the same
operation outside the context has a grad function. The composition
`(x * 3).sum()` inside the context also remains untracked. An alias-returning
custom Function inside the context returns a detached copy and leaves `x`
unchanged. A custom forward that explicitly returns a `requires_grad=True`
Tensor is detached at the apply boundary while the original returned object
remains unchanged.

The policy truth table for two Tensor inputs is:

| Tracking enabled | Input A requires grad | Input B requires grad | Apply attaches Function |
|---|---:|---:|---:|
| false | false | false | false |
| false | false | true | false |
| false | true | false | false |
| false | true | true | false |
| true | false | false | false |
| true | false | true | true |
| true | true | false | true |
| true | true | true | true |

Tests must falsify the policy with a mutant that ignores the context, and must
verify nested-scope restoration, exception restoration, operation data,
composed operations, output alias isolation, and explicit factory semantics.

## Evidence and limitations

Package-local Warrant may express the bounded tracking-policy truth table, but
that model does not cover Python source behavior, arbitrary argument counts,
alias detachment, factories, or context restoration. A Warrant evaluator may
execute model claims against a separately supplied host operation; that is not
a binding to Python `Function.apply`. No source-equivalence or universal
thread-safety claim follows from this specification.

The core regression suite contains a policy-property check, hostile-flag fuzz
check, a negative control that ignores the disabled state, nested and exception
restoration checks, output-alias isolation checks, and explicit factory
semantics checks. These are executable implementation regressions, not a proof
that Python source matches the Warrant model. Concurrent thread or async-task
use remains outside the contract.
