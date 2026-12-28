defmodule CodingAdventures.BoardVm.Asm do
  @moduledoc """
  Assemble, validate and disassemble BVM1 programs, written as plain data.

  Writing bytecode by hand means counting bytes for every jump: a branch's
  offset is measured from the *end* of the branch instruction, and inserting
  one instruction anywhere shifts every later target. The assembler does the
  counting. You give it a list of items:

      [
        {:push_u8, 3}, {:local_set, 0},
        {:label, :top},
        {:local_get, 0}, {:push_u8, 1}, :sub_u32, {:local_set, 0},
        {:local_get, 0}, :nez_u32,
        {:jump_if_true, :top},
        {:local_get, 0}, :return_top
      ]

  and gets back a validated BVM1 module.

  ## Who does what

  The bytes come from Rust, from the same `board-vm-asm` and
  `board-vm-language-core` every Board VM SDK uses, through
  `CodingAdventures.BoardVm.Native`. This module does only what Rust cannot:
  it lets you name labels with any Elixir term (`:top`, `{:loop, 3}`, a
  reference) and reports errors with your names. Rust numbers labels; this
  module numbers yours in order of first appearance and translates back.

  | Step | Where |
  |---|---|
  | label names → numbers, and back in errors | here |
  | instruction terms → `board_vm_ir::Op` | Rust |
  | two-pass layout, signed 8-bit branch offsets | Rust (`board_vm_asm::Assembler`) |
  | BVM1 header, ULEB128 lengths, constant pool | Rust (`build_raw_module`) |
  | validation (stack, locals, jumps, pool, capabilities) | Rust (`board_vm_ir::validate`) |

  ## Instructions

      :halt | :nop | :push_false | :push_true | {:push_u8, n} | {:push_u16, n}
      | {:push_u32, n} | {:push_i16, n} | {:push_bytes, offset, len} | :dup
      | :drop | :swap | :over | {:call_u8, id} | {:call_u16, id} | :return_top
      | {:local_get, i} | {:local_set, i} | :add_u32 | :sub_u32 | :mul_u32
      | :and_u32 | :or_u32 | :xor_u32 | :shl_u32 | :shr_u32 | :eq_u32
      | :lt_u32 | :nez_u32 | :bool_to_u32

  plus `{:label, name}`, `{:jump, name}`, `{:jump_if_false, name}` and
  `{:jump_if_true, name}`. Raw branches (`{:jump_s8, off}` …) appear in
  `disassemble/1` output but are refused as input (`:raw_branch`): offsets
  are the assembler's job.

  Everything here is plain data, so Erlang calls it directly:

      'Elixir.CodingAdventures.BoardVm.Asm':assemble(
          [{push_u8, 2}, {push_u8, 1}, {call_u8, 1}, drop, halt],
          \#{max_stack => 2, capabilities => [1]}).
  """

  alias CodingAdventures.BoardVm.{Capability, Native}

  @branch_kinds [:label, :jump, :jump_if_false, :jump_if_true]

  @doc """
  Assemble, wrap in a BVM1 header and validate.

  Options (a keyword list or a map, so Erlang can pass a map):

  * `:max_stack` (required): the module's declared stack need;
  * `:flags`: module flags, default `0`;
  * `:const_pool`: constant-pool bytes for `PUSH_BYTES`, default `<<>>`;
  * `:capabilities`: the callable capability ids to validate against
    (default: GPIO and time, the boards' `blink_mvp` set);
  * `:board_max_stack`: the board's stack limit, default `32`.

  Returns `{:ok, module}`, already validated, or `{:error, reason}`:

  * `{:invalid_instruction, item}`: not an instruction, or an operand out
    of range;
  * `:raw_branch`, `{:label_rebound, name}`, `{:unbound_label, name}`,
    `{:branch_out_of_range, ip, distance}`: assembler errors;
  * `{:validate, reason}`: what a board would refuse, for example
    `{:validate, {:stack_underflow, 4}}`.

  Raises `ArgumentError` for options of the wrong type, or for an item list
  that is not a proper list of at most 65,536 items.

      iex> {:ok, module} = CodingAdventures.BoardVm.Asm.assemble(
      ...>   [{:push_u8, 2}, {:push_u8, 1}, {:call_u8, 0x01}, :drop, :halt],
      ...>   max_stack: 2)
      iex> binary_part(module, 0, 4)
      "BVM1"
  """
  @spec assemble([term()], keyword() | map()) :: {:ok, binary()} | {:error, term()}
  def assemble(items, opts)
      when is_list(items) and (is_list(opts) or (is_map(opts) and not is_struct(opts))) do
    # length/1 raises ArgumentError for an improper list, as documented,
    # before the label pass walks it.
    _ = length(items)
    opts = Map.new(opts)

    max_stack =
      case Map.fetch(opts, :max_stack) do
        {:ok, n} -> n
        :error -> raise ArgumentError, "assemble/2 needs a :max_stack option"
      end

    flags = Map.get(opts, :flags, 0)
    pool = Map.get(opts, :const_pool, <<>>)

    caps =
      opts |> Map.get_lazy(:capabilities, &default_capabilities/0) |> enumerable!(:capabilities)

    board_max_stack = Map.get(opts, :board_max_stack, 32)

    {numbered, names} = number_labels(items)

    case Native.assemble(numbered, max_stack, flags, pool, caps, board_max_stack) do
      {:ok, module} -> {:ok, module}
      {:error, reason} -> {:error, rename(reason, names, items)}
    end
  end

  def assemble(items, opts) when is_list(items),
    do:
      raise(
        ArgumentError,
        "assemble/2 options must be a keyword list or map, got #{inspect(opts, limit: 5)}"
      )

  def assemble(items, _opts),
    do: raise(ArgumentError, "assemble/2 takes a list of items, got #{inspect(items, limit: 5)}")

  # Enumerable is implemented for every function, but only 2-arity ones
  # (the shape streams use) are enumerables.
  defp enumerable?(value) when is_function(value), do: is_function(value, 2)
  defp enumerable?(value), do: Enumerable.impl_for(value) != nil

  defp enumerable!(value, key) do
    if enumerable?(value),
      do: Enum.to_list(value),
      else: raise(ArgumentError, "#{key} must be enumerable, got #{inspect(value, limit: 5)}")
  end

  @doc """
  Validate a module the way a board would: against the exact capability ids
  it advertises and its stack limit. Returns `:ok` or `{:error, reason}`,
  where a malformed module is `{:module, reason}` (`:bad_magic`,
  `:trailing_bytes`, …).
  """
  @spec validate(binary(), Enumerable.t(), 0..255) :: :ok | {:error, term()}
  def validate(module, capability_ids, board_max_stack) when is_binary(module) do
    if enumerable?(capability_ids),
      do: Native.validate(module, Enum.to_list(capability_ids), board_max_stack),
      else: bad_validate!(module, capability_ids, board_max_stack)
  end

  def validate(module, capability_ids, board_max_stack),
    do: bad_validate!(module, capability_ids, board_max_stack)

  defp bad_validate!(module, capability_ids, board_max_stack),
    do:
      raise(
        ArgumentError,
        "validate/3 takes a module binary, a list or set of capability ids and a stack limit; " <>
          "got #{inspect({module, capability_ids, board_max_stack}, limit: 5, printable_limit: 32)}"
      )

  @doc """
  Decode a module into `%{flags:, max_stack:, code: [instruction], const_pool:}`.

      iex> {:ok, module} = CodingAdventures.BoardVm.Asm.assemble([:halt], max_stack: 1)
      iex> CodingAdventures.BoardVm.Asm.disassemble(module)
      {:ok, %{flags: 0, max_stack: 1, code: [:halt], const_pool: ""}}
  """
  @spec disassemble(binary()) :: {:ok, map()} | {:error, term()}
  def disassemble(module) when is_binary(module), do: Native.decode_module(module)

  @doc "`{pops, pushes}` for one instruction, from the Rust IR."
  @spec stack_effect(term()) :: {non_neg_integer(), non_neg_integer()}
  def stack_effect(item), do: Native.stack_effect(item)

  defp default_capabilities,
    do: Capability.ids_for_families([:gpio_digital, :time]) |> Enum.sort()

  # Give every label name a number, in order of first appearance, and
  # rewrite the label and branch items to use it. Anything else passes
  # through untouched for Rust to judge.
  defp number_labels(items) do
    {numbered, {_next, names}} =
      Enum.map_reduce(items, {0, %{}}, fn
        {kind, name}, {next, names} = acc when kind in @branch_kinds ->
          case Map.fetch(names, name) do
            {:ok, n} -> {{kind, n}, acc}
            :error -> {{kind, next}, {next + 1, Map.put(names, name, next)}}
          end

        item, acc ->
          {item, acc}
      end)

    {numbered, Map.new(names, fn {name, n} -> {n, name} end)}
  end

  # Errors name labels by number and instructions by their numbered form;
  # give the caller back their own terms.
  defp rename({:unbound_label, n}, names, _items), do: {:unbound_label, Map.get(names, n, n)}
  defp rename({:label_rebound, n}, names, _items), do: {:label_rebound, Map.get(names, n, n)}

  # No `{:invalid_instruction, {:jump, n}}` case: a label number is out of
  # range only past 65,536 labels, and the NIF refuses a list that long
  # before it reads a label.
  defp rename(reason, _names, _items), do: reason
end
