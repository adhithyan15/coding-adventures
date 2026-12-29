# frozen_string_literal: true

# Run by GrammarGuard in its own process: `grammar_guard_probe.rb MODE`.
#
#   fresh       GT does not exist: the grammar file defines it.
#   predefined  GT already names something else: the file must keep it.

require "coverage"
require "json"
require "coding_adventures_grammar_tools"
require_relative "grammar_guard"

GRAMMAR = File.expand_path("../../lib/coding_adventures/css_parser/_grammar.rb", __dir__)

# A stand-in for GT that records which names the grammar file asks it for.
module Sentinel
  ASKED = []

  def self.const_missing(name)
    ASKED << name.to_s
    CodingAdventures::GrammarTools.const_get(name)
  end
end

mode = ARGV.fetch(0)
GT = Sentinel if mode == "predefined"

Coverage.start(lines: true, branches: true)
require GRAMMAR

expected = mode == "predefined" ? Sentinel : CodingAdventures::GrammarTools
puts JSON.generate(
  "kept" => GT.equal?(expected),
  "asked" => Sentinel::ASKED.uniq,
  "built" => PARSER_GRAMMAR.class.name,
  "path" => GRAMMAR,
  "coverage" => GrammarGuard.flatten(Coverage.result.fetch(GRAMMAR))
)
