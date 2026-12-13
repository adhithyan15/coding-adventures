---
category: Testing & coverage
---

# Fixed command controls should compare the complete argv

The bundled LLVM merger test sliced the expected source arguments after six
prefix arguments, but the actual command had five. It therefore dropped the
first valid profile in the assertion and failed despite the command listing
all ten intended paths.

Compare the full fixed executable, flags, ordered inputs and output arguments
against an independently written tuple. A magic slice offset can obscure a
missing first input or shifted flag. Keep the alias-exclusion assertion too;
do not change a correct production vector to satisfy a mistaken test offset.
