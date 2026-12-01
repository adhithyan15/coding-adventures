---
category: Lua
---

# Buffer text fragments before coalescing to avoid quadratic copies

Repeatedly assigning `previous_text .. fragment` recopies the accumulated Lua
string for every fragment. Keep fragments in a temporary array for the current
parent, then call `table.concat` once before a tree-scope change or publication.
This also makes the text node's parent invariant explicit at flush time.
