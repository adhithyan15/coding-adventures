# frozen_string_literal: true

require "coding_adventures_test_bootstrap"
require "coding_adventures_argon2d"

module CodingAdventures
  module Argon2dTests
    extend CodingAdventures::TestBootstrap::Matchers

    TestBootstrap = CodingAdventures::TestBootstrap
    Matchers = TestBootstrap::Matchers
    A = CodingAdventures::Argon2d

    # ─── RFC 9106 §5.1 gold-standard vector ─────────────────────────────
    #
    #   password = 32 × 0x01
    #   salt     = 16 × 0x02
    #   key      =  8 × 0x03
    #   ad       = 12 × 0x04
    #   t=3, m=32, p=4, T=32
    #   tag      = 512b391b6f1162975371d30919734294 f868e3be3984f3c1a13a4db9fabe4acb
    RFC_PASSWORD = ("\x01".b * 32).freeze
    RFC_SALT = ("\x02".b * 16).freeze
    RFC_KEY = ("\x03".b * 8).freeze
    RFC_AD = ("\x04".b * 12).freeze
    RFC_EXPECTED_HEX = "512b391b6f1162975371d30919734294f868e3be3984f3c1a13a4db9fabe4acb"

    def self.build_suite
      suite = TestBootstrap::Harness::Suite.new

      suite.add("argon2d/rfc_9106_section_5_1_vector") do |_ctx|
        Matchers.verify do
          hex = A.argon2d_hex(RFC_PASSWORD, RFC_SALT, 3, 32, 4, 32,
            key: RFC_KEY, associated_data: RFC_AD)
          expect(hex).to_equal(RFC_EXPECTED_HEX)
        end
      end

      suite.add("argon2d/hex_matches_binary") do |_ctx|
        Matchers.verify do
          tag = A.argon2d(RFC_PASSWORD, RFC_SALT, 3, 32, 4, 32,
            key: RFC_KEY, associated_data: RFC_AD)
          hex = A.argon2d_hex(RFC_PASSWORD, RFC_SALT, 3, 32, 4, 32,
            key: RFC_KEY, associated_data: RFC_AD)
          expect(hex).to_equal(tag.unpack1("H*"))
        end
      end

      # ─── Validation ────────────────────────────────────────────────────

      suite.add("argon2d/rejects_short_salt") do |_ctx|
        Matchers.verify do
          expect(-> { A.argon2d("pw", "short", 1, 8, 1, 32) }).to_raise(ArgumentError)
        end
      end

      suite.add("argon2d/rejects_zero_time_cost") do |_ctx|
        Matchers.verify do
          expect(-> { A.argon2d("pw", "a" * 8, 0, 8, 1, 32) }).to_raise(ArgumentError)
        end
      end

      suite.add("argon2d/rejects_tag_length_under_4") do |_ctx|
        Matchers.verify do
          expect(-> { A.argon2d("pw", "a" * 8, 1, 8, 1, 3) }).to_raise(ArgumentError)
        end
      end

      suite.add("argon2d/rejects_memory_below_floor") do |_ctx|
        Matchers.verify do
          expect(-> { A.argon2d("pw", "a" * 8, 1, 7, 1, 32) }).to_raise(ArgumentError)
        end
      end

      suite.add("argon2d/rejects_zero_parallelism") do |_ctx|
        Matchers.verify do
          expect(-> { A.argon2d("pw", "a" * 8, 1, 8, 0, 32) }).to_raise(ArgumentError)
        end
      end

      suite.add("argon2d/rejects_unsupported_version") do |_ctx|
        Matchers.verify do
          expect(-> { A.argon2d("pw", "a" * 8, 1, 8, 1, 32, version: 0x10) }).to_raise(ArgumentError)
        end
      end

      # ─── Determinism and separation ────────────────────────────────────

      suite.add("argon2d/deterministic") do |_ctx|
        Matchers.verify do
          a = A.argon2d_hex("pw", "a" * 8, 1, 8, 1, 32)
          b = A.argon2d_hex("pw", "a" * 8, 1, 8, 1, 32)
          expect(b).to_equal(a)
        end
      end

      suite.add("argon2d/differs_on_password") do |_ctx|
        Matchers.verify do
          a = A.argon2d_hex("pw1", "a" * 8, 1, 8, 1, 32)
          b = A.argon2d_hex("pw2", "a" * 8, 1, 8, 1, 32)
          expect(b).not.to_equal(a)
        end
      end

      suite.add("argon2d/differs_on_salt") do |_ctx|
        Matchers.verify do
          a = A.argon2d_hex("pw", "a" * 8, 1, 8, 1, 32)
          b = A.argon2d_hex("pw", "b" * 8, 1, 8, 1, 32)
          expect(b).not.to_equal(a)
        end
      end

      suite.add("argon2d/key_binds") do |_ctx|
        Matchers.verify do
          a = A.argon2d_hex("pw", "a" * 8, 1, 8, 1, 32)
          b = A.argon2d_hex("pw", "a" * 8, 1, 8, 1, 32, key: "k1")
          c = A.argon2d_hex("pw", "a" * 8, 1, 8, 1, 32, key: "k2")
          expect(b).not.to_equal(a)
          expect(c).not.to_equal(b)
        end
      end

      suite.add("argon2d/ad_binds") do |_ctx|
        Matchers.verify do
          a = A.argon2d_hex("pw", "a" * 8, 1, 8, 1, 32)
          b = A.argon2d_hex("pw", "a" * 8, 1, 8, 1, 32, associated_data: "x")
          c = A.argon2d_hex("pw", "a" * 8, 1, 8, 1, 32, associated_data: "y")
          expect(b).not.to_equal(a)
          expect(c).not.to_equal(b)
        end
      end

      # ─── Tag length variants ───────────────────────────────────────────

      suite.add("argon2d/tag_length_4") do |_ctx|
        Matchers.verify do
          tag = A.argon2d("pw", "a" * 8, 1, 8, 1, 4)
          expect(tag.bytesize).to_equal(4)
        end
      end

      suite.add("argon2d/tag_length_16") do |_ctx|
        Matchers.verify do
          tag = A.argon2d("pw", "a" * 8, 1, 8, 1, 16)
          expect(tag.bytesize).to_equal(16)
        end
      end

      suite.add("argon2d/tag_length_65_crosses_h_prime_boundary") do |_ctx|
        Matchers.verify do
          tag = A.argon2d("pw", "a" * 8, 1, 8, 1, 65)
          expect(tag.bytesize).to_equal(65)
        end
      end

      suite.add("argon2d/tag_length_128") do |_ctx|
        Matchers.verify do
          tag = A.argon2d("pw", "a" * 8, 1, 8, 1, 128)
          expect(tag.bytesize).to_equal(128)
        end
      end

      # ─── Parallelism / passes ──────────────────────────────────────────

      suite.add("argon2d/multi_lane") do |_ctx|
        Matchers.verify do
          tag = A.argon2d("pw", "a" * 8, 1, 16, 2, 32)
          expect(tag.bytesize).to_equal(32)
        end
      end

      suite.add("argon2d/multi_pass") do |_ctx|
        Matchers.verify do
          a = A.argon2d_hex("pw", "a" * 8, 1, 8, 1, 32)
          b = A.argon2d_hex("pw", "a" * 8, 2, 8, 1, 32)
          expect(b).not.to_equal(a)
        end
      end

      suite
    end
  end
end

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::Argon2dTests.build_suite, ARGV))
