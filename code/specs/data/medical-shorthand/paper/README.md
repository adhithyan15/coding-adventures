# First technical report, v0.1

**Author:** Adhithya Rajasekaran, Independent Researcher.

The [editable manuscript](TECHNICAL_REPORT_V0_1.md) and [PDF](TECHNICAL_REPORT_V0_1.pdf) document the
implemented CPU prototype and measured synthetic experiment. They also record
the proposed direction: named CPU specialist models loaded on demand, private
local adaptation and query-specific data minimization. Those proposals are not
presented as implemented or experimentally validated features.

The PDF was rebuilt on 22 December 2026 from the manuscript with pandoc and
XeLaTeX after the author asked to drop the "Author-review draft" label before
external deposit. The same revision defines ADJ, case epochs and content-addressed
storage (CAS) at first use and adds a pinned reference to the ADJ00 framework
specification; no results or claims changed. The earlier
seven-page ReportLab rendering is superseded, and its hash is kept in
BUILD_RECORD.json. No application or standard-CI dependency is added. Its source/PDF correspondence and visual checks
are recorded in PDF_VALIDATION.json; checksums are in REPORT_MANIFEST.json.

The deployment goals are GPU independence, reduced GPU infrastructure expense
at scale, data locality and auditable updates. The report does not claim that
local operation establishes HIPAA/GDPR compliance, that omitting identifiers
prevents memorization, or that CPU deployment is cheaper than a matched GPU
service without measuring complete workloads.

## What this release records

| Status | Scope |
| --- | --- |
| Measured | One 233,875-parameter reader, bounded synthetic extraction, CPU training/inference and native rule execution/replay |
| Demonstrated | A supplied answer and an existing immutable rule revision with zero new reader calls |
| Proposed | Scanner-selected specialty readers residing on disk and operating on CPU |
| Proposed | Private clinician-owned training and learning to exclude irrelevant identifiers |
| Not established | Independent clinical accuracy, frontier parity, lower cost at scale, generality across regulated work or regulatory compliance |

## Public record and subsequent publication

The public PR and this report provide a dated record of the disclosed work.
Releasing data or source earlier does not automatically establish scientific
novelty, exclusive ownership of a broad idea, peer-review acceptance or priority
over relevant prior work. A precise report with versioned artifacts makes the
claimed contribution easier to assess and cite.

The author removed the draft label and deposited v0.1 on Zenodo on 22 December
2026 under CC BY 4.0: [doi:10.5281/zenodo.25544473](https://doi.org/10.5281/zenodo.25544473).
The deposited PDF and manuscript are byte-identical to the files here (see
REPORT_MANIFEST.json). The deposit is not peer reviewed, and no arXiv preprint
has been submitted. The report includes an AI-assistance disclosure and explicit
separation of measured findings from future ideas.

After review, a persistent archive can receive the approved report and a focused
reproduction bundle; avoid implicitly archiving an unrelated entire monorepo.
[GitHub's citation guidance](https://docs.github.com/en/repositories/archiving-a-github-repository/referencing-and-citing-content)
describes Zenodo DOI integration. An arXiv preprint is another dissemination
route; [category endorsement requirements](https://info.arxiv.org/help/endorsement.html)
may apply. Endorsement is separate from peer review. An institutional affiliation
is not invented or implied by this report.

Later versions can add prospective clinical evaluation, realistic parser/LLM
baselines, multiple seeds, routing studies, local-privacy validation and complete
CPU/GPU economic comparisons. Preserve v0.1 and cite changes rather than rewriting
the original evidence or implying those later studies were already performed.
