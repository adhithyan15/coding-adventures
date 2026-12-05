# frozen_string_literal: true

module CodingAdventures
  module TestBootstrap
    # Level 1 assertion and expectation helpers built on TF01 canonical deep
    # equality (`expect(actual).to_equal(expected)`), with `.not` negation and
    # zero third-party dependencies.
    module Matchers
      class ExpectationError < StandardError; end

      # Fluent expectation wrapper around an observed value.
      class Expectation
        def initialize(actual, negated: false)
          @actual = actual
          @negated = negated
        end

        def not
          Expectation.new(@actual, negated: !@negated)
        end

        def to_be(expected)
          check(@actual.equal?(expected), "expected #{describe(@actual)} to be #{describe(expected)}")
        end

        def to_equal(expected)
          check(Matchers.deep_equal_ruby?(@actual, expected), "expected #{describe(@actual)} to equal #{describe(expected)}")
        end

        def to_be_truthy
          check(!!@actual, "expected #{describe(@actual)} to be truthy")
        end

        def to_be_falsy
          check(!@actual, "expected #{describe(@actual)} to be falsy")
        end

        def to_be_nil
          check(@actual.nil?, "expected #{describe(@actual)} to be nil")
        end

        def to_be_nan
          check(@actual.is_a?(Float) && @actual.nan?, "expected #{describe(@actual)} to be NaN")
        end

        def to_be_a(klass)
          raise TypeError, "to_be_a expects a Module or Class, not #{klass.class}" unless klass.is_a?(Module)

          check(@actual.is_a?(klass), "expected #{describe(@actual)} to be a #{klass}")
        end

        def to_be_instance_of(klass)
          raise TypeError, "to_be_instance_of expects a Class, not #{klass.class}" unless klass.is_a?(Class)

          check(@actual.instance_of?(klass), "expected #{describe(@actual)} to be an instance of #{klass}")
        end

        def to_be_greater_than(bound)
          check(@actual > bound, "expected #{describe(@actual)} > #{describe(bound)}")
        end

        def to_be_greater_than_or_equal(bound)
          check(@actual >= bound, "expected #{describe(@actual)} >= #{describe(bound)}")
        end

        def to_be_less_than(bound)
          check(@actual < bound, "expected #{describe(@actual)} < #{describe(bound)}")
        end

        def to_be_less_than_or_equal(bound)
          check(@actual <= bound, "expected #{describe(@actual)} <= #{describe(bound)}")
        end

        def to_be_close_to(expected, precision = 2)
          tolerance = (10.0**-precision) / 2.0
          passed = @actual.is_a?(Numeric) && expected.is_a?(Numeric) &&
            !(@actual.respond_to?(:nan?) && @actual.nan?) &&
            !(expected.respond_to?(:nan?) && expected.nan?) &&
            (@actual - expected).abs < tolerance
          check(passed, "expected #{describe(@actual)} to be close to #{describe(expected)} within #{tolerance}")
        end

        def to_contain(item)
          passed =
            if @actual.is_a?(String) && item.is_a?(String)
              @actual.encoding == item.encoding && @actual.include?(item)
            elsif @actual.is_a?(Hash)
              @actual.keys.any? { |k| Matchers.deep_equal_ruby?(k, item) }
            elsif @actual.respond_to?(:any?)
              @actual.any? { |elem| Matchers.deep_equal_ruby?(elem, item) }
            else
              false
            end
          check(passed, "expected #{describe(@actual)} to contain #{describe(item)}")
        end

        def to_have_length(expected_length)
          actual_len = @actual.respond_to?(:length) ? @actual.length : nil
          check(actual_len == expected_length, "expected length #{expected_length}, got #{actual_len.inspect}")
        end

        def to_match(pattern)
          passed = @actual.is_a?(String) && (pattern.is_a?(Regexp) || pattern.is_a?(String)) && @actual.match?(pattern)
          check(passed, "expected #{describe(@actual)} to match #{pattern.inspect}")
        end

        def to_raise(expected_class = Exception, message: nil)
          raise ExpectationError, "to_raise requires a callable (Proc or lambda)" unless @actual.respond_to?(:call)

          raised = nil
          begin
            @actual.call
          rescue Exception => e # rubocop:disable Lint/RescueException
            raise unless Safe.recoverable?(e)

            raised = e
          end

          if raised.nil?
            check(false, "expected callable to raise #{expected_class}, but nothing was raised")
            return
          end

          class_ok = raised.is_a?(expected_class)
          msg_ok =
            if message.nil?
              true
            elsif message.is_a?(Regexp)
              raised.message.match?(message)
            else
              raised.message.include?(message.to_s)
            end

          suffix = message ? " matching #{message.inspect}" : ""
          check(
            class_ok && msg_ok,
            "expected #{expected_class}#{suffix}, got #{Safe.safe_string(raised)}"
          )
        end

        private

        def check(passed, failure_message)
          effective = @negated ? !passed : passed
          return self if effective

          msg = @negated ? "not #{failure_message}" : failure_message
          raise ExpectationError, msg
        end

        def describe(val)
          CorpusJson::Canon.render(val)
        end
      end

      # Canonical deep equality over Ruby objects, respecting TF01 semantics
      # (Integer != Float, -0.0 != +0.0, NaN == NaN, BINARY != UTF-8) whenever
      # both operands belong to the TFV domain, falling back to `==` for custom
      # Ruby objects.
      def self.deep_equal_ruby?(actual, expected)
        Tfv.values_equal?(Tfv.from_ruby(actual), Tfv.from_ruby(expected))
      rescue TypeError, Tfv::InvalidTfvError
        actual == expected
      end

      def expect(actual)
        Expectation.new(actual)
      end

      module_function :expect

      # Bridges Level 1 `expect(...)` blocks into a Level 0 `Verdict::Outcome`.
      def self.verify(&block)
        raise ArgumentError, "Matchers.verify requires a block" unless block

        yield
        Verdict.pass
      rescue ExpectationError => e
        Verdict.fail("not-deep-equal", e.message)
      end
    end
  end
end
