# frozen_string_literal: true

# Weakness classes of code/specs/css_lexer-ruby.hardening.json that had no
# test of their own; the others are in test_css_redos.rb and
# test_css_input_validation.rb.

require "minitest/autorun"
require "coding_adventures_css_lexer"

class TestCssLexerCwe < Minitest::Test
  SHEET = "\uFEFF@media screen { a.\u00e9 { c: \"d\" url(e) \\31 x /* f */ U+26 } }"

  # Every prefix and every single-byte change either tokenizes or raises the
  # lexer's own error; nothing else escapes.
  def test_cwe_248_nothing_but_lexer_errors_leave_the_lexer
    bytes = SHEET.b
    cases = (0..bytes.bytesize).map { |length| bytes.byteslice(0, length) }
    (0...bytes.bytesize).each do |at|
      ["\0", "\"", "\\", "/", "(", "\x80"].each do |value|
        mutated = bytes.dup
        mutated.setbyte(at, value.getbyte(0))
        cases << mutated
      end
    end
    cases.each do |source|
      CodingAdventures::CssLexer.tokenize(source)
    rescue CodingAdventures::Lexer::LexerError
      next
    end
  end
end
