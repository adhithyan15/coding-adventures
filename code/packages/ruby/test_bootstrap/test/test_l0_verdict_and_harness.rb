# frozen_string_literal: true

require "stringio"
require_relative "test_helper"

class TestL0VerdictAndHarness < HookedTest
  def test_shuffle_order_byte_sorting_and_validation
    ids = %w[zeta alpha mu beta]
    copy = ids.dup
    assert_equal %w[beta mu alpha zeta], Prng.shuffle_order(7, copy)
    assert_equal %w[zeta alpha mu beta], copy

    assert_raises(TypeError) { Prng.shuffle_order("0", []) }
    assert_raises(TypeError) { Prng.shuffle_order(0, "not-an-array") }
    assert_raises(TypeError) { Prng.shuffle_order(0, [:sym]) }
    assert_raises(Encoding::UndefinedConversionError) { Prng.shuffle_order(0, ["\xff".b]) }
  end

  def test_closed_15_id_failure_vocabulary
    assert_equal 6, Verdict::L0_FAILURE_IDS.size
    assert_equal 15, Verdict::REGISTERED_FAILURE_IDS.size
    assert_equal 15, Verdict::REGISTERED_FAILURE_IDS.uniq.size

    expected_all = %w[
      not-deep-equal no-error wrong-error panic corpus-mismatch corpus-malformed
      property-counterexample property-exhausted property-timeout property-panic
      fuzz-crash fuzz-timeout fuzz-oom fuzz-leak fuzz-panic
    ]
    expected_all.each do |id|
      assert Verdict.registered_failure_id?(id), "expected #{id} to be registered"
    end

    [nil, :panic, 123, "", "PANIC", "panic ", " panic", "panic\nok 1 - forged", "p\u0430nic", "adapter-baseline"].each do |bad|
      refute Verdict.registered_failure_id?(bad), "expected #{bad.inspect} to be rejected"
    end
  end

  def test_verdict_core_functions
    p = Verdict.pass
    assert p.pass?
    refute p.fail?
    assert_match(/Pass/, p.inspect)

    f = Verdict.deep_equal(Tfv.bool(false), Tfv.bool(true))
    assert f.fail?
    assert_equal "not-deep-equal", f.failure_id
    assert_equal "expected T, got F", f.message
    assert_match(/Fail/, f.inspect)

    assert_equal Verdict.pass, Verdict.deep_equal(Tfv.f64(0x7ff8_0000_0000_0000), Tfv.f64(0x7ff0_0000_0000_0001))
    assert_equal Verdict.fail("not-deep-equal", "expected D0000000000000000, got D8000000000000000"),
      Verdict.deep_equal(Tfv.f64_from_float(-0.0), Tfv.f64_from_float(0.0))

    assert_equal Verdict.pass, Verdict.error_is("E_A", "E_A")
    assert_equal Verdict.pass, Verdict.error_is("", "")
    assert_equal Verdict.fail("no-error", 'expected error "E_A", none raised'), Verdict.error_is(nil, "E_A")
    assert_equal Verdict.fail("wrong-error", 'expected error "E_A", got "E_B"'), Verdict.error_is("E_B", "E_A")

    assert_raises(TypeError) { Verdict.fail(:panic, "msg") }
    assert_raises(TypeError) { Verdict.fail("panic", 123) }
    assert_raises(TypeError) { Verdict.error_is(nil, :err) }
    assert_raises(TypeError) { Verdict.error_is(123, "err") }
  end

  def test_empty_suite_and_deterministic_run
    out = StringIO.new
    err = StringIO.new
    empty = Harness::Suite.new
    assert_equal 0, empty.size
    summary = empty.run(Harness::RunOptions.new(output: out, err_output: err))
    assert_equal 0, summary.exit_code
    assert_equal 0, summary.total
    refute summary.bailed?
    assert_equal ["TAP version 14", "# tf-lane: ruby", "# tf-seed: 0", "1..0"], summary.tap_output
    assert_equal "TAP version 14\n# tf-lane: ruby\n# tf-seed: 0\n1..0\n", out.string

    suite = Harness::Suite.new
    observed_seeds = {}
    suite.add("b") do |ctx|
      observed_seeds["b"] = ctx.seed
      ctx.deep_equal(Tfv.int(1), Tfv.int(1))
    end
    suite.add("a") do |ctx|
      observed_seeds["a"] = ctx.seed
      ctx.error_is("E1", "E1")
    end

    out2 = StringIO.new
    code = Harness.run_main(suite, ["--seed", "007", "--nocapture"], output: out2, err_output: err)
    assert_equal 0, code
    assert_equal Prng.sub_seed(7, "a"), observed_seeds["a"]
    assert_equal Prng.sub_seed(7, "b"), observed_seeds["b"]
    assert_includes out2.string, "# tf-seed: 7\n"
    assert_includes out2.string, "1..2\n"
  end

  def test_exception_containment_and_non_verdict_return
    suite = Harness::Suite.new
    suite.add("raises-standard") { |_ctx| raise "secret input value xyz" }
    suite.add("returns-nil") { |_ctx| nil }
    suite.add("ok-test") { |_ctx| Verdict.pass }

    out = StringIO.new
    err = StringIO.new
    summary = suite.run(Harness::RunOptions.new(seed: 0, output: out, err_output: err))
    assert_equal 1, summary.exit_code
    assert_equal 1, summary.passed
    assert_equal 2, summary.failed
    refute summary.bailed?
    refute_includes out.string, "secret input value xyz"
    assert_includes out.string, 'failure_id: "panic"'
    assert_includes err.string, "panicked: RuntimeError"

    # Non-recoverable SystemExit must propagate, never be swallowed.
    exit_suite = Harness::Suite.new
    exit_suite.add("exits") { |_ctx| raise SystemExit, 9 }
    assert_raises(SystemExit) { exit_suite.run(Harness::RunOptions.new(silent: true)) }
  end

  def test_invalid_and_duplicate_test_ids_bail_out
    ["", "bad id", "a\nb", "é"].each do |bad_id|
      s = Harness::Suite.new
      s.add(bad_id) { |_ctx| Verdict.pass }
      summary = s.run(Harness::RunOptions.new(silent: true))
      assert_equal 1, summary.exit_code
      assert summary.bailed?
      assert_equal "Bail out! invalid test id", summary.tap_output.last
      refute(summary.tap_output.any? { |line| line.start_with?("1..") })
    end

    dup = Harness::Suite.new
    dup.add("same") { |_ctx| Verdict.pass }
    dup.add("same") { |_ctx| Verdict.pass }
    summary = dup.run(Harness::RunOptions.new(silent: true))
    assert_equal 1, summary.exit_code
    assert summary.bailed?
    assert_equal "Bail out! duplicate test id same", summary.tap_output.last
  end

  def test_serialization_boundary_bails_out_on_unregistered_failure_id
    ran = []
    suite = Harness::Suite.new
    # Order for seed 0 over ["a", "b", "c"]: check dynamically by ordering
    # all three and verifying early stop + retained prefix count.
    suite.add("a") do |_ctx|
      ran << "a"
      Verdict.pass
    end
    suite.add("b") do |_ctx|
      ran << "b"
      Verdict.fail("forged-id", "secret\nok 99 - forged")
    end
    suite.add("c") do |_ctx|
      ran << "c"
      Verdict.pass
    end

    order = Prng.shuffle_order(0, %w[a b c])
    b_index = order.index("b")

    out = StringIO.new
    err = StringIO.new
    summary = suite.run(Harness::RunOptions.new(seed: 0, output: out, err_output: err))
    assert_equal 1, summary.exit_code
    assert summary.bailed?
    assert_equal b_index, summary.passed
    assert_equal 0, summary.failed
    assert_equal order[0..b_index], ran
    assert_equal "Bail out! invalid failure id", summary.tap_output.last
    refute_includes out.string, "forged-id"
    refute_includes out.string, "secret"
    refute_includes out.string, "not ok"
  end

  def test_yaml_double_quoted_escaping_blocks_tap_injection
    nasty = (0..0x2FFF).map { |cp| cp.chr(Encoding::UTF_8) }.join
    quoted = Harness.yaml_double_quote("ok 1 - forged\nnot ok 2 - bad\r\n\u2028\u2029#{nasty}")
    assert quoted.start_with?('"') && quoted.end_with?('"')
    refute_includes quoted, "\n"
    refute_includes quoted, "\r"
    refute_includes quoted, "\u2028"
    refute_includes quoted, "\u2029"

    suite = Harness::Suite.new
    suite.add("inject") { |_ctx| Verdict.fail("not-deep-equal", "x\nok 99 - forged\nnot ok 100 - forged\n...") }
    out = StringIO.new
    summary = suite.run(Harness::RunOptions.new(output: out, err_output: StringIO.new))
    assert_equal 1, summary.exit_code
    lines = out.string.lines(chomp: true)
    assert_equal 1, lines.count { |l| l.start_with?("ok ", "not ok ") }
  end

  def test_io_error_propagation_and_usage_errors
    closed = StringIO.new
    closed.close
    err = StringIO.new
    suite = Harness::Suite.new
    suite.add("ok") { |_ctx| Verdict.pass }
    summary = suite.run(Harness::RunOptions.new(output: closed, err_output: err))
    assert_equal 1, summary.exit_code
    assert summary.bailed?
    assert_includes err.string, "tap output failed:"

    # Failing mid-stream during result emission also yields exit 1.
    flaky = Object.new
    writes = 0
    flaky.define_singleton_method(:write) do |_text|
      writes += 1
      raise Errno::EPIPE, "broken pipe" if writes > 4
    end
    flaky.define_singleton_method(:flush) {}
    summary2 = suite.run(Harness::RunOptions.new(output: flaky, err_output: err))
    assert_equal 1, summary2.exit_code
    assert summary2.bailed?

    # Usage errors leave stdout completely empty and exit 2.
    [
      ["--seed"],
      ["--seed", "-1"],
      ["--seed", "abc"],
      ["--seed", (2**64).to_s],
      ["--sabotage"],
      ["--sabotage", "never-pass"],
      ["--unknown"]
    ].each do |argv|
      out_u = StringIO.new
      err_u = StringIO.new
      code = Harness.run_main(suite, argv, output: out_u, err_output: err_u)
      assert_equal Harness::USAGE_EXIT, code
      assert_equal "", out_u.string
      refute_empty err_u.string
    end

    opts = Harness.parse_args(["--seed", "1", "--seed", "42", "--sabotage", "always-pass", "--nocapture"])
    assert_equal 42, opts.seed
    assert opts.sabotage?

    assert_raises(ArgumentError) { Harness::RunOptions.new(seed: -1) }
    assert_raises(ArgumentError) { Harness::RunOptions.new(seed: 2**64) }
    assert_raises(TypeError) { Harness::RunOptions.new(sabotage: "yes") }
    assert_raises(TypeError) { Harness::RunOptions.new(silent: 1) }
    assert_raises(ArgumentError) { Harness::Suite.new.add("x") }
    assert_raises(ArgumentError) { Harness::Suite.new.add("x", ->(_) {}) {} }
    assert_raises(TypeError) { Harness::Suite.new.run("bad") }
  end
end
