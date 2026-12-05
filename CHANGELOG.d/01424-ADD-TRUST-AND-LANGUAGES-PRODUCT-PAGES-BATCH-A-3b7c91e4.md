### Add six product pages to the products site (batch A)

- New `data/<slug>.product` records for `warrant`, `proof-kernel`,
  `capability-security`, `lang-platform`, `grammar-engine` and `twig`, each
  written from PF00 and the repository, with commands that were run and
  non-empty limitations.
- `proof-kernel` carries no `Kernel-checked` badge: the site's claims lint
  refuses it until a claim-chain lint exists, so the Nat equalities are badged
  `Tested`.
