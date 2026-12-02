# frozen_string_literal: true

require_relative "lib/coding_adventures/test_bootstrap/version"

Gem::Specification.new do |spec|
  spec.name = "coding_adventures_test_bootstrap"
  spec.version = CodingAdventures::TestBootstrap::VERSION
  spec.authors = ["Adhithya Rajasekaran"]
  spec.summary = "TF01 L0 bootstrap harness, L1 matchers, L2 PBT engine (VER05h), and coverage-guided fuzz engine (VER06i)"
  spec.description = "Zero-dependency TF01 Level 0 bootstrap harness (TFV v1 AST/parser/encoder, " \
                     "canonical IEEE-754 bit equality, SplitMix64/FNV-1a deterministic ordering, " \
                     "closed 15-ID failure vocabulary, TAP v14 Suite/Ctx runner, Level 1 " \
                     "expectation matchers, and test-bootstrap-v1 self-corpus runner), plus the " \
                     "Level 2 property-based testing engine (VER05h) and coverage-guided fuzz " \
                     "engine (VER06i). Zero runtime dependencies."
  spec.homepage = "https://github.com/adhithyan15/coding-adventures"
  spec.license = "MIT"
  spec.required_ruby_version = ">= 3.2.0"
  spec.files = Dir["lib/**/*.rb", "exe/*", "README.md", "CHANGELOG.d/*.md"]
  spec.bindir = "exe"
  spec.executables = ["self_corpus_runner"]
  spec.require_paths = ["lib"]
  spec.metadata = {
    "source_code_uri" => "https://github.com/adhithyan15/coding-adventures",
    "rubygems_mfa_required" => "true"
  }

  spec.add_development_dependency "minitest", "~> 5.0"
  spec.add_development_dependency "simplecov", "~> 0.22"
  spec.add_development_dependency "rake", "~> 13.0"
  spec.add_development_dependency "standard", "~> 1.0"
end
