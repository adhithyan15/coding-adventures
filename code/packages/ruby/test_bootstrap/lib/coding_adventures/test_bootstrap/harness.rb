# frozen_string_literal: true

module CodingAdventures
  module TestBootstrap
    # TF01 Level 0 test runner: deterministic byte-sorted Fisher-Yates order,
    # isolated per-test SplitMix64 sub-seeds, recoverable-exception
    # containment, serialization-boundary failure-ID validation, and TAP v14
    # reporting (TF01 sections 5, 6, and 8.3-8.4).
    #
    #   ids ──sort by UTF-8 bytes──► shuffle(SplitMix64(run_seed))
    #       ──► Ctx.new(sub_seed(run_seed, id), sabotage)
    #       ──► TAP v14 stream (upfront flushed `1..N`, YAML double-quoted blocks)
    module Harness
      LANE = "ruby"
      USAGE_EXIT = 2
      VALID_ID_PATTERN = %r{\A[A-Za-z0-9._/-]+\z}

      class UsageError < ArgumentError; end

      # Execution options for Suite#run.
      class RunOptions
        attr_reader :seed, :sabotage, :output, :err_output, :silent

        def initialize(seed: 0, sabotage: false, output: $stdout, err_output: $stderr, silent: false)
          Prng.check_int!(seed, "seed")
          raise ArgumentError, "seed #{seed} out of u64 range" if seed.negative? || seed > Prng::MASK64
          raise TypeError, "sabotage must be Boolean" unless sabotage.equal?(true) || sabotage.equal?(false)
          raise TypeError, "silent must be Boolean" unless silent.equal?(true) || silent.equal?(false)

          @seed = seed
          @sabotage = sabotage
          @output = output
          @err_output = err_output
          @silent = silent
        end

        def sabotage? = @sabotage

        def silent? = @silent
      end

      # Aggregate run outcome returned by Suite#run.
      Summary = Struct.new(:total, :passed, :failed, :bailed, :exit_code, :tap_output) do
        def bailed? = !!bailed
      end

      # Per-test execution context passed to each registered test callback.
      # Sabotage replaces only deep_equal and error_is answers; seed stays exact.
      class Ctx
        attr_reader :seed

        def initialize(seed, sabotage = false)
          @seed = seed
          @sabotage = sabotage
        end

        def sabotage? = @sabotage

        def deep_equal(actual, expected)
          return Verdict.pass if @sabotage

          Verdict.deep_equal(actual, expected)
        end

        def error_is(raised, expected_id)
          return Verdict.pass if @sabotage

          Verdict.error_is(raised, expected_id)
        end
      end

      # Escapes a scalar as a single-line YAML double-quoted string so control
      # characters, quotes, backslashes, C1, U+2028, and U+2029 can never end
      # the diagnostic block or forge a TAP result line.
      def self.yaml_double_quote(text)
        utf8 = text.to_s.encode(Encoding::UTF_8, invalid: :replace, undef: :replace)
        "\"#{CorpusJson::Canon.escape(utf8, quote: true)}\""
      end

      def self.valid_test_id?(id)
        id.is_a?(String) && id.valid_encoding? && id.match?(VALID_ID_PATTERN)
      end

      # Parses TF01 CLI arguments (`--seed <u64>`, `--sabotage always-pass`,
      # `--nocapture`).  Raises UsageError on any unrecognized flag or invalid
      # value.
      def self.parse_args(argv)
        raise TypeError, "argv must be an Array" unless argv.is_a?(Array)

        seed = 0
        sabotage = false
        i = 0
        while i < argv.size
          arg = argv[i]
          case arg
          when "--seed"
            i += 1
            raise UsageError, "--seed needs a decimal u64 value" if i >= argv.size

            raw = argv[i]
            raise UsageError, "--seed needs ASCII digits only, got #{raw.inspect}" unless raw.match?(/\A[0-9]+\z/)

            parsed = raw.to_i
            raise UsageError, "--seed #{raw.inspect} exceeds u64 max" if parsed > Prng::MASK64

            seed = parsed
          when "--sabotage"
            i += 1
            raise UsageError, "--sabotage needs mode always-pass" if i >= argv.size || argv[i] != "always-pass"

            sabotage = true
          when "--nocapture"
            # Ignored for cross-runner flag compatibility (TF01 section 5.3).
          else
            raise UsageError, "unknown argument #{arg.inspect}"
          end
          i += 1
        end
        RunOptions.new(seed: seed, sabotage: sabotage)
      end

      # Runs `suite` with CLI arguments `argv` and returns an integer exit code
      # (0 all passed, 1 failure/bail-out/stdout error, 2 usage error).
      def self.run_main(suite, argv = ARGV, output: $stdout, err_output: $stderr, silent: false)
        parsed = parse_args(argv)
        opts = RunOptions.new(
          seed: parsed.seed,
          sabotage: parsed.sabotage?,
          output: output,
          err_output: err_output,
          silent: silent
        )
        suite.run(opts).exit_code
      rescue UsageError => e
        safe_write_err(err_output, "#{e.message}\n") unless silent
        USAGE_EXIT
      end

      def self.safe_write_err(err_output, text)
        err_output&.write(text)
      rescue IOError, SystemCallError
        nil
      end

      # Registered collection of named TF01 tests.
      class Suite
        def initialize
          @tests = []
        end

        def add(id, callable = nil, &block)
          fn = callable || block
          raise ArgumentError, "a test callable or block is required" unless fn
          raise ArgumentError, "pass either a callable or a block, not both" if callable && block

          @tests << [id, fn]
          self
        end

        def size = @tests.size

        def run(options = RunOptions.new)
          raise TypeError, "options must be Harness::RunOptions" unless options.is_a?(RunOptions)

          tap_lines = []
          passed = 0
          failed = 0
          total = @tests.size

          return io_failed_summary(total, passed, failed, tap_lines, options, $!) unless emit_header(options, tap_lines)

          bail_reason = validate_registrations
          if bail_reason
            emit_line("Bail out! #{bail_reason}", options, tap_lines)
            return Summary.new(total: total, passed: 0, failed: 0, bailed: true, exit_code: 1, tap_output: tap_lines)
          end

          sorted = @tests.sort_by { |id, _| id.b }
          return io_failed_summary(total, passed, failed, tap_lines, options, $!) unless emit_line("1..#{total}", options, tap_lines)

          order = Prng.shuffle_order(options.seed, sorted.map(&:first))
          lookup = sorted.to_h

          order.each_with_index do |id, idx|
            test_num = idx + 1
            verdict = invoke_test(id, lookup.fetch(id), options)

            if verdict.pass?
              passed += 1
              return io_failed_summary(total, passed, failed, tap_lines, options, $!) unless emit_line("ok #{test_num} - #{id}", options, tap_lines)
            else
              unless Verdict.registered_failure_id?(verdict.failure_id)
                emit_line("Bail out! invalid failure id", options, tap_lines)
                return Summary.new(total: total, passed: passed, failed: failed, bailed: true, exit_code: 1, tap_output: tap_lines)
              end
              failed += 1
              unless emit_failure_block(test_num, id, verdict, options, tap_lines)
                return io_failed_summary(total, passed, failed, tap_lines, options, $!)
              end
            end
          end

          Summary.new(total: total, passed: passed, failed: failed, bailed: false, exit_code: (failed == 0) ? 0 : 1, tap_output: tap_lines)
        end

        private

        def validate_registrations
          seen = {}
          @tests.each do |id, _|
            return "invalid test id" unless Harness.valid_test_id?(id)
            return "duplicate test id #{id}" if seen.key?(id)

            seen[id] = true
          end
          nil
        end

        def emit_header(options, tap_lines)
          emit_line("TAP version 14", options, tap_lines) &&
            emit_line("# tf-lane: #{LANE}", options, tap_lines) &&
            emit_line("# tf-seed: #{options.seed}", options, tap_lines)
        end

        def emit_failure_block(test_num, id, verdict, options, tap_lines)
          emit_line("not ok #{test_num} - #{id}", options, tap_lines) &&
            emit_line("  ---", options, tap_lines) &&
            emit_line("  failure_id: #{Harness.yaml_double_quote(verdict.failure_id)}", options, tap_lines) &&
            emit_line("  message: #{Harness.yaml_double_quote(verdict.message)}", options, tap_lines) &&
            emit_line("  ...", options, tap_lines)
        end

        def emit_line(line, options, tap_lines)
          tap_lines << line
          return true if options.silent?

          options.output.write("#{line}\n")
          options.output.flush
          true
        rescue IOError, SystemCallError => e
          @last_io_error = e
          false
        end

        def io_failed_summary(total, passed, failed, tap_lines, options, _err)
          err = @last_io_error
          if err && !options.silent?
            Harness.safe_write_err(options.err_output, "tap output failed: #{Safe.class_name(err)}\n")
          end
          Summary.new(total: total, passed: passed, failed: failed, bailed: true, exit_code: 1, tap_output: tap_lines)
        end

        def invoke_test(id, fn, options)
          ctx = Ctx.new(Prng.sub_seed(options.seed, id), options.sabotage?)
          result =
            begin
              fn.call(ctx)
            rescue Exception => e # rubocop:disable Lint/RescueException
              raise unless Safe.recoverable?(e)

              unless options.silent?
                Harness.safe_write_err(options.err_output, "test #{id} panicked: #{Safe.class_name(e)}\n")
              end
              return Verdict.fail("panic", "the test panicked")
            end

          return result if result.is_a?(Verdict::Outcome)

          Verdict.fail("panic", "test did not return a Verdict")
        end
      end
    end
  end
end
