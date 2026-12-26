---
category: Testing & coverage
---

# Bind each owned fault callback to the current exception before invoking it

An owned archive-fault test closed over the current exception in a loop. Although it invoked the callback immediately, that construction leaves a late-binding trap and Ruff flagged it. Bind the owned exception in the callback parameter, and combine the assertion/borrow contexts directly so their entry and cleanup order is explicit. Keep these callbacks local to the test; never replace an imported host function to simulate the fault.

The same rule applies to a read collector or metadata dictionary captured by a class/lambda inside a loop: give the recording reader its own constructor argument and bind the metadata input explicitly. Use literal owned dictionaries so both state and callback lifetime are visible.
