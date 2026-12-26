---
category: Security boundaries
---

# A budget charged per visited node is bypassed by work that happens at one node

The first composition budget in `mosaic-package-resolver` (#22272) charged
depth and node count as the inlining walk *visited* each output node. It
passed every boundary test and a property test against a model of
composition. The security review still broke it twice:

- **Forwarding.** When a component's root is itself a call site
  (`layout Card { Surface { Column { slot: children } } }`), `inline_at`
  loops at the same node, inlining one component per pass. Each pass carries
  everything built so far into the next as children. The node was charged
  once, and the carried children were not visited until the loop ended. A
  chain of 60 such components built 3,600 levels at one node, deep enough
  that the recursive helpers and `Drop` overflowed the stack. A wide
  variant built 307,000 nodes before the walk counted any.
- **Aliases.** `layout A { B }` adds a component and no depth. The binding
  walk recursed once per component, so its stack was bounded only by
  `max_components` (1,024), not by `max_depth`.

The model and the generator had the same blind spot as the code. Both
assumed that every component sits at a new level of the tree, so no test
ever produced either shape.

### The rule

When a limit is charged per unit of traversal, list every place where work
happens *without* a unit being charged: loops at one node, recursion that
does not advance the counted dimension, and anything built before it is
visited. Charge those places too, before the work is done:
- hold the mount chain to the depth limit;
- measure each substitution's result (a lower bound on the final subtree)
  and refuse it before splicing.

Generate test inputs from the full grammar of the shapes the code accepts,
not from the shapes the first fix had in mind. The property test now
generates forwarding components and random budgets, and its model expands
the tree literally instead of computing it with formulas that shared the
code's assumptions.
