# frozen_string_literal: true

# Entry point for `coding_adventures_test_bootstrap`:
# - TF01 Level 0 bootstrap harness, TFV v1 AST/parser/encoder, TAP v14 runner,
#   Level 1 matchers, and the test-bootstrap-v1 self-corpus evaluator (TF01i)
# - Level 2 property-based testing engine (VER05h)
# - Coverage-guided fuzz engine (VER06i)
#
# Require order matters (dependencies before the files that use them):
# version/safe/PRNG and Canon first, then TFV AST/codec/validator, then L0
# verdict/harness/matchers/self_corpus, then PBT, then Fuzz.
require_relative "coding_adventures/test_bootstrap/version"
require_relative "coding_adventures/test_bootstrap/safe"
require_relative "coding_adventures/test_bootstrap/prng/splitmix64"
require_relative "coding_adventures/test_bootstrap/corpus_json/clip"
require_relative "coding_adventures/test_bootstrap/corpus_json/canon"
require_relative "coding_adventures/test_bootstrap/corpus_json/strict_json"
require_relative "coding_adventures/test_bootstrap/corpus_json/values"

require_relative "coding_adventures/test_bootstrap/tfv/value"
require_relative "coding_adventures/test_bootstrap/tfv/codec"
require_relative "coding_adventures/test_bootstrap/tfv/validator"

require_relative "coding_adventures/test_bootstrap/pbt/limits"
require_relative "coding_adventures/test_bootstrap/pbt/hooks"
require_relative "coding_adventures/test_bootstrap/pbt/failure_ids"
require_relative "coding_adventures/test_bootstrap/pbt/shrink_budget"
require_relative "coding_adventures/test_bootstrap/pbt/gen"
require_relative "coding_adventures/test_bootstrap/pbt/shrink"
require_relative "coding_adventures/test_bootstrap/pbt/gens"
require_relative "coding_adventures/test_bootstrap/pbt/runner"
require_relative "coding_adventures/test_bootstrap/pbt/corpus"

require_relative "coding_adventures/test_bootstrap/fuzz/limits"
require_relative "coding_adventures/test_bootstrap/fuzz/failure_ids"
require_relative "coding_adventures/test_bootstrap/fuzz/mutate"
require_relative "coding_adventures/test_bootstrap/fuzz/bitmap"
require_relative "coding_adventures/test_bootstrap/fuzz/signature"
require_relative "coding_adventures/test_bootstrap/fuzz/outcome"
require_relative "coding_adventures/test_bootstrap/fuzz/options"
require_relative "coding_adventures/test_bootstrap/fuzz/handle"
require_relative "coding_adventures/test_bootstrap/fuzz/report"
require_relative "coding_adventures/test_bootstrap/fuzz/coverage_source"
require_relative "coding_adventures/test_bootstrap/fuzz/engine"
require_relative "coding_adventures/test_bootstrap/fuzz/hooks"
require_relative "coding_adventures/test_bootstrap/fuzz/corpus"

require_relative "coding_adventures/test_bootstrap/verdict"
require_relative "coding_adventures/test_bootstrap/harness"
require_relative "coding_adventures/test_bootstrap/matchers"
require_relative "coding_adventures/test_bootstrap/self_corpus"
