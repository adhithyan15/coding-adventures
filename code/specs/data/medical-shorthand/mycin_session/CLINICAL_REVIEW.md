# A focused review packet for the MYCIN research demonstrator

Start with the [completed CPU experiment](../evidence/source-million-v1/README.md)
and its saved [meningitis](../evidence/source-million-v1/native/meningitis/report.json)
and [bacteremia](../evidence/source-million-v1/native/bacteremia/report.json)
reports. The selected 233,875-parameter reader was adapted on 384,000 distinct
examples drawn from a million-note corpus. Its grounded synthetic joint F1 was
91.42%; that is not measured clinical accuracy. These are synthetic development
controls, not patient cases. The earlier `evidence/mycin-session-v1` remains the
parent baseline. Reviewers need not label the synthetic training corpus.

The [error analysis](../evidence/source-million-v1/validation/error-analysis.json)
contains fifteen actual remaining failures with intended and predicted frames.
A focused review can flag ambiguity in those intended labels separately from
reader errors, then assess the draft knowledge below. Byte-valid evidence can
still have an incorrect kind, polarity, subject or time. Optional clause rereading
also regressed thirty otherwise exact held-out notes and stays off by default.

The review should assess the **draft knowledge separately from the reader**:

- Do the meningitis priors, LR values and measurement thresholds apply to the
  intended adult population? The inherited priors include a pediatric source;
  adult applicability has not been established. Correlated CSF measurements
  and the illustrative interaction need a defensible statistical model.
- Does the organism hypothesis set, its evidence weighting and the inherited
  leader/share coverage heuristic preserve the relevant differential?
- Are the captured formulary coverage edges, combination requirements,
  exclusions and resistance defeats clinically sound and current? The legacy
  gate corrected one single-agent coverage claim; its accepted labels still
  require independent review. Exact dose magnitudes are illustrative and are
  not proposed as a clinical dosing tool.
- Do displayed follow-up questions ask for useful reported information? Their
  ranking is model sensitivity, not expected utility or advice to order tests.

For each issue, reference the saved program, source snapshot SHA-256 and exact
clause/span, explain the correction and its applicable population, and identify
a citable source. A corrected rulebook can then be published as a new asset
and replayed over the same saved interpretations without retraining the reader.
An incorrect interpretation instead needs an explicit source correction and
future reader examples. This separation is the proposed correction-cost benefit.

A paper claiming medical accuracy additionally needs independently adjudicated
real text and a frozen comparison against frontier models on the same inputs,
with extraction errors, abstentions and end-to-end errors reported separately.
The current [study protocol](../PAPER_PROTOCOL.md) describes that prospective
stage. The engineering evidence alone does not establish clinical usefulness.
