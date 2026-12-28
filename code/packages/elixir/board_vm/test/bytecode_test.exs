defmodule CodingAdventures.BoardVm.BytecodeTest do
  # Unit tests for the BVM1 layer: instruction encoding, the module
  # container, the validator and the assembler. Each error case names the
  # one rule it breaks, in the order the Rust validator checks them.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm.{Asm, Bvm1, Capability, Op, Uleb128, Validator}

  doctest CodingAdventures.BoardVm.Op
  doctest CodingAdventures.BoardVm.Bvm1

  @gpio_time Capability.ids_for_families([:gpio_digital, :time])

  # One of every instruction with operands at their edges.
  @every_op [
              :halt,
              :nop,
              :push_false,
              :push_true,
              {:push_u8, 0},
              {:push_u8, 255},
              {:push_u16, 0xFFFF},
              {:push_u32, 0xFFFF_FFFF},
              {:push_i16, -0x8000},
              {:push_i16, 0x7FFF},
              {:push_bytes, 0xFFFF, 255},
              :dup,
              :drop,
              :swap,
              :over,
              {:local_get, 7},
              {:local_set, 0},
              {:jump_s8, -128},
              {:jump_if_false_s8, 127},
              {:jump_if_true_s8, 0},
              {:call_u8, 0x01},
              {:call_u16, 0x1234},
              :return_top
            ] ++
              ~w(add_u32 sub_u32 mul_u32 and_u32 or_u32 xor_u32 shl_u32 shr_u32 eq_u32 lt_u32 nez_u32 bool_to_u32)a

  describe "Op" do
    test "every instruction round-trips through encode and decode" do
      for op <- @every_op do
        bytes = Op.encode(op)
        assert byte_size(bytes) == Op.encoded_len(op)
        assert Op.decode(bytes, 0) == {:ok, op, byte_size(bytes)}
      end

      code = Op.encode_all(@every_op)
      assert {:ok, decoded} = Op.decode_all(code)
      assert Enum.map(decoded, &elem(&1, 1)) == @every_op
    end

    test "encode refuses operands that do not fit" do
      for bad <- [
            {:push_u8, 256},
            {:push_u8, -1},
            {:push_u16, 0x1_0000},
            {:push_u32, 0x1_0000_0000},
            {:push_i16, 0x8000},
            {:push_bytes, 0x1_0000, 0},
            {:local_get, 256},
            {:jump_s8, 128},
            {:jump_s8, -129},
            {:call_u16, -1},
            {:push_u8, :x},
            :not_an_op,
            {:frobnicate, 1}
          ] do
        assert_raise ArgumentError, fn -> Op.encode(bad) end
      end
    end

    test "decode reports truncation and unknown opcodes" do
      assert Op.decode(<<0x13, 1>>, 0) == {:error, :unexpected_eof}
      assert Op.decode(<<0x14, 1, 2, 3>>, 0) == {:error, :unexpected_eof}
      assert Op.decode(<<0x16, 1, 2>>, 0) == {:error, :unexpected_eof}
      assert Op.decode(<<>>, 0) == {:error, :unexpected_eof}
      assert Op.decode(<<0x02>>, 0) == {:error, {:unknown_opcode, 0x02}}
      assert Op.decode(<<0xFF>>, 0) == {:error, {:unknown_opcode, 0xFF}}
      assert Op.decode_all(<<0x00, 0x7F>>) == {:error, {1, {:unknown_opcode, 0x7F}}}
    end

    test "stack effects match BVM02" do
      assert Op.stack_effect(:halt) == {0, 0}
      assert Op.stack_effect(:dup) == {1, 2}
      assert Op.stack_effect(:over) == {2, 3}
      assert Op.stack_effect(:swap) == {2, 2}
      assert Op.stack_effect(:add_u32) == {2, 1}
      assert Op.stack_effect(:lt_u32) == {2, 1}
      assert Op.stack_effect(:nez_u32) == {1, 1}
      assert Op.stack_effect({:jump_if_true_s8, 0}) == {1, 0}
      assert Op.stack_effect({:jump_s8, 0}) == {0, 0}
      # gpio.open (u8 pin, u8 mode) -> handle; gpio.write (handle, bool) -> unit
      assert Op.stack_effect({:call_u8, 0x01}) == {2, 1}
      assert Op.stack_effect({:call_u8, 0x02}) == {2, 0}
    end

    test "capability and branch classification" do
      assert Op.called_capability({:call_u16, 0x20}) == 0x20
      assert Op.called_capability(:nop) == nil
      assert Op.branch?({:jump_s8, 1})
      refute Op.branch?({:call_u8, 1})
      assert :halt in Op.bare_instructions()
    end
  end

  describe "Uleb128" do
    test "encodes the u32 range minimally" do
      assert Uleb128.encode(0) == <<0>>
      assert Uleb128.encode(127) == <<127>>
      assert Uleb128.encode(128) == <<0x80, 1>>
      assert Uleb128.encode(0xFFFF_FFFF) == <<0xFF, 0xFF, 0xFF, 0xFF, 0x0F>>
      assert_raise ArgumentError, fn -> Uleb128.encode(-1) end
      assert_raise ArgumentError, fn -> Uleb128.encode(0x1_0000_0000) end
    end

    test "protocol decoding" do
      assert Uleb128.decode_protocol(<<0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 9>>) ==
               {:ok, 0xFFFF_FFFF, <<9>>}

      assert Uleb128.decode_protocol(<<0xFF, 0xFF, 0xFF, 0xFF, 0x10>>) == {:error, :uleb_overflow}
      assert Uleb128.decode_protocol(<<0x80, 0x80>>) == {:error, :truncated_uleb}
      assert Uleb128.decode_protocol(<<>>) == {:error, :truncated_uleb}
      assert Uleb128.decode_protocol(<<0x80, 0x80, 0x80, 0x80, 0x80>>) == {:error, :uleb_overflow}
    end

    test "module decoding" do
      assert Uleb128.decode_module(<<0x80, 0x01>>) == {:ok, 128, <<>>}
      assert Uleb128.decode_module(<<0x80>>) == {:error, :truncated_uleb}
      assert Uleb128.decode_module(<<0xFF, 0xFF, 0xFF, 0xFF, 0x1F>>) == {:error, :truncated_uleb}
    end
  end

  describe "Bvm1" do
    @module %{flags: 0, max_stack: 2, code: <<0x12, 1, 0x50>>, const_pool: <<>>}

    test "encode and parse are inverse" do
      bytes = Bvm1.encode(@module)
      assert bytes == <<"BVM1", 1, 0, 2, 0, 3, 0x12, 1, 0x50, 0>>
      assert Bvm1.parse(bytes) == {:ok, @module}

      with_pool = %{@module | flags: 0b111, const_pool: "abc"}
      assert with_pool |> Bvm1.encode() |> Bvm1.parse() == {:ok, with_pool}
      assert Bvm1.encode(Map.delete(@module, :const_pool)) == bytes
    end

    test "encode refuses reserved flags and oversized stacks" do
      assert_raise ArgumentError, fn -> Bvm1.encode(%{@module | flags: 0b1000}) end
      assert_raise ArgumentError, fn -> Bvm1.encode(%{@module | flags: -1}) end
      assert_raise ArgumentError, fn -> Bvm1.encode(%{@module | max_stack: 256}) end
    end

    test "parse errors follow the header order" do
      good = Bvm1.encode(@module)
      assert Bvm1.parse(<<"BVM1", 1, 0>>) == {:error, :too_short}

      assert Bvm1.parse(<<"BVM2", binary_part(good, 4, byte_size(good) - 4)::binary>>) ==
               {:error, :bad_magic}

      assert Bvm1.parse(<<"BVM1", 2, 0, 2, 0, 0, 0>>) == {:error, {:unsupported_version, 2}}
      assert Bvm1.parse(<<"BVM1", 1, 0x18, 2, 0, 0, 0>>) == {:error, {:reserved_flags, 0x18}}
      assert Bvm1.parse(<<"BVM1", 1, 0, 2, 9, 0, 0>>) == {:error, {:reserved_header_byte, 9}}
      assert Bvm1.parse(<<"BVM1", 1, 0, 2, 0, 0x80, 0x80, 0>>) == {:error, :truncated_uleb}
      assert Bvm1.parse(<<"BVM1", 1, 0, 2, 0, 5, 0>>) == {:error, :length_out_of_bounds}
      assert Bvm1.parse(<<good::binary, 0>>) == {:error, :trailing_bytes}
    end

    test "flag names" do
      assert Bvm1.flag_may_run_forever() == 1
      assert Bvm1.flag_uses_events() == 2
      assert Bvm1.flag_requests_persistent_handles() == 4
    end
  end

  describe "Validator" do
    defp module(code, opts \\ []) do
      %{
        flags: Keyword.get(opts, :flags, 0),
        max_stack: Keyword.get(opts, :max_stack, 4),
        code: Op.encode_all(code),
        const_pool: Keyword.get(opts, :pool, <<>>)
      }
    end

    defp check(code, opts \\ []), do: Validator.validate(module(code, opts), @gpio_time, 32)

    test "accepts a well-formed program" do
      assert check([{:push_u8, 2}, {:push_u8, 1}, {:call_u8, 0x01}, :drop, :halt]) == :ok
    end

    test "module-level limits come first" do
      assert check([:halt], max_stack: 0) == {:error, :max_stack_is_zero}

      assert Validator.validate(module([:halt], max_stack: 33), @gpio_time, 32) ==
               {:error, :declared_stack_too_large}
    end

    test "stack discipline" do
      assert check([:drop]) == {:error, {:stack_underflow, 0}}
      assert check([:push_true, :push_true], max_stack: 1) == {:error, {:stack_overflow, 1}}
      # The persistent-handles flag starts the stack at depth one.
      assert check([:drop, :halt], flags: 0b100) == :ok
    end

    test "locals, capabilities and the constant pool" do
      assert Validator.max_locals() == 8
      assert check([{:local_get, 8}]) == {:error, {:local_out_of_range, 0}}

      assert check([{:push_u8, 1}, {:push_u8, 1}, {:call_u8, 0x20}]) ==
               {:error, {:unsupported_capability, 0x20}}

      assert check([{:push_bytes, 0, 3}, :drop], pool: "abc") == :ok

      assert check([{:push_bytes, 1, 3}, :drop], pool: "abc") ==
               {:error, {:const_pool_out_of_bounds, 0}}

      big = Validator.max_byte_buffer() + 1

      assert check([{:push_bytes, 0, big}], pool: :binary.copy(<<0>>, big)) ==
               {:error, {:byte_buffer_too_large, 0}}
    end

    test "jump targets" do
      # A jump to the end of the code is a legal exit.
      assert check([{:jump_s8, 0}]) == :ok
      assert check([{:jump_s8, 1}]) == {:error, {:jump_target_out_of_bounds, 3}}
      assert check([{:jump_s8, -3}]) == {:error, {:jump_target_out_of_bounds, 0}}

      assert check([{:push_u16, 1}, :drop, {:jump_s8, -5}]) ==
               {:error, {:jump_target_not_boundary, 1}}

      assert check([{:push_u16, 1}, :drop, {:jump_s8, -6}]) == :ok
    end

    test "decode errors are tagged, and a broken instruction is still a start" do
      bad = %{flags: 0, max_stack: 4, code: <<0x30, 0x00, 0x02>>, const_pool: <<>>}
      assert Validator.validate(bad, @gpio_time, 32) == {:error, {:decode, {:unknown_opcode, 2}}}

      truncated = %{flags: 0, max_stack: 4, code: <<0x13, 1>>, const_pool: <<>>}
      assert Validator.validate(truncated, @gpio_time, 32) == {:error, {:decode, :unexpected_eof}}
    end

    test "validate_binary parses first" do
      assert Validator.validate_binary(Bvm1.encode(module([:halt])), @gpio_time, 32) == :ok
      assert Validator.validate_binary("nope", @gpio_time, 32) == {:error, :too_short}
    end
  end

  describe "Asm" do
    test "resolves labels to relative offsets, forwards and backwards" do
      items = [
        {:label, :top},
        :push_true,
        {:jump_if_false, :done},
        {:jump, :top},
        {:label, :done},
        :halt
      ]

      assert {:ok, code} = Asm.assemble_code(items)

      assert Op.decode_all(code) ==
               {:ok,
                [{0, :push_true}, {1, {:jump_if_false_s8, 2}}, {3, {:jump_s8, -5}}, {5, :halt}]}

      assert {:ok, _} = Asm.assemble_code([{:jump_if_true, 1}, {:label, 1}])
    end

    test "assembly errors" do
      assert Asm.assemble_code([{:jump_s8, 0}]) == {:error, :raw_branch}
      assert Asm.assemble_code([{:label, 1}, {:label, 1}]) == {:error, {:label_rebound, 1}}
      assert Asm.assemble_code([{:jump, 9}]) == {:error, {:unbound_label, 9}}

      assert Asm.assemble_code([{:push_u8, 300}]) ==
               {:error, {:invalid_instruction, {:push_u8, 300}}}

      far = [{:jump, :end}] ++ List.duplicate(:nop, 200) ++ [{:label, :end}]
      assert {:error, {:branch_out_of_range, 0, 200}} = Asm.assemble_code(far)
    end

    test "assemble builds and validates a module" do
      assert {:ok, bytes} = Asm.assemble([{:push_u8, 1}, :return_top], max_stack: 1)
      assert bytes == Bvm1.encode(%{flags: 0, max_stack: 1, code: <<0x12, 1, 0x50>>})

      assert {:ok, _} = Asm.assemble([:halt], %{max_stack: 1, flags: 1, const_pool: "x"})

      assert Asm.assemble([:drop], max_stack: 1) ==
               {:error, {:validate, {:stack_underflow, 0}}}

      assert Asm.assemble([:halt], max_stack: 40, board_max_stack: 32) ==
               {:error, {:validate, :declared_stack_too_large}}

      assert Asm.assemble([{:push_u8, 1}, {:push_u8, 1}, {:call_u8, 0x01}],
               max_stack: 2,
               capabilities: []
             ) ==
               {:error, {:validate, {:unsupported_capability, 0x01}}}

      assert {:error, {:unbound_label, :x}} = Asm.assemble([{:jump, :x}], max_stack: 1)
    end
  end

  describe "Capability" do
    test "the table is consistent" do
      for cap <- Capability.all() do
        assert Capability.fetch(cap.id) == cap
        assert Capability.id(cap.name) == cap.id
        {pops, pushes} = Capability.stack_effect(cap.id)
        assert pops >= 0 and pushes in [0, 1]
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
        %{id: 0x01, flags: 0x0001},
        %{id: 0x7001, flags: 0x0000}
      ]

      assert Capability.callable_ids(descriptors) == MapSet.new([0x01])
    end

    test "DSL names" do
      assert Capability.dsl_name(Capability.fetch(0x10)) == :sleep_ms
      assert Capability.dsl_name(Capability.fetch(0x01)) == :gpio_open
    end
  end
end
