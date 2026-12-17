# Changelog -- ADJ107 VAERS onset evidence

## phase 0: spec (2026-12-17)

* README.md: question; data source, terms and manual acquisition (the site's CDN refuses
  automated requests; no workaround); MedDRA caveat; privacy and commit policy (no
  narrative text, IDs or per-report labels committed); 2019 feasibility counts (provisional,
  script digests pinned); `onset_interval` labels verified against `NUMDAYS` with an
  onset-context filter from a 30-label audit; pre-registered 200-label precision gate;
  grouped, salted split; arms (extractor, rule baseline, Qwen3-8B, Phi-4-mini, majority);
  LLM cost budget; metrics, success criteria and freeze; phases.
