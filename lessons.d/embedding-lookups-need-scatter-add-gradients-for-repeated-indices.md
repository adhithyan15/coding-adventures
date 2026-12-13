---
category: Python
---

# Embedding lookups need scatter-add gradients for repeated indices

The embedding lookup returned correct forward values, but it built the result
from a plain Python list. That discarded the autograd edge to the trainable
table, so a real `Sequential.fit()` failed when the loss called `backward()`.

An embedding lookup is a gather in the forward pass and a scatter-add in the
backward pass. Save an immutable snapshot of validated row IDs for the reverse
pass; for each lookup position, add its gradient into that row. Assignment is
wrong when an ID occurs more than once, because later contributions overwrite
earlier ones. Return a dense zero-filled table gradient when a row is unused,
and return no gradient for the discrete IDs.

Test the public training route as well as isolated derivatives. Include
repeated IDs, empty and higher-rank inputs, input mutation between forward and
backward, finite-difference checks, generated cases, and a last-write mutant
that must fail. Preserve the layer's shape contract: append the embedding
width to the full input shape. A small formal model can describe row
contributions, but it does not establish that Python source is bound to that
model.
