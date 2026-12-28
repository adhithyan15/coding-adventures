## ADD BOUNDED INSTALLED ARTIFACT REPLAY

Add the `artifact replay --file FILE --sha256 DIGEST` command route with
pre-open digest syntax checks, the 32 KiB plus one sentinel input bound, and
stable canonical output for the three replay rows. Reuse the comparison
library's independent digest, schema and replay checks; preserve existing
synthetic, UCI, and measurement routes.
