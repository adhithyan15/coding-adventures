# Vendored html5lib tokenizer tests

The `*.test` files and `LICENSE` in this directory are unmodified copies from
[`html5lib/html5lib-tests`](https://github.com/html5lib/html5lib-tests),
directory `tokenizer/`, commit `c5495c539ca8a79c3c5107f5f14010bcff9a35d5`
(MIT licence, see `LICENSE`). They are test data only: nothing links them into
the library.

`xmlViolation.test` is omitted; it describes optional XML-infoset coercion that
this lexer does not offer.

`expected-failures.txt` is ours. To refresh the upstream files, copy the new
versions over these, update the commit above, and reconcile the failure list in
the same change.
