---
category: Testing & coverage
---

# Adversarial fixture changes must remain valid in the preceding receiver

A callee application test added a `name` field to an external-crate row to
exercise embedded-MIR disagreement. MIR v1 correctly refused the extra field
before the application comparison, so the test never reached its intended
boundary. Change a permitted statement count instead: the prior receiver
accepts both packets, and the owning application must reject their mismatch.

A neighboring assertion also assumed a shared catalog fixture contained a
function-pointer call. It did not. Explicitly construct that operand in the
local fixture and keep the independently referenced external pairs complete.
Assert unresolved counts against the data actually staged, not a remembered
fixture shape. Neither failure justified weakening a production receiver.

The follow-up boundary test also closed over its loop's selected runtime map.
Although invoked immediately by the mock, Ruff requires explicit per-iteration
binding; capture `selected=selected` in the lambda before the next lint run.

The installed-callee empty-catalog control initially changed every call to a
function pointer but left the external-crate table populated. MIR requires
that table to match referenced external crates exactly, so it correctly
refused before the application's nonempty-catalog guard. Empty that table too
and independently admit the packet before claiming that guard is exercised.
The earlier fixed-callee empty fixture was corrected the same way.
