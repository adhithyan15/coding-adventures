# frozen_string_literal: true

require "open3"
require "rbconfig"
require "stringio"
require_relative "test_helper"

class TestL0SelfCorpus < HookedTest
  def tfv_path
    File.join(Fx.repo_root, "code/specs/fixtures/test-bootstrap-v1/cases.tfv")
  end

  def tfv_text
    File.binread(tfv_path)
  end

  def test_replays_all_85_self_corpus_cases_with_zero_failures
    records = Tfv.parse_file(tfv_text)
    assert_equal SelfCorpus::CASE_COUNT, records.size

    out = StringIO.new
    err = StringIO.new
    suite = SelfCorpus.build_suite(tfv_text)
    summary = suite.run(Harness::RunOptions.new(seed: 0, output: out, err_output: err))

    assert_equal 0, summary.exit_code
    assert_equal 85, summary.total
    assert_equal 85, summary.passed
    assert_equal 0, summary.failed
    refute summary.bailed?
    assert_includes out.string, "1..85\n"
  end

  def test_sabotage_always_pass_fails_exactly_expected_fail_deep_equal_and_error_is_cases
    records = Tfv.parse_file(tfv_text)
    expected_sabotage_fail_ids = records.select do |rec|
      op = rec["op"].value
      %w[deep_equal error_is].include?(op) && rec["verdict"].value == "fail"
    end.map(&:id).sort

    refute_empty expected_sabotage_fail_ids

    out = StringIO.new
    err = StringIO.new
    suite = SelfCorpus.build_suite(tfv_text)
    summary = suite.run(Harness::RunOptions.new(seed: 0, sabotage: true, output: out, err_output: err))

    assert_equal 1, summary.exit_code
    assert_equal 85, summary.total
    assert_equal expected_sabotage_fail_ids.size, summary.failed
    assert_equal 85 - expected_sabotage_fail_ids.size, summary.passed
    refute summary.bailed?

    actual_fail_ids = out.string.lines(chomp: true).filter_map do |line|
      m = line.match(/\Anot ok \d+ - (.+)\z/)
      m[1] if m
    end.sort
    assert_equal expected_sabotage_fail_ids, actual_fail_ids
  end

  def test_corpus_malformed_and_corpus_mismatch_controls
    ctx = Harness::Ctx.new(0, false)

    malformed_docs = [
      "tfv 1\nc1 R1 Kactual I1\n",
      "tfv 1\nc1 R1 Kop I1\n",
      "tfv 1\nc1 R1 Kop S756e6b6e6f776e\n",
      "tfv 1\nc1 R4 Kop S646565705f657175616c Kactual I1 Kexpected I1 Kverdict I1\n",
      "tfv 1\nc1 R4 Kop S646565705f657175616c Kactual I1 Kexpected I1 Kverdict S6d61796265\n",
      "tfv 1\nc1 R5 Kop S646565705f657175616c Kactual I1 Kexpected I2 Kverdict S6661696c Kfailure_id I1\n",
      "tfv 1\nc1 R4 Kop S6572726f725f6973 Kraised I1 Kexpected S61 Kverdict S70617373\n",
      "tfv 1\nc1 R4 Kop S6572726f725f6973 Kraised N Kexpected I1 Kverdict S70617373\n",
      "tfv 1\nc1 R3 Kop S6661696c7572655f69645f76616c6964 Kinput I1 Kvalid T\n",
      "tfv 1\nc1 R3 Kop S73706c69746d69783634 Kseed S61 Koutputs L0\n",
      "tfv 1\nc1 R3 Kop S73706c69746d69783634 Kseed I0 Koutputs L1 S61\n",
      "tfv 1\nc1 R3 Kop S666e7631613634 Kinput S61 Khash I0\n",
      "tfv 1\nc1 R4 Kop S73687566666c65 Kseed S61 Kids L0 Korder L0\n",
      "tfv 1\nc1 R4 Kop S73687566666c65 Kseed I0 Kids L1 I1 Korder L1 I1\n",
      "tfv 1\nc1 R4 Kop S7375625f73656564 Kseed S61 Ktest_id S61 Ksub_seed I0\n",
      "tfv 1\nc1 R2 Kop S7466765f72656a656374 Ktext I1\n"
    ]
    malformed_docs.each do |doc|
      rec = Tfv.parse_file(doc).first
      v = SelfCorpus.evaluate_record(rec, ctx)
      assert v.fail?, doc
      assert_equal "corpus-malformed", v.failure_id, doc
    end

    mismatch_docs = [
      "tfv 1\nm1 R4 Kop S646565705f657175616c Kactual I1 Kexpected I2 Kverdict S70617373\n",
      "tfv 1\nm2 R5 Kop S646565705f657175616c Kactual I1 Kexpected I1 Kverdict S6661696c Kfailure_id S6e6f742d646565702d657175616c\n",
      "tfv 1\nm3 R5 Kop S6572726f725f6973 Kraised N Kexpected S61 Kverdict S6661696c Kfailure_id S77726f6e672d6572726f72\n",
      "tfv 1\nm4 R3 Kop S6661696c7572655f69645f76616c6964 Kinput S70616e6963 Kvalid F\n",
      "tfv 1\nm5 R3 Kop S73706c69746d69783634 Kseed I0 Koutputs L1 I0\n",
      "tfv 1\nm6 R3 Kop S666e7631613634 Kinput X Khash I0\n",
      "tfv 1\nm7 R4 Kop S73687566666c65 Kseed I0 Kids L2 S61 S62 Korder L2 S61 S61\n",
      "tfv 1\nm8 R4 Kop S7375625f73656564 Kseed I0 Ktest_id S61 Ksub_seed I0\n",
      "tfv 1\nm9 R2 Kop S7466765f72656a656374 Ktext S74667620310a\n"
    ]
    mismatch_docs.each do |doc|
      rec = Tfv.parse_file(doc).first
      v = SelfCorpus.evaluate_record(rec, ctx)
      assert v.fail?, doc
      assert_equal "corpus-mismatch", v.failure_id, doc
    end
  end

  def test_standalone_cli_runner_in_subprocess
    runner = File.expand_path("../exe/self_corpus_runner", __dir__)

    stdout, stderr, status = Open3.capture3(RbConfig.ruby, "-I#{Fx.lib_dir}", runner, "--seed", "123")
    assert_equal 0, status.exitstatus, stderr
    assert_includes stdout, "TAP version 14\n"
    assert_includes stdout, "# tf-lane: ruby\n"
    assert_includes stdout, "# tf-seed: 123\n"
    assert_includes stdout, "1..85\n"
    assert_equal 85, stdout.lines.count { |l| l.start_with?("ok ") }

    sab_out, _sab_err, sab_status = Open3.capture3(RbConfig.ruby, "-I#{Fx.lib_dir}", runner, "--sabotage", "always-pass")
    assert_equal 1, sab_status.exitstatus
    assert(sab_out.lines.any? { |l| l.start_with?("not ok ") })

    bad_out, bad_err, bad_status = Open3.capture3(RbConfig.ruby, "-I#{Fx.lib_dir}", runner, "--bogus")
    assert_equal 2, bad_status.exitstatus
    assert_equal "", bad_out
    refute_empty bad_err
  end
end
