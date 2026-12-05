# frozen_string_literal: true

module CodingAdventures
  module TestBootstrap
    # The TF01 Level 0 verdict core and closed 15-ID failure vocabulary
    # (TF01 sections 3 and 5.3).
    #
    # Pure functions: never raise on valid inputs, never print, and never read
    # configuration.  Every check returns an Outcome (`Pass` or `Fail`).
    module Verdict
      # The six Level 0 failure IDs defined by TF01 section 5.3.
      L0_FAILURE_IDS = %w[
        not-deep-equal
        no-error
        wrong-error
        panic
        corpus-mismatch
        corpus-malformed
      ].freeze

      # The complete closed 15-ID failure vocabulary across L0 (6), L2 PBT (4),
      # and Fuzz (5).
      REGISTERED_FAILURE_IDS = (
        L0_FAILURE_IDS +
        Pbt::FailureIds::ALL +
        Fuzz::FailureIds::ALL
      ).freeze

      # Exact string membership predicate over the closed vocabulary.
      # Rejects nil, Symbols, uppercase variants, trailing spaces, and forged
      # multiline strings.
      def self.registered_failure_id?(candidate)
        candidate.is_a?(String) && REGISTERED_FAILURE_IDS.include?(candidate)
      end

      # Result of a pure check or test body.
      class Outcome
        attr_reader :status, :failure_id, :message

        def initialize(status, failure_id = nil, message = nil)
          @status = status
          @failure_id = failure_id&.dup&.freeze
          @message = message&.dup&.freeze
          freeze
        end

        def pass? = @status == :pass

        def fail? = @status == :fail

        def ==(other)
          other.is_a?(Outcome) &&
            @status == other.status &&
            @failure_id == other.failure_id &&
            @message == other.message
        end

        def inspect
          pass? ? "#<Verdict::Outcome Pass>" : "#<Verdict::Outcome Fail #{@failure_id.inspect}>"
        end
      end

      PASS = Outcome.new(:pass).freeze

      def self.pass = PASS

      # Constructs a Fail verdict without suppressing unregistered IDs, so the
      # TAP serialization boundary in Harness::Suite stays tested directly.
      def self.fail(failure_id, message = "")
        raise TypeError, "failure_id must be a String, not #{failure_id.class}" unless failure_id.is_a?(String)
        raise TypeError, "message must be a String, not #{message.class}" unless message.is_a?(String)

        Outcome.new(:fail, failure_id, message)
      end

      # Compares two Tfv::Value trees under TF01 section 3.1 deep equality.
      def self.deep_equal(actual, expected)
        if Tfv.values_equal?(actual, expected)
          PASS
        else
          fail("not-deep-equal", "expected #{Tfv.encode(expected)}, got #{Tfv.encode(actual)}")
        end
      end

      # Checks whether the raised semantic error ID (`nil` or String) matches
      # `expected_id` (TF01 section 3.2).
      def self.error_is(raised, expected_id)
        raise TypeError, "expected_id must be a String, not #{expected_id.class}" unless expected_id.is_a?(String)
        unless raised.nil? || raised.is_a?(String)
          raise TypeError, "raised must be nil or a String, not #{raised.class}"
        end

        if raised.nil?
          fail("no-error", "expected error #{expected_id.inspect}, none raised")
        elsif raised == expected_id
          PASS
        else
          fail("wrong-error", "expected error #{expected_id.inspect}, got #{raised.inspect}")
        end
      end
    end
  end
end
