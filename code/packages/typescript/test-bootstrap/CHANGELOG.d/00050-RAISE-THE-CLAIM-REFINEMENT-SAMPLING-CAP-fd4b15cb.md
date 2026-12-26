### Raise the claim refinement sampling cap

- Raised the claim-refinement rejection-sampling cap in `src/warrant.ts` from 100 to 1000 attempts: `len(a) == len(b)` over two independent `Bytes` binders is accepted ~1 time in 33, so `select_picks` failed deterministically with "Generator filter exhausted". Mirrors the same fix in `warrant-compiler`.
