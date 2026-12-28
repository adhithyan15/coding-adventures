defmodule CodingAdventures.BoardVm.BytecodeTest do
  # Unit tests for the bytecode layer as the BEAM sees it: the Rust
  # assembler, module parser and validator reached through `Asm`, and the
  # capability table the DSL keeps in Elixir.
  #
  # Expected bytes are written out by hand from BVM02's opcode table, not
  # produced by any encoder, so a wrong encoding cannot agree with itself.
  # Error cases name the one rule they break, in the order Rust checks.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm.{Asm, Capability}

  doctest CodingAdventures.BoardVm.Asm
  doctest CodingAdventures.BoardVm.Capability

  @gpio_time Capability.ids_for_families([:gpio_digital, :time]) |> Enum.sort()

  # One of every instruction with operands at their edges, and its bytes.
  @every_op [
    {:halt, <<0x00>>},
    {:nop, <<0x01>>},
    {:push_false, <<0x10>>},
    {:push_true, <<0x11>>},
    {{:push_u8, 0}, <<0x12, 0>>},
    {{:push_u8, 255}, <<0x12, 255>>},
    {{:push_u16, 0xFFFF}, <<0x13, 0xFF, 0xFF>>},
    {{:push_u32, 0xFFFF_FFFF}, <<0x14, 0xFF, 0xFF, 0xFF, 0xFF>>},
    {{:push_i16, -0x8000}, <<0x15, 0x00, 0x80>>},
    {{:push_i16, 0x7FFF}, <<0x15, 0xFF, 0x7F>>},
    {{:push_bytes, 0xFFFF, 255}, <<0x16, 0xFF, 0xFF, 255>>},
    {:dup, <<0x20>>},
    {:drop, <<0x21>>},
    {:swap, <<0x22>>},
    {:over, <<0x23>>},
    {{:local_get, 7}, <<0x24, 7>>},
    {{:local_set, 0}, <<0x25, 0>>},
    {{:jump_s8, -128}, <<0x30, 0x80>>},
    {{:jump_if_false_s8, 127}, <<0x31, 0x7F>>},
    {{:jump_if_true_s8, 0}, <<0x32, 0>>},
    {{:call_u8, 0x01}, <<0x40, 0x01>>},
    {{:call_u16, 0x1234}, <<0x41, 0x34, 0x12>>},
    {:return_top, <<0x50>>},
    {:add_u32, <<0x60>>},
    {:sub_u32, <<0x61>>},
    {:mul_u32, <<0x62>>},
    {:and_u32, <<0x63>>},
    {:or_u32, <<0x64>>},
    {:xor_u32, <<0x65>>},
    {:shl_u32, <<0x66>>},
    {:shr_u32, <<0x67>>},
    {:eq_u32, <<0x68>>},
    {:lt_u32, <<0x69>>},
    {:nez_u32, <<0x6A>>},
    {:bool_to_u32, <<0x6B>>}
  ]

  @raw_branches [:jump_s8, :jump_if_false_s8, :jump_if_true_s8]

  # A BVM1 module from raw parts, for cases the assembler would refuse
  # to build (raw branches, broken code). Lengths here stay under 128, so
  # each ULEB128 is one byte.
  defp raw(code, opts \\ []) do
    pool = Keyword.get(opts, :pool, <<>>)
    flags = Keyword.get(opts, :flags, 0)
    max_stack = Keyword.get(opts, :max_stack, 4)

    <<"BVM1", 1, flags, max_stack, 0, byte_size(code), code::binary, byte_size(pool),
      pool::binary>>
  end

  defp check(code, opts \\ []), do: Asm.validate(raw(code, opts), @gpio_time, 32)

  describe "instructions, decoded by Rust" do
    test "every instruction decodes from BVM02's bytes" do
      for {op, bytes} <- @every_op do
        assert Asm.disassemble(raw(bytes)) ==
                 {:ok, %{flags: 0, max_stack: 4, code: [op], const_pool: ""}},
               inspect(op)
      end
    end

    test "the assembler emits BVM02's bytes for every non-branch instruction" do
      # Two operands no board accepts: a pool offset past any pool, and a
      # capability id nothing defines. Their bytes are covered above.
      unplaceable = [{:push_bytes, 0xFFFF, 255}, {:call_u16, 0x1234}]

      for {op, bytes} <- @every_op,
          not (is_tuple(op) and elem(op, 0) in @raw_branches),
          op not in unplaceable do
        # Three values on the stack satisfy any instruction's pops.
        prefix = [{:push_u8, 0}, {:push_u8, 0}, {:push_u8, 0}]
        assert {:ok, module} = Asm.assemble(prefix ++ [op, :halt], max_stack: 5), inspect(op)
        # Header (9 bytes: magic, version, flags, max_stack, reserved, len)
        # and three PUSH_U8s (6 bytes) come first.
        assert binary_part(module, 15, byte_size(bytes)) == bytes, inspect(op)
      end

      assert Asm.assemble([{:push_u8, 1}, :return_top], max_stack: 1) ==
               {:ok, <<"BVM1", 1, 0, 1, 0, 3, 0x12, 1, 0x50, 0>>}
    end

    test "decode reports truncation and unknown opcodes with their offset" do
      assert Asm.disassemble(raw(<<0x13, 1>>)) == {:error, {:decode, {:unexpected_eof, 0}}}

      assert Asm.disassemble(raw(<<0x00, 0x7F>>)) ==
               {:error, {:decode, {{:unknown_opcode, 0x7F}, 1}}}

      assert Asm.disassemble(raw(<<0x02>>)) == {:error, {:decode, {{:unknown_opcode, 2}, 0}}}
    end

    test "stack effects come from the Rust IR" do
      assert Asm.stack_effect(:halt) == {0, 0}
      assert Asm.stack_effect(:dup) == {1, 2}
      assert Asm.stack_effect(:over) == {2, 3}
      assert Asm.stack_effect(:swap) == {2, 2}
      assert Asm.stack_effect(:add_u32) == {2, 1}
      assert Asm.stack_effect(:nez_u32) == {1, 1}
      assert Asm.stack_effect({:jump_if_true_s8, 0}) == {1, 0}
      assert Asm.stack_effect({:jump_s8, 0}) == {0, 0}
      assert Asm.stack_effect({:label, 0}) == {0, 0}
      assert Asm.stack_effect({:jump, 3}) == {0, 0}
      assert Asm.stack_effect({:jump_if_false, 0}) == {1, 0}
      # gpio.open (u8 pin, u8 mode) -> handle; gpio.write (handle, bool) -> unit
      assert Asm.stack_effect({:call_u8, 0x01}) == {2, 1}
      assert Asm.stack_effect({:call_u8, 0x02}) == {2, 0}
      assert_raise ArgumentError, fn -> Asm.stack_effect(:frobnicate) end
      assert_raise ArgumentError, fn -> Asm.stack_effect({:push_u8, 256}) end
    end
  end

  describe "module container" do
    test "parse errors follow the header order" do
      good = raw(<<0x00>>)
      assert Asm.disassemble(<<"BVM1", 1, 0>>) == {:error, {:module, :too_short}}

      assert Asm.disassemble("BVM2" <> binary_part(good, 4, byte_size(good) - 4)) ==
               {:error, {:module, :bad_magic}}

      assert Asm.disassemble(<<"BVM1", 2, 0, 2, 0, 0, 0>>) ==
               {:error, {:module, {:unsupported_version, 2}}}

      assert Asm.disassemble(<<"BVM1", 1, 0x18, 2, 0, 0, 0>>) ==
               {:error, {:module, {:reserved_flags, 0x18}}}

      assert Asm.disassemble(<<"BVM1", 1, 0, 2, 9, 0, 0>>) ==
               {:error, {:module, {:reserved_header_byte, 9}}}

      assert Asm.disassemble(<<"BVM1", 1, 0, 2, 0, 0x80, 0x80, 0>>) ==
               {:error, {:module, :truncated_uleb}}

      assert Asm.disassemble(<<"BVM1", 1, 0, 2, 0, 5, 0>>) ==
               {:error, {:module, :length_out_of_bounds}}

      assert Asm.disassemble(good <> <<0>>) == {:error, {:module, :trailing_bytes}}
    end

    test "flags and pool survive a round trip" do
      assert {:ok, bytes} =
               Asm.assemble([:halt], %{max_stack: 1, flags: 0b111, const_pool: "abc"})

      assert Asm.disassemble(bytes) ==
               {:ok, %{flags: 7, max_stack: 1, code: [:halt], const_pool: "abc"}}
    end
  end

  describe "validation (the board's own check)" do
    test "accepts a well-formed program" do
      assert check(<<0x12, 2, 0x12, 1, 0x40, 0x01, 0x21, 0x00>>) == :ok
    end

    test "module-level limits come first" do
      assert check(<<0x00>>, max_stack: 0) == {:error, :max_stack_is_zero}

      assert Asm.validate(raw(<<0x00>>, max_stack: 33), @gpio_time, 32) ==
               {:error, :declared_stack_too_large}
    end

    test "stack discipline" do
      assert check(<<0x21>>) == {:error, {:stack_underflow, 0}}
      assert check(<<0x11, 0x11>>, max_stack: 1) == {:error, {:stack_overflow, 1}}
      # The persistent-handles flag starts the stack at depth one.
      assert check(<<0x21, 0x00>>, flags: 0b100) == :ok
    end

    test "stack depth on every path, not in text order" do
      # PUSH_TRUE; JUMP -3: each lap would push one more, though the text
      # never goes deeper than one.
      assert check(<<0x11, 0x30, 0xFD>>, max_stack: 1) == {:error, {:stack_depth_mismatch, 0}}
      # JUMP +1 over PUSH_TRUE to a DROP that would pop an empty stack.
      assert check(<<0x30, 0x01, 0x11, 0x21>>) == {:error, {:stack_depth_mismatch, 3}}
    end

    test "locals, capabilities and the constant pool" do
      assert check(<<0x24, 8>>) == {:error, {:local_out_of_range, 0}}
      # 0x20 is a network capability: known to Rust, not on this board.
      assert check(<<0x12, 1, 0x12, 1, 0x40, 0x20>>) == {:error, {:unsupported_capability, 0x20}}
      assert check(<<0x16, 0, 0, 3, 0x21>>, pool: "abc") == :ok

      assert check(<<0x16, 1, 0, 3, 0x21>>, pool: "abc") ==
               {:error, {:const_pool_out_of_bounds, 0}}

      big = :binary.copy(<<0>>, 33)

      assert check(<<0x16, 0, 0, 33>>, pool: big) ==
               {:error, {:byte_buffer_too_large, 0}}
    end

    test "capability ids are checked exactly, not by family" do
      # gpio.read (0x03) is in the gpio_digital family, but this board
      # advertises only gpio.open; a family check would admit it.
      code = <<0x12, 1, 0x12, 0, 0x40, 0x01, 0x40, 0x03, 0x21, 0x00>>
      assert Asm.validate(raw(code), [0x01], 32) == {:error, {:unsupported_capability, 0x03}}
      assert Asm.validate(raw(code), [0x01, 0x03], 32) == :ok
    end

    test "jump targets" do
      # A jump to the end of the code is a legal exit.
      assert check(<<0x30, 0>>) == :ok
      assert check(<<0x30, 1>>) == {:error, {:jump_target_out_of_bounds, 3}}
      assert check(<<0x30, 0xFD>>) == {:error, {:jump_target_out_of_bounds, 0}}
      # PUSH_U16 1, DROP, JUMP -5 lands inside the PUSH_U16 operand.
      assert check(<<0x13, 1, 0, 0x21, 0x30, 0xFB>>) ==
               {:error, {:jump_target_not_boundary, 1}}

      assert check(<<0x13, 1, 0, 0x21, 0x30, 0xFA>>) == :ok
    end

    test "decode errors are tagged" do
      assert check(<<0x30, 0x00, 0x02>>) ==
               {:error, {:decode, {:unknown_opcode, 2}}}

      assert check(<<0x13, 1>>) == {:error, {:decode, :unexpected_eof}}
    end

    test "a malformed module is a module error" do
      assert Asm.validate("nope", @gpio_time, 32) == {:error, {:module, :too_short}}
    end
  end

  describe "Asm" do
    test "resolves named labels to relative offsets, forwards and backwards" do
      items = [
        {:label, :top},
        :push_true,
        {:jump_if_false, :done},
        {:jump, :top},
        {:label, :done},
        :halt
      ]

      assert {:ok, module} = Asm.assemble(items, max_stack: 1)

      assert {:ok, %{code: [:push_true, {:jump_if_false_s8, 2}, {:jump_s8, -5}, :halt]}} =
               Asm.disassemble(module)

      # Any term names a label: here an integer and a tuple.
      assert {:ok, _} =
               Asm.assemble([:push_true, {:jump_if_true, 1}, {:label, 1}, :halt], max_stack: 1)

      assert {:ok, _} = Asm.assemble([{:jump, {:l, 2}}, {:label, {:l, 2}}, :halt], max_stack: 1)
    end

    test "assembly errors name the caller's labels" do
      assert Asm.assemble([{:jump_s8, 0}], max_stack: 1) == {:error, :raw_branch}

      assert Asm.assemble([{:label, :a}, {:label, :a}], max_stack: 1) ==
               {:error, {:label_rebound, :a}}

      assert Asm.assemble([{:jump, :nowhere}], max_stack: 1) ==
               {:error, {:unbound_label, :nowhere}}

      assert Asm.assemble([{:push_u8, 300}], max_stack: 1) ==
               {:error, {:invalid_instruction, {:push_u8, 300}}}

      assert Asm.assemble([:frobnicate], max_stack: 1) ==
               {:error, {:invalid_instruction, :frobnicate}}

      far = [{:jump, :end}] ++ List.duplicate(:nop, 200) ++ [{:label, :end}, :halt]
      assert {:error, {:branch_out_of_range, 0, 200}} = Asm.assemble(far, max_stack: 1)

      # More than 65,536 items is refused by the NIF's bound, as documented;
      # that bound also keeps every label number in range.
      many = for(i <- 0..65_535, do: {:label, i}) ++ [{:jump, :last}, {:label, :last}, :halt]
      assert_raise ArgumentError, fn -> Asm.assemble(many, max_stack: 1) end

      # An improper list is the documented ArgumentError, not a
      # FunctionClauseError from the label pass.
      assert_raise ArgumentError, fn -> Asm.assemble([:halt | :oops], max_stack: 1) end
    end

    test "assemble validates against the target" do
      assert Asm.assemble([:drop], max_stack: 1) == {:error, {:validate, {:stack_underflow, 0}}}

      assert Asm.assemble([:halt], max_stack: 40, board_max_stack: 32) ==
               {:error, {:validate, :declared_stack_too_large}}

      assert Asm.assemble([{:push_u8, 1}, {:push_u8, 1}, {:call_u8, 0x01}],
               max_stack: 2,
               capabilities: []
             ) == {:error, {:validate, {:unsupported_capability, 0x01}}}
    end

    test "options of the wrong type raise instead of being guessed at" do
      assert_raise ArgumentError, ~r/max_stack/, fn -> Asm.assemble([:halt], []) end
      assert_raise ArgumentError, ~r/list of items/, fn -> Asm.assemble(:x, max_stack: 1) end
      {:ok, m} = Asm.assemble([:halt], max_stack: 1)
      assert_raise ArgumentError, ~r/validate\/3/, fn -> Asm.validate(m, 5, 1) end
      assert_raise ArgumentError, fn -> Asm.validate(:nope, [], 1) end
      assert Asm.validate(m, MapSet.new([1]), 1) == :ok
      # Any Enumerable, as the @spec says, streams included.
      assert Asm.validate(m, Stream.concat([1], [2]), 1) == :ok
      assert_raise ArgumentError, ~r/keyword list or map/, fn -> Asm.assemble([:halt], 5) end
      assert_raise ArgumentError, fn -> Asm.assemble([:halt], %URI{}) end
      assert_raise ArgumentError, fn -> Asm.validate(m, fn -> [1] end, 1) end

      assert_raise ArgumentError, fn ->
        Asm.assemble([:halt], max_stack: 1, capabilities: fn -> [1] end)
      end

      assert_raise ArgumentError, ~r/capabilities/, fn ->
        Asm.assemble([:halt], max_stack: 1, capabilities: 5)
      end

      assert_raise ArgumentError, fn -> Asm.assemble([:halt], max_stack: 256) end
      assert_raise ArgumentError, fn -> Asm.assemble([:halt], max_stack: 1, flags: :x) end
      assert_raise ArgumentError, fn -> Asm.assemble([:halt], max_stack: 1, const_pool: [1]) end

      assert_raise ArgumentError, fn ->
        Asm.assemble([:halt], max_stack: 1, capabilities: [-1])
      end

      assert_raise ArgumentError, fn -> Asm.assemble(:halt, max_stack: 1) end
    end
  end

  describe "Capability" do
    test "the table is consistent, and its signatures agree with Rust" do
      for cap <- Capability.all() do
        assert Capability.fetch(cap.id) == cap
        assert Capability.id(cap.name) == cap.id

        if cap.args do
          pushes = if cap.returns == :unit, do: 0, else: 1
          call = if cap.id < 256, do: {:call_u8, cap.id}, else: {:call_u16, cap.id}
          assert Asm.stack_effect(call) == {length(cap.args), pushes}, cap.name
        end
      end

      assert Capability.fetch(0xFFFF) == nil
      assert Capability.id("no.such") == nil
    end

    test "families resolve to ids and unknown families raise" do
      ids = Capability.ids_for_families([:gpio_digital])
      assert MapSet.member?(ids, 0x01)
      assert :gpio_digital in Capability.families()
      assert_raise ArgumentError, fn -> Capability.ids_for_families([:warp_drive]) end
    end

    test "only bytecode-callable descriptors count" do
      descriptors = [
        %{id: 0x01, bytecode_callable: true},
        %{id: 0x7001, bytecode_callable: false}
      ]

      assert Capability.callable_ids(descriptors) == MapSet.new([0x01])
    end

    test "DSL names" do
      assert Capability.dsl_name(Capability.fetch(0x10)) == :sleep_ms
      assert Capability.dsl_name(Capability.fetch(0x01)) == :gpio_open
      assert Capability.dsl_name(%{args: nil, name: "network.tcp_connect"}) == nil

      # A name a board reports that the table does not know: nil, and no
      # atom is created (peer data must not grow the atom table).
      atoms = :erlang.system_info(:atom_count)
      name = "vendor.never_seen_#{System.unique_integer([:positive])}"
      assert Capability.dsl_name(%{name: name, id: 0x7FFF, bytecode_callable: true}) == nil
      assert Capability.dsl_name(%{}) == nil
      assert :erlang.system_info(:atom_count) == atoms
    end
  end
end
