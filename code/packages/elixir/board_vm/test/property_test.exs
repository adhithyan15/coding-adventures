defmodule CodingAdventures.BoardVm.PropertyTest do
  # Property-based tests (VER05) with the Elixir lane's own engine,
  # `test_bootstrap`. Each property returns exactly `true` for a passing
  # case; the runner shrinks a failing case to a minimal counterexample.
  #
  # Seeds are fixed so a run is reproducible; `ci: :off` keeps
  # counterexamples visible when one fails here.
  use ExUnit.Case, async: true

  import Bitwise

  alias CodingAdventures.BoardVm

  alias CodingAdventures.BoardVm.{
    Bvm1,
    Capability,
    Cobs,
    Dsl,
    Frame,
    Op,
    Payload,
    Uleb128,
    Validator
  }

  alias CodingAdventures.BoardVm.Sim.Machine
  alias CodingAdventures.TestBootstrap.Pbt.{Gens, Runner}
  alias CodingAdventures.TestBootstrap.Pbt.Options

  @options Options.new(num_tests: 400, max_shrink_steps: 200, ci: :off)

  defp check(seed, gen, property, options \\ @options) do
    verdict = Runner.check(seed, gen, options, property)

    assert verdict.passed,
           "property failed: #{inspect(verdict.minimal || verdict.counterexample)} #{verdict.message}"

    assert verdict.cases_run == options.num_tests
  end

  defp u32, do: Gens.integer(0, 0xFFFF_FFFF)

  # -- instructions -------------------------------------------------------------

  defp op_gen do
    Gens.one_of([
      Gens.map(
        Gens.integer(0, length(Op.bare_instructions()) - 1),
        &Enum.at(Op.bare_instructions(), &1)
      ),
      Gens.map(Gens.u8(), &{:push_u8, &1}),
      Gens.map(Gens.integer(0, 0xFFFF), &{:push_u16, &1}),
      Gens.map(u32(), &{:push_u32, &1}),
      Gens.map(Gens.integer(-0x8000, 0x7FFF), &{:push_i16, &1}),
      Gens.map(Gens.tuple([Gens.integer(0, 0xFFFF), Gens.u8()]), fn {o, l} ->
        {:push_bytes, o, l}
      end),
      Gens.map(Gens.u8(), &{:local_get, &1}),
      Gens.map(Gens.u8(), &{:local_set, &1}),
      Gens.map(Gens.integer(-128, 127), &{:jump_s8, &1}),
      Gens.map(Gens.integer(-128, 127), &{:jump_if_false_s8, &1}),
      Gens.map(Gens.integer(-128, 127), &{:jump_if_true_s8, &1}),
      Gens.map(Gens.u8(), &{:call_u8, &1}),
      Gens.map(Gens.integer(0, 0xFFFF), &{:call_u16, &1})
    ])
  end

  test "every instruction sequence round-trips through the byte encoding" do
    check(0xB0A1, Gens.list(op_gen(), 0, 40), fn ops ->
      code = Op.encode_all(ops)

      case Op.decode_all(code) do
        {:ok, decoded} ->
          Enum.map(decoded, &elem(&1, 1)) == ops and
            byte_size(code) == Enum.sum(Enum.map(ops, &Op.encoded_len/1))

        _ ->
          false
      end
    end)
  end

  test "modules round-trip through Bvm1" do
    gen =
      Gens.tuple([Gens.integer(0, 7), Gens.u8(), Gens.bytes(0, 300), Gens.bytes(0, 64)])

    check(0xB0A2, gen, fn {flags, max_stack, code, pool} ->
      module = %{flags: flags, max_stack: max_stack, code: code, const_pool: pool}
      Bvm1.parse(Bvm1.encode(module)) == {:ok, module}
    end)
  end

  # -- framing --------------------------------------------------------------------

  test "COBS output never contains zero and always decodes back" do
    check(0xB0A3, Gens.bytes(0, 700), fn data ->
      encoded = Cobs.encode(data)
      :binary.match(encoded, <<0>>) == :nomatch and Cobs.decode(encoded) == {:ok, data}
    end)
  end

  test "ULEB128 round-trips every u32" do
    check(0xB0A4, u32(), fn n ->
      {:ok, n, <<>>} == Uleb128.decode_protocol(Uleb128.encode(n)) and
        {:ok, n, <<>>} == Uleb128.decode_module(Uleb128.encode(n))
    end)
  end

  test "frames round-trip through the wire encoding, and one flipped bit is caught" do
    gen =
      Gens.tuple([
        Gens.integer(0, 7),
        Gens.u8(),
        Gens.integer(0, 0xFFFF),
        Gens.bytes(0, 300),
        u32()
      ])

    check(0xB0A5, gen, fn {flags, type, id, payload, flip} ->
      frame = %{flags: flags, message_type: type, request_id: id, payload: payload}
      raw = Frame.encode_raw(frame)
      at = rem(flip, byte_size(raw) * 8)
      <<before::bitstring-size(at), bit::1, rest::bitstring>> = raw
      damaged = <<before::bitstring, bxor(bit, 1)::1, rest::bitstring>>

      Frame.decode_wire(Frame.encode(frame)) == {:ok, frame} and
        match?({:error, _}, Frame.decode_raw(damaged))
    end)
  end

  test "payload values round-trip" do
    gen =
      Gens.one_of([
        Gens.constant(:unit),
        Gens.map(Gens.bool(), &{:bool, &1}),
        Gens.map(Gens.u8(), &{:u8, &1}),
        Gens.map(Gens.integer(0, 0xFFFF), &{:u16, &1}),
        Gens.map(u32(), &{:u32, &1}),
        Gens.map(Gens.integer(-0x8000, 0x7FFF), &{:i16, &1}),
        Gens.map(Gens.integer(0, 0xFFFF), &{:handle, &1}),
        Gens.map(Gens.bytes(0, 40), &{:bytes, &1})
      ])

    check(0xB0A6, gen, fn v -> Payload.decode_value(Payload.encode_value(v)) == {:ok, v} end)
  end

  # -- validator vs interpreter -----------------------------------------------------

  # What the validator promises the interpreter: a validated module never
  # reaches broken bytecode (bad jump, bad local, out-of-pool bytes) and
  # never calls a capability the board lacks. Type and stack faults are
  # still possible at run time — BVM02 checks those per path, not here.
  # Mostly-valid programs: stack-neutral snippets, with a raw random
  # instruction now and then so the validator still has work to refuse.
  defp snippet_gen do
    Gens.frequency([
      {3, Gens.map(Gens.u8(), &[{:push_u8, &1}, :drop])},
      {1, Gens.constant([:nop])},
      {3,
       Gens.map(Gens.tuple([u32(), u32(), Gens.integer(0, 9)]), fn {a, b, i} ->
         op =
           Enum.at(
             ~w(add_u32 sub_u32 mul_u32 and_u32 or_u32 xor_u32 shl_u32 shr_u32 eq_u32 lt_u32)a,
             i
           )

         [{:push_u32, a}, {:push_u32, b}, op, :drop]
       end)},
      {2,
       Gens.map(Gens.tuple([Gens.u8(), Gens.integer(0, 3)]), fn {pin, mode} ->
         [{:push_u8, pin}, {:push_u8, mode}, {:call_u8, 0x01}, {:call_u8, 0x04}]
       end)},
      {1, Gens.map(Gens.integer(0, 0xFFFF), &[{:push_u16, &1}, {:call_u8, 0x10}])},
      {1, Gens.constant([{:call_u8, 0x11}, :drop])},
      {2,
       Gens.map(Gens.tuple([Gens.u8(), Gens.integer(0, 7)]), fn {x, i} ->
         [{:push_u8, x}, {:local_set, i}, {:local_get, i}, :drop]
       end)},
      {1, Gens.map(Gens.integer(0, 8), &[{:push_bytes, 0, &1}, :drop])},
      {1, Gens.map(Gens.integer(-6, 6), &[{:jump_s8, &1}])},
      {1, Gens.map(Gens.integer(-6, 6), &[:push_true, {:jump_if_false_s8, &1}])},
      {1, Gens.map(op_gen(), &[&1])}
    ])
  end

  # What the validator promises the interpreter: a validated module never
  # reaches broken bytecode (bad jump, bad local, out-of-pool bytes) and
  # never calls a capability the board lacks. Type and stack faults are
  # still possible at run time — BVM02 checks those per path, not here.
  test "a module the validator accepts never faults on bytecode or capabilities" do
    caps = Capability.ids_for_families([:gpio_digital, :time])
    gen = Gens.tuple([Gens.list(snippet_gen(), 1, 25), Gens.integer(3, 32)])
    accepted = :counters.new(1, [])

    check(
      0xB0A7,
      gen,
      fn {snippets, max_stack} ->
        code = snippets |> List.flatten() |> Op.encode_all()
        module = %{flags: 0, max_stack: max_stack, code: code, const_pool: "01234567"}

        case Validator.validate(module, caps, 32) do
          :ok ->
            :counters.add(accepted, 1, 1)
            m = module |> Machine.new() |> Machine.run(5_000)

            case m.fault do
              {reason, _ip} -> reason not in [:invalid_bytecode, :unsupported_capability]
              nil -> true
            end

          {:error, _} ->
            true
        end
      end,
      Options.new(num_tests: 1_500, max_shrink_steps: 200, ci: :off)
    )

    # Not vacuous: most generated modules really reach the interpreter.
    assert :counters.get(accepted, 1) > 500
  end

  # -- the DSL against plain Elixir --------------------------------------------------

  # A random u32 expression tree, lowered by the DSL, run on the simulator,
  # must produce what the same tree computes in Elixir modulo 2^32.
  defp expr_gen(0), do: Gens.map(u32(), &{:lit, &1})

  defp expr_gen(depth) do
    Gens.frequency([
      {2, expr_gen(0)},
      {3,
       Gens.bind(Gens.integer(0, 5), fn op_index ->
         op = Enum.at([:+, :-, :*, :&&&, :|||, :bxor], op_index)

         Gens.map(Gens.tuple([expr_gen(depth - 1), expr_gen(depth - 1)]), fn {a, b} ->
           {op, a, b}
         end)
       end)},
      {1,
       Gens.map(Gens.tuple([expr_gen(depth - 1), Gens.integer(0, 31), Gens.bool()]), fn {a, n,
                                                                                         left} ->
         {if(left, do: :<<<, else: :>>>), a, {:lit, n}}
       end)}
    ])
  end

  defp to_ast({:lit, n}), do: quote(do: u32(unquote(n)))
  defp to_ast({:bxor, a, b}), do: quote(do: bxor(unquote(to_ast(a)), unquote(to_ast(b))))
  defp to_ast({op, a, b}), do: {op, [], [to_ast(a), to_ast(b)]}

  defp eval({:lit, n}), do: n
  defp eval({:+, a, b}), do: eval(a) + eval(b) &&& 0xFFFF_FFFF
  defp eval({:-, a, b}), do: eval(a) - eval(b) &&& 0xFFFF_FFFF
  defp eval({:*, a, b}), do: eval(a) * eval(b) &&& 0xFFFF_FFFF
  defp eval({:&&&, a, b}), do: eval(a) &&& eval(b)
  defp eval({:|||, a, b}), do: eval(a) ||| eval(b)
  defp eval({:bxor, a, b}), do: bxor(eval(a), eval(b))
  defp eval({:<<<, a, b}), do: eval(a) <<< eval(b) &&& 0xFFFF_FFFF
  defp eval({:>>>, a, b}), do: eval(a) >>> eval(b)

  test "DSL arithmetic agrees with Elixir arithmetic modulo 2^32" do
    check(0xB0A8, expr_gen(4), fn tree ->
      ast = quote do: return(unquote(to_ast(tree)))
      BoardVm.simulate(Dsl.compile_ast(ast, :esp32)).returns == [{:u32, eval(tree)}]
    end)
  end
end
