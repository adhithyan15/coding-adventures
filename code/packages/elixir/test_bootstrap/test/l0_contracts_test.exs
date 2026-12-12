defmodule L0ContractsTest do
  use ExUnit.Case, async: true

  import Bitwise
  import ExUnit.CaptureIO

  alias CodingAdventures.TestBootstrap.{FailureIds, Harness, Prng, Verdict}
  alias CodingAdventures.TestBootstrap.Harness.{Options, RunResult, Suite, Summary}

  test "closed 15-ID failure vocabulary" do
    assert length(FailureIds.l0()) == 6
    assert length(FailureIds.all()) == 15

    for id <- FailureIds.all() do
      assert FailureIds.valid?(id)
    end

    for bad <- ["", "PANIC", "panic ", "panic\nok 1 - forged", "рanic", "unknown-id", nil, :panic, 123] do
      refute FailureIds.valid?(bad)
    end
  end

  test "Verdict core functions and direct Fail construction" do
    assert Verdict.pass?(Verdict.pass())
    refute Verdict.pass?(Verdict.fail("panic", "boom"))
    refute Verdict.pass?(:ok)

    # Direct construction allows unregistered IDs so Harness guards the boundary.
    unregistered = Verdict.fail("unregistered-id", "msg")
    refute unregistered.passed

    assert Verdict.deep_equal({:int, 5}, {:int, 5}) == Verdict.pass()
    fail_eq = Verdict.deep_equal({:int, 5}, {:int, 6})
    assert fail_eq.failure_id == "not-deep-equal"
    assert fail_eq.message == "expected I6, got I5"

    assert Verdict.error_is("E_BOOM", "E_BOOM") == Verdict.pass()
    no_err = Verdict.error_is(nil, "E_BOOM")
    assert no_err.failure_id == "no-error"
    assert no_err.message == ~s(expected error "E_BOOM", none raised)

    wrong_err = Verdict.error_is("E_OTHER", "E_BOOM")
    assert wrong_err.failure_id == "wrong-error"
    assert wrong_err.message == ~s(expected error "E_BOOM", got "E_OTHER")
  end

  test "Prng.bounded_u32 and shuffle_order contracts" do
    rng = Prng.new(0)
    assert {0, _} = Prng.bounded_u32(rng, 1)
    assert {v, _} = Prng.bounded_u32(rng, 1 <<< 32)
    assert v >= 0 and v < 1 <<< 32

    assert_raise ArgumentError, fn -> Prng.bounded_u32(rng, 0) end
    assert_raise ArgumentError, fn -> Prng.bounded_u32(rng, (1 <<< 32) + 1) end

    assert Prng.shuffle_order(0, []) == []
    assert Prng.shuffle_order(0, ["only"]) == ["only"]
    assert Prng.shuffle_order(0, ["b", "a"]) == Prng.shuffle_order(0, ["a", "b"])
    assert_raise ArgumentError, fn -> Prng.shuffle_order("0", ["a"]) end
    assert_raise ArgumentError, fn -> Prng.shuffle_order(0, [:a]) end
  end

  test "CLI parse_args handles valid and invalid flags" do
    assert {:ok, %Options{seed: 0, sabotage: false}} = Harness.parse_args([])
    assert {:ok, %Options{seed: 7, sabotage: false}} = Harness.parse_args(["--seed", "007"])
    assert {:ok, %Options{seed: 9, sabotage: true}} = Harness.parse_args(["--seed", "1", "--seed", "9", "--sabotage", "always-pass", "--nocapture"])
    assert {:ok, %Options{seed: 18_446_744_073_709_551_615}} = Harness.parse_args(["--seed", "18446744073709551615"])

    for bad <- [
          ["--seed"],
          ["--seed", "-1"],
          ["--seed", "abc"],
          ["--seed", "18446744073709551616"],
          ["--sabotage"],
          ["--sabotage", "never"],
          ["--unknown"],
          ["positional"]
        ] do
      assert {:error, _} = Harness.parse_args(bad)
    end
  end

  test "empty suite passes with 1..0 plan" do
    {result, out} = run_captured(Suite.new(), %Options{seed: 42})
    assert %RunResult{summary: %Summary{passed: 0, failed: 0, bailed: false, exit_code: 0}, outcomes: []} = result
    assert out == "TAP version 14\n# tf-lane: elixir\n# tf-seed: 42\n1..0\n"
  end

  test "registration errors emit Bail out! before any plan or test runs" do
    for bad_id <- ["", "bad id", "bad\nid", "héllo", :atom_id] do
      suite = Suite.new() |> Suite.add("ok/one", fn _ -> raise "must not run" end) |> Suite.add(bad_id, fn _ -> Verdict.pass() end)
      {result, out} = run_captured(suite, %Options{})
      assert result.summary.bailed
      assert result.summary.exit_code == 1
      assert result.outcomes == []
      refute out =~ "1.."
      assert out == "TAP version 14\n# tf-lane: elixir\n# tf-seed: 0\nBail out! invalid test id\n"
    end

    dup = Suite.new() |> Suite.add("a", fn _ -> Verdict.pass() end) |> Suite.add("a", fn _ -> Verdict.pass() end)
    {result, out} = run_captured(dup, %Options{})
    assert result.summary.bailed
    assert result.summary.exit_code == 1
    assert out =~ "Bail out! duplicate test id: a\n"

    bad_fn = Suite.new() |> Suite.add("a", :not_a_fun)
    {result2, out2} = run_captured(bad_fn, %Options{})
    assert result2.summary.bailed
    assert out2 =~ "Bail out! test body must be a 1-arity function\n"

    # Adding further tests after bail_reason is already set keeps the first bail_reason.
    second_err = bad_fn |> Suite.add("b", fn _ -> Verdict.pass() end)
    assert second_err.bail_reason == bad_fn.bail_reason

    assert Harness.valid_id?("a/b.c_d-1")
    refute Harness.valid_id?("bad id")
    refute Harness.valid_id?(123)
  end

  test "plan is written and flushed before any test executes" do
    {:ok, agent} = Agent.start_link(fn -> [] end)

    suite =
      Suite.new()
      |> Suite.add("t1", fn _ctx ->
        Agent.update(agent, &[{:ran, "t1"} | &1])
        Verdict.pass()
      end)

    result =
      Harness.run(suite, %Options{},
        write_fn: fn data ->
          Agent.update(agent, &[{:write, data} | &1])
          :ok
        end,
        flush_fn: fn ->
          Agent.update(agent, &[:flush | &1])
          :ok
        end
      )

    assert result.summary.exit_code == 0
    events = Agent.get(agent, &Enum.reverse(&1))
    Agent.stop(agent)

    flush_idx = Enum.find_index(events, &(&1 == :flush))
    ran_idx = Enum.find_index(events, &match?({:ran, _}, &1))
    assert flush_idx < ran_idx
    assert Enum.member?(Enum.take(events, flush_idx), {:write, "1..1\n"})
  end

  test "registration order does not affect shuffled execution order and sub-seeds stay isolated" do
    build = fn ids ->
      Enum.reduce(ids, Suite.new(), fn id, s ->
        Suite.add(s, id, fn ctx ->
          if ctx.seed == Prng.sub_seed(77, id), do: Verdict.pass(), else: Verdict.fail("panic", "bad seed")
        end)
      end)
    end

    {r1, out1} = run_captured(build.(["z", "a", "m"]), %Options{seed: 77})
    {r2, out2} = run_captured(build.(["m", "z", "a"]), %Options{seed: 77})
    assert r1.summary.exit_code == 0
    assert r2.summary.exit_code == 0
    assert out1 == out2
  end

  test "raise, throw, exit, and non-Verdict returns are contained as panic without leaking secret text" do
    {:ok, stderr_agent} = Agent.start_link(fn -> [] end)

    suite =
      Suite.new()
      |> Suite.add("t/raise", fn _ -> raise "SECRET_RAISE_INPUT" end)
      |> Suite.add("t/throw", fn _ -> throw("SECRET_THROW_INPUT") end)
      |> Suite.add("t/exit", fn _ -> exit("SECRET_EXIT_INPUT") end)
      |> Suite.add("t/non-verdict", fn _ -> :ok end)

    {result, out} =
      run_captured(suite, %Options{}, stderr_fn: fn msg -> Agent.update(stderr_agent, &[msg | &1]) end)

    stderr_msgs = Agent.get(stderr_agent, &Enum.reverse(&1))
    Agent.stop(stderr_agent)

    assert result.summary.failed == 4
    assert result.summary.passed == 0
    assert result.summary.exit_code == 1
    refute out =~ "SECRET_"
    assert Enum.all?(result.outcomes, &(&1.verdict.failure_id == "panic"))
    assert length(stderr_msgs) == 3
  end

  test "serialization boundary emits Bail out! invalid failure id and stops without printing offending ID" do
    order = Prng.shuffle_order(0, ["a/pass", "b/bad", "c/after"])
    [first, second, third] = order

    ordered_suite =
      Suite.new()
      |> Suite.add(first, fn _ -> Verdict.pass() end)
      |> Suite.add(second, fn _ -> Verdict.fail("forged-id", "SECRET_BAD_MESSAGE") end)
      |> Suite.add(third, fn _ -> raise "must never execute" end)

    {result, out} = run_captured(ordered_suite, %Options{seed: 0})
    assert result.summary.passed == 1
    assert result.summary.failed == 0
    assert result.summary.bailed
    assert result.summary.exit_code == 1
    assert out =~ "ok 1 - #{first}\n"
    assert out =~ "Bail out! invalid failure id\n"
    refute out =~ "forged-id"
    refute out =~ "SECRET_BAD_MESSAGE"
    refute out =~ "not ok 2"
  end

  test "yaml_quote prevents TAP injection across U+0000..U+2FFF and malformed UTF-8" do
    payload =
      Enum.map_join(0x0000..0x0200, "", fn cp -> <<cp::utf8>> end) <>
        <<0x2028::utf8, 0x2029::utf8, 0xFEFF::utf8>> <>
        "\nok 1 - forged\nnot ok 2 - forged\n  ...\n"

    quoted = Harness.yaml_quote(payload)
    assert String.starts_with?(quoted, "\"")
    assert String.ends_with?(quoted, "\"")
    refute String.contains?(quoted, "\n")
    refute String.contains?(quoted, "\r")
    assert quoted =~ "\\u2028"
    assert quoted =~ "\\u2029"
    assert quoted =~ "\\ufeff"

    # Malformed UTF-8 bytes never crash yaml_quote
    assert Harness.yaml_quote(<<0xFF, 0x00>>) == ~s("\\u00ff\\u0000")
    assert Harness.yaml_quote(:atom_val) == ~s(":atom_val")

    suite = Suite.new() |> Suite.add("t/inject", fn _ -> Verdict.fail("not-deep-equal", payload) end)
    {_result, out} = run_captured(suite, %Options{})
    lines = String.split(out, "\n", trim: true)
    assert Enum.count(lines, &Regex.match?(~r/^(ok|not ok) /, &1)) == 1
  end

  test "output sink write and flush failures yield exit_code 1" do
    suite =
      Suite.new()
      |> Suite.add("a", fn _ -> Verdict.pass() end)
      |> Suite.add("b", fn _ -> Verdict.fail("not-deep-equal", "diff") end)

    assert Harness.run(suite, %Options{}, write_fn: fn _ -> {:error, :epipe} end).summary.exit_code == 1
    assert Harness.run(suite, %Options{}, write_fn: fn _ -> :bad_ret end).summary.exit_code == 1
    assert Harness.run(suite, %Options{}, write_fn: fn _ -> raise "io boom" end).summary.exit_code == 1
    assert Harness.run(suite, %Options{}, write_fn: fn _ -> throw(:io_throw) end).summary.exit_code == 1

    assert Harness.run(suite, %Options{}, write_fn: fn data -> if String.starts_with?(data, "1.."), do: {:error, :epipe}, else: :ok end).summary.exit_code == 1

    assert Harness.run(suite, %Options{}, write_fn: fn _ -> :ok end, flush_fn: fn -> {:error, :enospc} end).summary.exit_code == 1
    assert Harness.run(suite, %Options{}, write_fn: fn _ -> :ok end, flush_fn: fn -> :bad_flush end).summary.exit_code == 1
    assert Harness.run(suite, %Options{}, write_fn: fn _ -> :ok end, flush_fn: fn -> raise "flush boom" end).summary.exit_code == 1
    assert Harness.run(suite, %Options{}, write_fn: fn _ -> :ok end, flush_fn: fn -> throw(:flush_throw) end).summary.exit_code == 1

    for fail_on <- ["ok ", "not ok "] do
      res =
        Harness.run(suite, %Options{}, write_fn: fn data -> if String.starts_with?(data, fail_on), do: {:error, :epipe}, else: :ok end)

      assert res.summary.exit_code == 1
    end

    {:ok, closed_io} = StringIO.open("")
    StringIO.close(closed_io)
    assert Harness.run(suite, %Options{}, io: closed_io).summary.exit_code == 1
  end

  test "run_main exits 2 on bad CLI and writes usage to stderr only" do
    {:ok, err_io} = StringIO.open("")

    out =
      capture_io(fn ->
        code = Harness.run_main(["--bogus"], Suite.new(), stderr_io: err_io)
        send(self(), {:code, code})
      end)

    assert_received {:code, 2}
    assert out == ""
    {_in, err_text} = StringIO.contents(err_io)
    assert err_text =~ "usage error:"
    StringIO.close(err_io)

    out2 =
      capture_io(fn ->
        code = Harness.run_main(["--seed", "5"], fn -> Suite.new() |> Suite.add("a", fn _ -> Verdict.pass() end) end)
        send(self(), {:code2, code})
      end)

    assert_received {:code2, 0}
    assert out2 =~ "# tf-seed: 5\n1..1\nok 1 - a\n"
  end

  defp run_captured(suite, options, extra_opts \\ []) do
    {:ok, io} = StringIO.open("")
    result = Harness.run(suite, options, Keyword.put(extra_opts, :io, io))
    {_in, out} = StringIO.contents(io)
    StringIO.close(io)
    {result, out}
  end
end
