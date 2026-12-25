- **Worked examples are now run by a test.** `adj-lang-cli`'s `stdlib_query_examples_e2e` runs every
  `*.query.adj` under this tree and `adj-formula-stdlib`, and compares the answers with a
  `query-expectations.tsv` in each. No example errored or gave a wrong answer. Two stale comments
  were corrected (`chemistry/acids-bases`, `physics/magnet-poles`).
  The CLI keeps only the latest value per formula name (#22612), so the 37 C question moved from
  `adj-formula-stdlib/metrology/temperature.query.adj` to `temperature-body.query.adj`.
