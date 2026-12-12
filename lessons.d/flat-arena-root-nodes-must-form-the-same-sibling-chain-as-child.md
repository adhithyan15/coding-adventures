---
category: Lua
---

# Flat arena root nodes must form the same sibling chain as child nodes

When an indexed document exposes one `first_root` plus `next_sibling_index`,
link each root to the next root as well as linking each parent's children. A
caller walking the public sibling links otherwise sees only the first root
and silently drops the rest of the document.
