---
category: Python
---

# no_grad must guard Function.apply and restore nested context state

A context flag that is observable through `is_grad_enabled()` is not enough:
the shared autograd function factory must consult it before wiring every
operation graph. Keep forward values, but suppress graph attachment while
disabled. Nested contexts must restore the outer state after both ordinary
exit and exception unwinding. If a custom forward returns an aliased input,
detach by copying instead of mutating that input leaf. Test explicit tensor
factories separately because their requested `requires_grad` flags remain
user-authored.
