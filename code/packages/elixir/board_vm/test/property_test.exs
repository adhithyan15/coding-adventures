defmodule CodingAdventures.BoardVm.PropertyTest do
  # Property-based tests (VER05) with the Elixir lane's own engine,
  # `test_bootstrap`. Each property returns exactly `true` for a passing
  # case; the runner shrinks a failing case to a minimal counterexample.
  #
  # The bytes are Rust's; these properties check what holds *across* the
  # boundary: what goes in comes back out, the session's sizing is right,
  # the validator's promise holds on the real VM, and the DSL computes
  # what Elixir computes. Seeds are fixed so a run is reproducible.
  use ExUnit.Case, async: true

  import Bitwise

  alias CodingAdventures.BoardVm
  alias CodingAdventures.BoardVm.{Asm, Dsl, Native, Session}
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

  @bare ~w(halt nop push_false push_true dup drop swap over return_top add_u32 sub_u32
           mul_u32 and_u32 or_u32 xor_u32 shl_u32 shr_u32 eq_u32 lt_u32 nez_u32 bool_to_u32)a

  # Any non-branch instruction, operands across their whole range.
  defp op_gen do
    Gens.one_of([
      Gens.map(Gens.integer(0, length(@bare) - 1), &Enum.at(@bare, &1)),
      Gens.map(Gens.u8(), &{:push_u8, &1}),
      Gens.map(Gens.integer(0, 0xFFFF), &{:push_u16, &1}),
      Gens.map(u32(), &{:push_u32, &1}),
      Gens.map(Gens.integer(-0x8000, 0x7FFF), &{:push_i16, &1}),
      Gens.map(Gens.tuple([Gens.integer(0, 0xFFFF), Gens.u8()]), fn {o, l} ->
        {:push_bytes, o, l}
      end),
      Gens.map(Gens.u8(), &{:local_get, &1}),
      Gens.map(Gens.u8(), &{:local_set, &1}),
      Gens.map(Gens.u8(), &{:call_u8, &1}),
      Gens.map(Gens.integer(0, 0xFFFF), &{:call_u16, &1})
    ])
  end

  # -- across the boundary ----------------------------------------------------------

  # Instructions a board accepts in any order: operands in range for the
  # validator (locals 0..7, byte buffers within the pool and 32 bytes,
  # known capability ids), plus the whole-range generator now and then.
  defp valid_op_gen do
    Gens.frequency([
      {1, op_gen()},
      {6, Gens.map(Gens.integer(0, length(@bare) - 1), &Enum.at(@bare, &1))},
      {2, Gens.map(u32(), &{:push_u32, &1})},
      {2, Gens.map(Gens.integer(-0x8000, 0x7FFF), &{:push_i16, &1})},
      {2, Gens.map(Gens.integer(0, 7), &{:local_get, &1})},
      {2, Gens.map(Gens.integer(0, 7), &{:local_set, &1})},
      {2,
       Gens.map(Gens.tuple([Gens.integer(0, 260), Gens.integer(0, 32)]), fn {o, l} ->
         {:push_bytes, o, l}
       end)},
      {2, Gens.map(Gens.integer(0, 5), &{:call_u8, Enum.at([1, 2, 3, 4, 0x10, 0x11], &1)})}
    ])
  end

  test "what the assembler accepts disassembles to exactly what went in" do
    accepted = :counters.new(1, [])

    # 120 values on the stack first (no instruction pops more than three),
    # a deep stack limit and a long pool, so in-range sequences validate.
    prefix = List.duplicate({:push_u8, 0}, 120)

    check(0xB1A1, Gens.list(valid_op_gen(), 0, 40), fn ops ->
      case Asm.assemble(prefix ++ ops ++ [:halt],
             max_stack: 255,
             board_max_stack: 255,
             const_pool: :binary.copy(<<7>>, 300),
             capabilities: [1, 2, 3, 4, 0x10, 0x11]
           ) do
        {:ok, module} ->
          :counters.add(accepted, 1, 1)
          {:ok, %{code: code}} = Asm.disassemble(module)
          code == prefix ++ ops ++ [:halt]

        {:error, {:validate, _}} ->
          true

        {:error, {:unsupported_capability, _}} ->
          true
      end
    end)

    # Not vacuous: the round trip is checked on many accepted programs.
    assert :counters.get(accepted, 1) > 100
  end

  test "frames round-trip through Rust, and one flipped bit is never accepted unchanged" do
    gen =
      Gens.tuple([
        Gens.integer(0, 7),
        Gens.u8(),
        Gens.integer(0, 0xFFFF),
        Gens.bytes(0, 300),
        u32()
      ])

    check(0xB1A2, gen, fn {flags, type, id, payload, flip} ->
      {:ok, wire} = Native.encode_frame(flags, type, id, payload)
      {:ok, frame} = Native.decode_response(wire)

      same =
        frame.flags == flags and frame.request_id == id and frame.payload == payload

      # Flip one bit of the COBS text (not the terminator).
      body = binary_part(wire, 0, byte_size(wire) - 1)
      at = rem(flip, byte_size(body) * 8)
      <<before::bitstring-size(at), bit::1, rest::bitstring>> = body
      damaged = <<before::bitstring, bxor(bit, 1)::1, rest::bitstring, 0>>

      caught =
        case Native.decode_response(damaged) do
          {:ok, ^frame} -> false
          _ -> true
        end

      same and caught
    end)
  end

  test "program_chunk sends the largest chunk that fits, at any offset and frame size" do
    gen = Gens.tuple([Gens.integer(1, 5_000), Gens.integer(0, 3_000), Gens.integer(0, 2_000)])

    check(0xB1A3, gen, fn {size, offset_seed, max} ->
      module = :binary.copy(<<0xA5>>, size)
      offset = rem(offset_seed, size)

      case Session.program_chunk(Session.new(), 1, module, offset, max) do
        {:ok, built, bytes, _} ->
          n = byte_size(bytes)

          bigger_does_not_fit =
            n == size - offset or
              (fn ->
                 {:ok, b, _} =
                   Session.request(
                     Session.new(),
                     {:program_chunk, 1, offset, binary_part(module, offset, n + 1)}
                   )

                 b.payload_len > max
               end).()

          built.payload_len <= max and n >= 1 and bigger_does_not_fit

        {:error, {:frame_payload_too_small, ^max}} ->
          {:ok, one, _} =
            Session.request(
              Session.new(),
              {:program_chunk, 1, offset, binary_part(module, offset, 1)}
            )

          one.payload_len > max
      end
    end)
  end

  # -- validator vs the real VM ---------------------------------------------------------

  # Mostly-valid programs, as raw BVM02 bytes so they can include raw
  # branches with arbitrary offsets: stack-neutral snippets, with now and
  # then a bad jump or local so the validator has work to refuse. The byte
  # templates are written out from the opcode table, independently of Rust.
  defp snippet_gen do
    Gens.frequency([
      {3, Gens.map(Gens.u8(), &<<0x12, &1, 0x21>>)},
      {1, Gens.constant(<<0x01>>)},
      {3,
       Gens.map(Gens.tuple([u32(), u32(), Gens.integer(0x60, 0x69)]), fn {a, b, op} ->
         <<0x14, a::little-32, 0x14, b::little-32, op, 0x21>>
       end)},
      {2,
       Gens.map(Gens.tuple([Gens.u8(), Gens.integer(0, 3)]), fn {pin, mode} ->
         <<0x12, pin, 0x12, mode, 0x40, 0x01, 0x40, 0x04>>
       end)},
      {1, Gens.map(Gens.integer(0, 0xFFFF), &<<0x13, &1::little-16, 0x40, 0x10>>)},
      {1, Gens.constant(<<0x40, 0x11, 0x21>>)},
      {2,
       Gens.map(Gens.tuple([Gens.u8(), Gens.integer(0, 8)]), fn {x, i} ->
         <<0x12, x, 0x25, i, 0x24, i, 0x21>>
       end)},
      {1, Gens.map(Gens.integer(0, 9), &<<0x16, 0, 0, &1, 0x21>>)},
      {1, Gens.map(Gens.integer(-6, 6), &<<0x30, &1::signed-8>>)},
      {1, Gens.map(Gens.integer(-6, 6), &<<0x11, 0x31, &1::signed-8>>)}
    ])
  end

  defp uleb(n) when n < 0x80, do: <<n>>
  defp uleb(n), do: <<0x80 ||| (n &&& 0x7F), uleb(n >>> 7)::binary>>

  # What the validator promises the VM: a validated module never reaches
  # broken bytecode and never calls a capability the board lacks. Type and
  # stack faults are still possible at run time (the validator walks the
  # code once in a line; BVM02 checks types and per-path depth as it runs).
  #
  # The device reports every such run-time fault as INVALID_PROGRAM (0x0200)
  # with the message "runtime rejected program" and the faulting offset,
  # not as BVM01's STACK_UNDERFLOW and friends, so the message is what
  # tells a run-time fault from a load-time refusal here.
  test "a module the validator accepts never faults on bytecode or capabilities on the VM" do
    caps = [0x01, 0x02, 0x03, 0x04, 0x10, 0x11]
    gen = Gens.tuple([Gens.list(snippet_gen(), 1, 25), Gens.integer(3, 32)])
    accepted = :counters.new(1, [])

    check(
      0xB1A4,
      gen,
      fn {snippets, max_stack} ->
        code = IO.iodata_to_binary(snippets)
        pool = "01234567"

        module =
          <<"BVM1", 1, 0, max_stack, 0>> <> uleb(byte_size(code)) <> code <> uleb(8) <> pool

        case Asm.validate(module, caps, 32) do
          :ok ->
            :counters.add(accepted, 1, 1)
            run = BoardVm.simulate(module, budget: 5_000)

            case run.fault do
              nil ->
                true

              %{reason: :invalid_program, message: "runtime rejected program"} ->
                true

              %{reason: reason} ->
                reason not in [:invalid_bytecode, :invalid_program, :unsupported_capability]
            end

          {:error, _} ->
            true
        end
      end,
      Options.new(num_tests: 1_000, max_shrink_steps: 200, ci: :off)
    )

    # Not vacuous: many generated modules really reach the VM.
    assert :counters.get(accepted, 1) > 300
  end

  # -- the DSL against plain Elixir ------------------------------------------------------

  # A random u32 expression tree, lowered by the DSL and run on the virtual
  # board, must produce what the same tree computes in Elixir modulo 2^32.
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
    check(0xB1A5, expr_gen(4), fn tree ->
      ast = quote do: return(unquote(to_ast(tree)))
      BoardVm.simulate(Dsl.compile_ast(ast, :esp32)).returns == [{:u32, eval(tree)}]
    end)
  end
end
