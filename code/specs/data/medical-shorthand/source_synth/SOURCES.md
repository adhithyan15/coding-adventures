# Checked source availability and use in this experiment

This survey checks primary project/license information, not the medical validity
of generated labels. Exact selected snapshots and article attribution are in
`basis/registry.json`; their hashes are part of the generation identity.

| Source | Observed terms/access | Actual use |
|---|---|---|
| [medspaCy English context rules](https://github.com/medspacy/medspacy/blob/master/resources/en/context_rules.json) | MIT license | Selected forward negation/possibility/history cues inform the controlled renderer; 102-rule source snapshot retained. |
| [Synthea text exporter](https://github.com/synthetichealth/synthea/blob/master/src/main/java/org/mitre/synthea/export/TextExporter.java) | Apache-2.0 code; upstream NOTICE also retained | Formatting reference only. No Synthea patient corpus, clinical modules, terminology tables or dependency JARs are imported. |
| [PMC Open Access Subset](https://pmc.ncbi.nlm.nih.gov/tools/openftlist/) | Article-specific licenses; open access alone is insufficient | Twelve previously approved TRAIN articles with CC BY 2.0/3.0/4.0 evidence provide 35 observed wording anchors. Their canonical snapshots, transformation provenance and attribution remain attached. |
| [MedMentions](https://github.com/chanzuckerberg/MedMentions) | README releases the dataset under CC0 | Potential future entity-annotation source; not ingested into this 58-concept MYCIN experiment. No UMLS mapping import is claimed. |
| [RxNorm](https://www.nlm.nih.gov/research/umls/rxnorm/docs/termsofservice.html) | Full releases contain government and proprietary terminology and require UMLS licensing | No full-release import. NLM-generated subsets could be evaluated separately for a later medication vocabulary. |
| [MIMIC-IV](https://physionet.org/content/mimiciv/3.1/) | Credentialing and a signed data-use agreement required | No clinical records downloaded or incorporated. |

The PMC articles were already exposed to earlier training. They cannot become
blind clinical tests by renaming or paraphrasing their contents. Legacy
validation/test articles are excluded. This source bank supplies language/style,
not clinical rulebooks, verified case interpretations or independent labels.

Synthea's complete upstream NOTICE describes additional components and
terminologies of the full project. Those components are not in this snapshot;
the notice is retained as supplied in `SYNTHEA_NOTICE.txt`. Redistributing this
source bank or the complete corpus package must retain that notice, both
upstream license files, and the per-article attribution/license registry.

Generated notes are assistant-authored intended examples. Linguistic cues can
be context dependent, so even a structurally consistent intended label is not
physician-adjudicated clinical gold. Real-text evaluation and clinical review
remain separate prospective work.
