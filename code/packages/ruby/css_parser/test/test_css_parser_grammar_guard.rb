# frozen_string_literal: true

require "minitest/autorun"
require_relative "support/grammar_guard"

# The compiled grammar defines the short name `GT` only if nobody else has:
# several compiled grammars are loaded into one process, and whoever owns the
# name keeps it.
class TestCssParserGrammarGuard < Minitest::Test
  def test_an_existing_constant_is_kept_and_used
    report = GrammarGuard.run("predefined")
    assert report["kept"], "GT was replaced"
    assert_includes report["asked"], "ParserGrammar"
    assert_equal "CodingAdventures::GrammarTools::ParserGrammar", report["built"]
    refute_includes report["warnings"], "already initialized constant"
  end

  def test_the_constant_is_defined_when_absent
    report = GrammarGuard.run("fresh")
    assert report["kept"], "GT is not GrammarTools"
    assert_empty report["asked"]
    assert_equal "CodingAdventures::GrammarTools::ParserGrammar", report["built"]
  end
end
