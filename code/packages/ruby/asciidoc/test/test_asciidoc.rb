# frozen_string_literal: true

require_relative "test_helper"

# Tests for CodingAdventures::Asciidoc pipeline package.
# Verifies the full AsciiDoc -> HTML round-trip.
module CodingAdventures
  module AsciidocTests
    extend CodingAdventures::TestBootstrap::Matchers

    TestBootstrap = CodingAdventures::TestBootstrap
    Matchers = TestBootstrap::Matchers

    def self.to_html(text)
      CodingAdventures::Asciidoc.to_html(text)
    end

    def self.build_suite
      suite = TestBootstrap::Harness::Suite.new

      # ── Headings ─────────────────────────────────────────────────────────────

      suite.add("asciidoc/h1") do |_ctx|
        Matchers.verify { expect(to_html("= Hello\n")).to_contain("<h1>Hello</h1>") }
      end

      suite.add("asciidoc/h2") do |_ctx|
        Matchers.verify { expect(to_html("== Section\n")).to_contain("<h2>Section</h2>") }
      end

      suite.add("asciidoc/h3") do |_ctx|
        Matchers.verify { expect(to_html("=== Sub\n")).to_contain("<h3>Sub</h3>") }
      end

      # ── Paragraphs ───────────────────────────────────────────────────────────

      suite.add("asciidoc/simple_paragraph") do |_ctx|
        Matchers.verify { expect(to_html("World\n")).to_contain("<p>World</p>") }
      end

      suite.add("asciidoc/heading_and_paragraph") do |_ctx|
        Matchers.verify do
          html = to_html("= Title\n\nBody.\n")
          expect(html).to_contain("<h1>Title</h1>")
          expect(html).to_contain("<p>Body.</p>")
        end
      end

      # ── Inline markup ────────────────────────────────────────────────────────

      suite.add("asciidoc/strong_markup") do |_ctx|
        Matchers.verify { expect(to_html("*bold*\n")).to_contain("<strong>bold</strong>") }
      end

      suite.add("asciidoc/emphasis_markup") do |_ctx|
        Matchers.verify { expect(to_html("_italic_\n")).to_contain("<em>italic</em>") }
      end

      suite.add("asciidoc/code_span") do |_ctx|
        Matchers.verify { expect(to_html("`code`\n")).to_contain("<code>code</code>") }
      end

      # ── Code blocks ──────────────────────────────────────────────────────────

      suite.add("asciidoc/code_block_no_lang") do |_ctx|
        Matchers.verify do
          html = to_html("----\nint x = 1;\n----\n")
          expect(html).to_contain("<pre>")
          expect(html).to_contain("int x = 1;")
        end
      end

      suite.add("asciidoc/code_block_with_lang") do |_ctx|
        Matchers.verify do
          html = to_html("[source,python]\n----\nprint('hi')\n----\n")
          expect(html).to_contain("python")
        end
      end

      # ── Lists ────────────────────────────────────────────────────────────────

      suite.add("asciidoc/unordered_list") do |_ctx|
        Matchers.verify do
          html = to_html("* one\n* two\n")
          expect(html).to_contain("<ul>")
          expect(html).to_contain("one")
          expect(html).to_contain("two")
        end
      end

      suite.add("asciidoc/ordered_list") do |_ctx|
        Matchers.verify do
          html = to_html(". first\n. second\n")
          expect(html).to_contain("<ol>")
          expect(html).to_contain("first")
        end
      end

      # ── Blockquote ───────────────────────────────────────────────────────────

      suite.add("asciidoc/quote_block") do |_ctx|
        Matchers.verify do
          html = to_html("____\nA quote.\n____\n")
          expect(html).to_contain("<blockquote>")
          expect(html).to_contain("A quote.")
        end
      end

      # ── Thematic break ───────────────────────────────────────────────────────

      suite.add("asciidoc/thematic_break") do |_ctx|
        Matchers.verify { expect(to_html("'''\n")).to_contain("<hr") }
      end

      # ── Links ────────────────────────────────────────────────────────────────

      suite.add("asciidoc/link_macro") do |_ctx|
        Matchers.verify do
          html = to_html("link:https://example.com[Click here]\n")
          expect(html).to_contain('href="https://example.com"')
          expect(html).to_contain("Click here")
        end
      end

      suite.add("asciidoc/bare_url") do |_ctx|
        Matchers.verify { expect(to_html("https://example.com\n")).to_contain("https://example.com") }
      end

      # ── Empty / comments ─────────────────────────────────────────────────────

      suite.add("asciidoc/empty_input") do |_ctx|
        Matchers.verify do
          html = to_html("")
          expect(html.empty? || html.strip.empty?).to_be_truthy
        end
      end

      suite.add("asciidoc/comment_only") do |_ctx|
        Matchers.verify do
          expect(to_html("// comment\n")).not.to_contain("<p>")
        end
      end

      suite
    end
  end
end

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::AsciidocTests.build_suite, ARGV))
