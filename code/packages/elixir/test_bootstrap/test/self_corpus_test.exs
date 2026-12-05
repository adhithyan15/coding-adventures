defmodule SelfCorpusTest do
  use ExUnit.Case, async: true

  alias CodingAdventures.TestBootstrap.{Harness, SelfCorpus, Tfv}
  alias CodingAdventures.TestBootstrap.Harness.{Ctx, Options}
  alias CodingAdventures.TestBootstrap.Tfv.Record

  test "all 85 test-bootstrap-v1 cases pass cleanly" do
    records = Fx.test_bootstrap_path("cases.tfv") |> File.read!() |> Tfv.parse_file()
    assert length(records) == 85

    suite = SelfCorpus.build_suite(records)
    {:ok, io} = StringIO.open("")
    result = Harness.run(suite, %Options{seed: 0, sabotage: false}, io: io)
    {_in, tap} = StringIO.contents(io)
    StringIO.close(io)

    assert result.summary.exit_code == 0
    assert result.summary.passed == 85
    assert result.summary.failed == 0
    assert tap =~ "TAP version 14\n# tf-lane: elixir\n# tf-seed: 0\n1..85\n"
  end

  test "sabotage always-pass fails exactly the expected-fail deep_equal and error_is cases" do
    records = Fx.test_bootstrap_path("cases.tfv") |> File.read!() |> Tfv.parse_file()

    expected_fail_ids =
      for %Record{id: id, fields: fields} <- records,
          map = Map.new(fields),
          elem(Map.fetch!(map, "op"), 1) in ["deep_equal", "error_is"],
          Map.get(map, "verdict") == {:text, "fail"},
          into: MapSet.new() do
        id
      end

    assert MapSet.size(expected_fail_ids) > 0

    suite = SelfCorpus.build_suite(records)
    {:ok, io} = StringIO.open("")
    result = Harness.run(suite, %Options{seed: 0, sabotage: true}, io: io)
    {_in, tap} = StringIO.contents(io)
    StringIO.close(io)

    assert result.summary.exit_code == 1
    assert result.summary.failed == MapSet.size(expected_fail_ids)
    assert result.summary.passed == 85 - MapSet.size(expected_fail_ids)

    actual_fail_ids =
      for o <- result.outcomes, not o.verdict.passed, into: MapSet.new() do
        assert o.verdict.failure_id == "corpus-mismatch"
        o.id
      end

    assert actual_fail_ids == expected_fail_ids
    refute tap =~ "Bail out!"
  end

  test "SelfCorpus reports corpus-malformed and corpus-mismatch on mutated records" do
    ctx = %Ctx{seed: 0, sabotage: false}

    malformed_cases = [
      %Record{id: "m1", fields: [{"op", {:int, 1}}]},
      %Record{id: "m2", fields: [{"op", {:text, "no_such_op"}}]},
      %Record{id: "m3", fields: [{"op", {:text, "deep_equal"}}, {"actual", :null}]},
      %Record{id: "m4", fields: [{"op", {:text, "deep_equal"}}, {"actual", :null}, {"expected", :null}, {"verdict", {:text, "maybe"}}]},
      %Record{id: "m5", fields: [{"op", {:text, "error_is"}}, {"raised", {:int, 1}}, {"expected", {:text, "e"}}, {"verdict", {:text, "pass"}}]},
      %Record{id: "m6", fields: [{"op", {:text, "failure_id_valid"}}, {"input", {:int, 1}}, {"valid", {:bool, true}}]},
      %Record{id: "m7", fields: [{"op", {:text, "splitmix64"}}, {"seed", {:int, 0}}, {"outputs", {:list, [{:text, "x"}]}}]},
      %Record{id: "m8", fields: [{"op", {:text, "fnv1a64"}}, {"input", {:text, "a"}}, {"hash", {:int, 0}}]},
      %Record{id: "m9", fields: [{"op", {:text, "shuffle"}}, {"seed", {:int, 0}}, {"ids", {:list, [{:int, 1}]}}, {"order", {:list, []}}]},
      %Record{id: "m10", fields: [{"op", {:text, "sub_seed"}}, {"seed", {:int, 0}}, {"test_id", {:int, 1}}, {"sub_seed", {:int, 0}}]},
      %Record{id: "m11", fields: [{"op", {:text, "tfv_reject"}}, {"text", {:int, 1}}]}
    ]

    for rec <- malformed_cases do
      v = SelfCorpus.evaluate_record(rec, ctx)
      assert v.failure_id == "corpus-malformed", "expected malformed for #{rec.id}, got #{inspect(v)}"
    end

    mismatch_cases = [
      %Record{
        id: "x1",
        fields: [
          {"op", {:text, "deep_equal"}},
          {"actual", {:int, 1}},
          {"expected", {:int, 1}},
          {"verdict", {:text, "fail"}},
          {"failure_id", {:text, "not-deep-equal"}}
        ]
      },
      %Record{
        id: "x2",
        fields: [
          {"op", {:text, "deep_equal"}},
          {"actual", {:int, 1}},
          {"expected", {:int, 2}},
          {"verdict", {:text, "fail"}},
          {"failure_id", {:text, "wrong-error"}}
        ]
      },
      %Record{id: "x3", fields: [{"op", {:text, "failure_id_valid"}}, {"input", {:text, "panic"}}, {"valid", {:bool, false}}]},
      %Record{id: "x4", fields: [{"op", {:text, "splitmix64"}}, {"seed", {:int, 0}}, {"outputs", {:list, [{:int, 0}]}}]},
      %Record{id: "x5", fields: [{"op", {:text, "fnv1a64"}}, {"input", {:bytes, ""}}, {"hash", {:int, 0}}]},
      %Record{
        id: "x6",
        fields: [
          {"op", {:text, "shuffle"}},
          {"seed", {:int, 0}},
          {"ids", {:list, [{:text, "a"}, {:text, "b"}]}},
          {"order", {:list, [{:text, "b"}, {:text, "a"}]}}
        ]
      },
      %Record{id: "x7", fields: [{"op", {:text, "sub_seed"}}, {"seed", {:int, 0}}, {"test_id", {:text, "a"}}, {"sub_seed", {:int, 0}}]},
      %Record{id: "x8", fields: [{"op", {:text, "tfv_reject"}}, {"text", {:text, "tfv 1\n"}}]}
    ]

    for rec <- mismatch_cases do
      v = SelfCorpus.evaluate_record(rec, ctx)
      assert v.failure_id == "corpus-mismatch", "expected mismatch for #{rec.id}, got #{inspect(v)}"
    end

    # Extra coverage for error_is mismatch (passing when expected fail) and missing op
    assert SelfCorpus.evaluate_record(%Record{id: "no-op", fields: []}, ctx).failure_id == "corpus-malformed"

    err_mismatch = %Record{
      id: "e-mis",
      fields: [
        {"op", {:text, "error_is"}},
        {"raised", {:text, "E1"}},
        {"expected", {:text, "E1"}},
        {"verdict", {:text, "fail"}},
        {"failure_id", {:text, "wrong-error"}}
      ]
    }

    assert SelfCorpus.evaluate_record(err_mismatch, ctx).failure_id == "corpus-mismatch"

    err_pass_mismatch = %Record{
      id: "e-mis2",
      fields: [{"op", {:text, "error_is"}}, {"raised", :null}, {"expected", {:text, "E1"}}, {"verdict", {:text, "pass"}}]
    }

    assert SelfCorpus.evaluate_record(err_pass_mismatch, ctx).failure_id == "corpus-mismatch"
  end
end
