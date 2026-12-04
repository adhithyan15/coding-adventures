# frozen_string_literal: true

require "coding_adventures_test_bootstrap"
require "coding_adventures_argon2id"

module CodingAdventures
  module Argon2idTests
    extend CodingAdventures::TestBootstrap::Matchers

    TestBootstrap = CodingAdventures::TestBootstrap
    Matchers = TestBootstrap::Matchers
    A = CodingAdventures::Argon2id

    # RFC 9106 §5.3 gold-standard vector.
    RFC_PASSWORD = ("\x01".b * 32).freeze
    RFC_SALT = ("\x02".b * 16).freeze
    RFC_KEY = ("\x03".b * 8).freeze
    RFC_AD = ("\x04".b * 12).freeze
    RFC_EXPECTED_HEX = "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"

    def self.build_suite
      suite = TestBootstrap::Harness::Suite.new

      suite.add("argon2id/rfc_9106_section_5_3_vector") do |_ctx|
        Matchers.verify do
          hex = A.argon2id_hex(RFC_PASSWORD, RFC_SALT, 3, 32, 4, 32,
            key: RFC_KEY, associated_data: RFC_AD)
          expect(hex).to_equal(RFC_EXPECTED_HEX)
        end
      end

      suite.add("argon2id/hex_matches_binary") do |_ctx|
        Matchers.verify do
          tag = A.argon2id(RFC_PASSWORD, RFC_SALT, 3, 32, 4, 32,
            key: RFC_KEY, associated_data: RFC_AD)
          hex = A.argon2id_hex(RFC_PASSWORD, RFC_SALT, 3, 32, 4, 32,
            key: RFC_KEY, associated_data: RFC_AD)
          expect(hex).to_equal(tag.unpack1("H*"))
        end
      end

      suite.add("argon2id/rejects_short_salt") do |_ctx|
        Matchers.verify do
          expect(-> { A.argon2id("pw", "short", 1, 8, 1, 32) }).to_raise(ArgumentError)
        end
      end

      suite.add("argon2id/rejects_zero_time_cost") do |_ctx|
        Matchers.verify do
          expect(-> { A.argon2id("pw", "a" * 8, 0, 8, 1, 32) }).to_raise(ArgumentError)
        end
      end

      suite.add("argon2id/rejects_tag_length_under_4") do |_ctx|
        Matchers.verify do
          expect(-> { A.argon2id("pw", "a" * 8, 1, 8, 1, 3) }).to_raise(ArgumentError)
        end
      end

      suite.add("argon2id/rejects_memory_below_floor") do |_ctx|
        Matchers.verify do
          expect(-> { A.argon2id("pw", "a" * 8, 1, 7, 1, 32) }).to_raise(ArgumentError)
        end
      end

      suite.add("argon2id/rejects_zero_parallelism") do |_ctx|
        Matchers.verify do
          expect(-> { A.argon2id("pw", "a" * 8, 1, 8, 0, 32) }).to_raise(ArgumentError)
        end
      end

      suite.add("argon2id/rejects_unsupported_version") do |_ctx|
        Matchers.verify do
          expect(-> { A.argon2id("pw", "a" * 8, 1, 8, 1, 32, version: 0x10) }).to_raise(ArgumentError)
        end
      end

      suite.add("argon2id/deterministic") do |_ctx|
        Matchers.verify do
          expect(A.argon2id_hex("pw", "a" * 8, 1, 8, 1, 32)).to_equal(
            A.argon2id_hex("pw", "a" * 8, 1, 8, 1, 32)
          )
        end
      end

      suite.add("argon2id/differs_on_password") do |_ctx|
        Matchers.verify do
          expect(A.argon2id_hex("pw2", "a" * 8, 1, 8, 1, 32)).not.to_equal(
            A.argon2id_hex("pw1", "a" * 8, 1, 8, 1, 32)
          )
        end
      end

      suite.add("argon2id/differs_on_salt") do |_ctx|
        Matchers.verify do
          expect(A.argon2id_hex("pw", "b" * 8, 1, 8, 1, 32)).not.to_equal(
            A.argon2id_hex("pw", "a" * 8, 1, 8, 1, 32)
          )
        end
      end

      suite.add("argon2id/key_binds") do |_ctx|
        Matchers.verify do
          a = A.argon2id_hex("pw", "a" * 8, 1, 8, 1, 32)
          b = A.argon2id_hex("pw", "a" * 8, 1, 8, 1, 32, key: "k1")
          c = A.argon2id_hex("pw", "a" * 8, 1, 8, 1, 32, key: "k2")
          expect(b).not.to_equal(a)
          expect(c).not.to_equal(b)
        end
      end

      suite.add("argon2id/ad_binds") do |_ctx|
        Matchers.verify do
          a = A.argon2id_hex("pw", "a" * 8, 1, 8, 1, 32)
          b = A.argon2id_hex("pw", "a" * 8, 1, 8, 1, 32, associated_data: "x")
          c = A.argon2id_hex("pw", "a" * 8, 1, 8, 1, 32, associated_data: "y")
          expect(b).not.to_equal(a)
          expect(c).not.to_equal(b)
        end
      end

      suite.add("argon2id/tag_length_4") do |_ctx|
        Matchers.verify do
          expect(A.argon2id("pw", "a" * 8, 1, 8, 1, 4).bytesize).to_equal(4)
        end
      end

      suite.add("argon2id/tag_length_16") do |_ctx|
        Matchers.verify do
          expect(A.argon2id("pw", "a" * 8, 1, 8, 1, 16).bytesize).to_equal(16)
        end
      end

      suite.add("argon2id/tag_length_65_crosses_h_prime_boundary") do |_ctx|
        Matchers.verify do
          expect(A.argon2id("pw", "a" * 8, 1, 8, 1, 65).bytesize).to_equal(65)
        end
      end

      suite.add("argon2id/tag_length_128") do |_ctx|
        Matchers.verify do
          expect(A.argon2id("pw", "a" * 8, 1, 8, 1, 128).bytesize).to_equal(128)
        end
      end

      suite.add("argon2id/multi_lane") do |_ctx|
        Matchers.verify do
          expect(A.argon2id("pw", "a" * 8, 1, 16, 2, 32).bytesize).to_equal(32)
        end
      end

      suite.add("argon2id/multi_pass") do |_ctx|
        Matchers.verify do
          expect(A.argon2id_hex("pw", "a" * 8, 2, 8, 1, 32)).not.to_equal(
            A.argon2id_hex("pw", "a" * 8, 1, 8, 1, 32)
          )
        end
      end

      suite
    end
  end
end

exit(CodingAdventures::TestBootstrap::Harness.run_main(CodingAdventures::Argon2idTests.build_suite, ARGV))
