defmodule CodingAdventures.BoardVm.Asm do
  @moduledoc """
  A label assembler for BVM1, the Elixir twin of the Rust `board-vm-asm`.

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

  and it works out the offsets in two passes:

      pass 1: lay out every instruction; record each label's byte position
              (every branch is exactly 2 bytes, so positions are final)
      pass 2: encode; a branch at `ip` to label `L` gets
              offset = position(L) - (ip + 2)

  The offset is a signed byte, so a target must lie within -128..127 bytes of
  the end of the branch. One that does not fit is an error, never a wrapped
  offset that jumps somewhere else.

  Everything here is plain data, so Erlang calls it directly:

      'Elixir.CodingAdventures.BoardVm.Asm':assemble(
          [{push_u8, 2}, {push_u8, 1}, {call_u8, 1}, drop, halt],
          \#{max_stack => 2, capabilities => [1]}).
  """

  alias CodingAdventures.BoardVm.{Bvm1, Op, Validator}

  @branches %{jump: :jump_s8, jump_if_false: :jump_if_false_s8, jump_if_true: :jump_if_true_s8}

  @doc """
  Resolve labels and return the code section alone.

  Errors, in the order the Rust assembler reports them:
  `:raw_branch` (a `jump_*_s8` instruction given directly — use the label
  forms), `{:label_rebound, name}`, then during encoding
  `{:unbound_label, name}` or `{:branch_out_of_range, ip, distance}`.
  """
  @spec assemble_code([term()]) :: {:ok, binary()} | {:error, term()}
  def assemble_code(items) when is_list(items) do
    with :ok <- check_items(items, MapSet.new()) do
      positions = layout(items, 0, %{})
      encode(items, positions, 0, [])
    end
  end

  # Raw branches and rebound labels are caught before layout, so the first
  # one in program order is the one reported.
  defp check_items([], _bound), do: :ok

  defp check_items([{:label, name} | rest], bound) do
    if MapSet.member?(bound, name),
      do: {:error, {:label_rebound, name}},
      else: check_items(rest, MapSet.put(bound, name))
  end

  defp check_items([{kind, _name} | rest], bound) when is_map_key(@branches, kind),
    do: check_items(rest, bound)

  defp check_items([item | rest], bound) do
    cond do
      Op.branch?(item) -> {:error, :raw_branch}
      encodable?(item) -> check_items(rest, bound)
      true -> {:error, {:invalid_instruction, item}}
    end
  end

  defp encodable?(item) do
    _ = Op.encode(item)
    true
  rescue
    ArgumentError -> false
  end

  defp layout([], _ip, positions), do: positions
  defp layout([{:label, name} | rest], ip, pos), do: layout(rest, ip, Map.put(pos, name, ip))

  defp layout([{kind, _name} | rest], ip, pos) when is_map_key(@branches, kind),
    do: layout(rest, ip + 2, pos)

  defp layout([op | rest], ip, pos), do: layout(rest, ip + Op.encoded_len(op), pos)

  defp encode([], _positions, _ip, acc), do: {:ok, acc |> Enum.reverse() |> IO.iodata_to_binary()}

  defp encode([{:label, _} | rest], positions, ip, acc), do: encode(rest, positions, ip, acc)

  defp encode([{kind, name} | rest], positions, ip, acc) when is_map_key(@branches, kind) do
    case Map.fetch(positions, name) do
      :error ->
        {:error, {:unbound_label, name}}

      {:ok, target} ->
        distance = target - (ip + 2)

        if distance in -128..127 do
          bytes = Op.encode({Map.fetch!(@branches, kind), distance})
          encode(rest, positions, ip + 2, [bytes | acc])
        else
          {:error, {:branch_out_of_range, ip, distance}}
        end
    end
  end

  defp encode([op | rest], positions, ip, acc) do
    bytes = Op.encode(op)
    encode(rest, positions, ip + byte_size(bytes), [bytes | acc])
  end

  @doc """
  Assemble, wrap in a BVM1 header and validate.

  Options (a keyword list or a map, so Erlang can pass a map):

  * `:max_stack` (required) — the module's declared stack need;
  * `:flags` — module flags, default `0`;
  * `:const_pool` — constant-pool bytes for `PUSH_BYTES`, default `<<>>`;
  * `:capabilities` — the callable capability ids to validate against
    (default: GPIO and time, the Rust `CapabilitySet::blink_mvp`);
  * `:board_max_stack` — the board's stack limit, default `32`.

  Returns `{:ok, module_binary}` — already validated — or `{:error, reason}`
  where reason is an assembly error or `{:validate, reason}`.
  """
  @spec assemble([term()], keyword() | map()) :: {:ok, binary()} | {:error, term()}
  def assemble(items, opts) do
    opts = Map.new(opts)
    max_stack = Map.fetch!(opts, :max_stack)
    flags = Map.get(opts, :flags, 0)
    pool = Map.get(opts, :const_pool, <<>>)

    caps =
      Map.get_lazy(opts, :capabilities, fn ->
        CodingAdventures.BoardVm.Capability.ids_for_families([:gpio_digital, :time])
      end)

    board_max_stack = Map.get(opts, :board_max_stack, 32)

    with {:ok, code} <- assemble_code(items) do
      module = %{flags: flags, max_stack: max_stack, code: code, const_pool: pool}
      binary = Bvm1.encode(module)

      case Validator.validate(module, caps, board_max_stack) do
        :ok -> {:ok, binary}
        {:error, reason} -> {:error, {:validate, reason}}
      end
    end
  end
end
