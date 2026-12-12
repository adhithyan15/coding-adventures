# frozen_string_literal: true

module CodingAdventures
  module TestBootstrap
    # Pure evaluator for the shared TF01 `test-bootstrap-v1` self-corpus
    # (`code/specs/fixtures/test-bootstrap-v1/cases.tfv`, 85 cases).
    #
    # Performs zero file I/O: callers pass the TFV document text in memory.
    # `deep_equal` and `error_is` records execute through `Harness::Ctx` so
    # `--sabotage always-pass` causes expected-fail cases to report
    # `corpus-mismatch` via the external `warrant_negctl.py` checker.
    module SelfCorpus
      CASE_COUNT = 85

      SHAPES = {
        "deep_equal" => %w[op actual expected verdict].freeze,
        "error_is" => %w[op raised expected verdict].freeze,
        "failure_id_valid" => %w[op input valid].freeze,
        "splitmix64" => %w[op seed outputs].freeze,
        "fnv1a64" => %w[op input hash].freeze,
        "shuffle" => %w[op seed ids order].freeze,
        "sub_seed" => %w[op seed test_id sub_seed].freeze,
        "tfv_reject" => %w[op text].freeze
      }.freeze

      # Parses `tfv_text` strictly and registers every case in a Harness::Suite.
      def self.build_suite(tfv_text)
        records = Tfv.parse_file(tfv_text)
        suite = Harness::Suite.new
        records.each do |record|
          suite.add(record.id) { |ctx| evaluate_record(record, ctx) }
        end
        suite
      end

      # Evaluates one parsed Tfv::Record against the TF01 contract.
      def self.evaluate_record(record, ctx)
        op_val = record["op"]
        return malformed("missing or non-text op") unless op_val&.text?

        op = op_val.value
        base = SHAPES[op]
        return malformed("unknown op #{op.inspect}") unless base

        expected_fields = base.dup
        if %w[deep_equal error_is].include?(op) && record["verdict"]&.text? && record["verdict"].value == "fail"
          expected_fields << "failure_id"
        end
        if record.field_names.sort != expected_fields.sort
          return malformed("record fields #{record.field_names.sort} != #{expected_fields.sort}")
        end

        case op
        when "deep_equal" then eval_deep_equal(record, ctx)
        when "error_is" then eval_error_is(record, ctx)
        when "failure_id_valid" then eval_failure_id_valid(record)
        when "splitmix64" then eval_splitmix64(record)
        when "fnv1a64" then eval_fnv1a64(record)
        when "shuffle" then eval_shuffle(record)
        when "sub_seed" then eval_sub_seed(record)
        when "tfv_reject" then eval_tfv_reject(record)
        end
      end

      def self.eval_deep_equal(record, ctx)
        verdict = ctx.deep_equal(record["actual"], record["expected"])
        compare_verdict(record, verdict)
      end

      def self.eval_error_is(record, ctx)
        raised = record["raised"]
        expected = record["expected"]
        return malformed("error_is raised must be null or text") unless raised.null? || raised.text?
        return malformed("error_is expected must be text") unless expected.text?

        verdict = ctx.error_is(raised.null? ? nil : raised.value, expected.value)
        compare_verdict(record, verdict)
      end

      def self.eval_failure_id_valid(record)
        input = record["input"]
        valid = record["valid"]
        return malformed("failure_id_valid requires text input and bool valid") unless input.text? && valid.bool?

        got = Verdict.registered_failure_id?(input.value)
        return Verdict.pass if got == valid.value

        mismatch("registered_failure_id?(#{input.value.inspect}) = #{got}, expected #{valid.value}")
      end

      def self.eval_splitmix64(record)
        seed = record["seed"]
        outputs = record["outputs"]
        return malformed("splitmix64 requires int seed and list outputs") unless seed.int? && outputs.list?
        return malformed("splitmix64 outputs must be ints") unless outputs.value.all?(&:int?)

        rng = Prng::SplitMix64.new(seed.value)
        got = outputs.value.map { rng.next_u64 }
        want = outputs.value.map(&:value)
        return Verdict.pass if got == want

        mismatch("splitmix64 outputs #{got.inspect} != #{want.inspect}")
      end

      def self.eval_fnv1a64(record)
        input = record["input"]
        expected = record["hash"]
        return malformed("fnv1a64 requires bytes input and int hash") unless input.bytes? && expected.int?

        got = Prng.fnv1a64(input.value)
        return Verdict.pass if got == expected.value

        mismatch("fnv1a64 = #{got}, expected #{expected.value}")
      end

      def self.eval_shuffle(record)
        seed = record["seed"]
        ids = record["ids"]
        order = record["order"]
        return malformed("shuffle requires int seed and list ids/order") unless seed.int? && ids.list? && order.list?
        return malformed("shuffle ids and order must contain text") unless ids.value.all?(&:text?) && order.value.all?(&:text?)

        got = Prng.shuffle_order(seed.value, ids.value.map(&:value))
        want = order.value.map(&:value)
        return Verdict.pass if got == want

        mismatch("shuffle order #{got.inspect} != #{want.inspect}")
      end

      def self.eval_sub_seed(record)
        seed = record["seed"]
        test_id = record["test_id"]
        expected = record["sub_seed"]
        return malformed("sub_seed requires int seed, text test_id, int sub_seed") unless seed.int? && test_id.text? && expected.int?

        got = Prng.sub_seed(seed.value, test_id.value)
        return Verdict.pass if got == expected.value

        mismatch("sub_seed = #{got}, expected #{expected.value}")
      end

      def self.eval_tfv_reject(record)
        text = record["text"]
        return malformed("tfv_reject requires text field") unless text.text?

        begin
          Tfv.parse_file(text.value)
        rescue Tfv::InvalidTfvError
          return Verdict.pass
        end
        mismatch("tfv_reject text was accepted by Tfv.parse_file")
      end

      def self.compare_verdict(record, actual_verdict)
        want_val = record["verdict"]
        return malformed("verdict must be text") unless want_val.text?

        case want_val.value
        when "pass"
          return Verdict.pass if actual_verdict.pass?

          mismatch("expected pass, got fail (#{actual_verdict.failure_id})")
        when "fail"
          fid_val = record["failure_id"]
          return malformed("failure_id must be text") unless fid_val&.text?

          if actual_verdict.fail? && actual_verdict.failure_id == fid_val.value
            Verdict.pass
          else
            got_desc = actual_verdict.pass? ? "pass" : "fail(#{actual_verdict.failure_id})"
            mismatch("expected fail(#{fid_val.value}), got #{got_desc}")
          end
        else
          malformed("invalid verdict #{want_val.value.inspect}")
        end
      end

      def self.mismatch(message) = Verdict.fail("corpus-mismatch", message)

      def self.malformed(message) = Verdict.fail("corpus-malformed", message)
    end
  end
end
