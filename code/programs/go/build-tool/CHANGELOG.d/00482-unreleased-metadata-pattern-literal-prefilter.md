- Skip metadata-reference regex matching for source lines that contain none of
  the exact basename or directory markers already recognized by the path
  classifier. Existing patterns, comment rules, match ordering, and references
  remain unchanged.
- On a fixed Linux/amd64 checkout with Go 1.26.1 and `GOMAXPROCS=4`, the
  precompiled metadata-only validator test averaged 6.602s for the original
  scanner and 2.744s for the candidate (two runs per variant in A-B-A-B
  order). Graph-plus-steps
  export averaged 41.280s and 35.339s; the three-shard all-language plan
  averaged 40.965s and 33.184s (two runs per variant in A-B-B-A order for
  each export phase). All output bytes
  matched: 6,140 graph packages; 6,139 step and plan packages; 14,734 plan
  edges; three shards. A separate tracked-file differential checked 20,343
  candidates, including nil results, with no differing references. Timings
  include normal repository scanning and planning but exclude tool compilation
  and hosted CI queue/setup; they are not whole-CI latency claims.
  The A/B and byte-parity comparison used S12 code head `7e313c2` before the
  separately cherry-picked Windows bootstrap correction from PR #20463, which
  intentionally changes Windows package recipes and therefore export output.
  The measurements do not claim final-branch parity with that earlier control.
