defmodule CodingAdventures.BoardVm.Validator do
  @moduledoc """
  Ahead-of-run validation of a BVM1 module, ported from the Rust IR's
  `validate` so a host can refuse a program *before* it costs a round trip.

  A board validates every module on `PROGRAM_END` and refuses a bad one. The
  host repeats the same checks locally for two reasons: an error is cheaper
  and clearer here than as a board `ERROR` frame, and a program that only
  fails on the board leaves the link mid-upload. Because the board is the
  authority, the checks must be *the same checks*, in the same order, with
  the same results — this module follows the Rust code line by line.

  ## One linear pass

  The validator walks the code once, front to back. For each instruction it
  checks, in order:

  1. it decodes (known opcode, complete immediate);
  2. its stack effect keeps the running depth in `0..max_stack`;
  3. a local index is below 8;
  4. a capability call names something the board supports;
  5. a `PUSH_BYTES` slice lies inside the constant pool and is ≤ 32 bytes;
  6. a branch lands inside the code on an instruction boundary (or exactly
     at the end).

  The depth simulation is *linear*: it does not follow branches. That is
  deliberately conservative (BVM02: "Static stack analysis may be
  conservative"), and it is what the board does, so it is what we do.

      depth  0  PUSH_U8 2      -> 1
             1  PUSH_U8 1      -> 2
             2  CALL gpio.open -> 1   (pops 2, pushes a handle)
             1  LOCAL_SET 0    -> 0
  """

  import Bitwise

  alias CodingAdventures.BoardVm.{Bvm1, Op}

  @max_locals 8
  @max_byte_buffer 32

  @doc "The number of local slots a run owns (BVM02 `MAX_LOCALS`)."
  def max_locals, do: @max_locals

  @doc "The largest portable byte buffer (BVM02)."
  def max_byte_buffer, do: @max_byte_buffer

  @doc """
  Validate a parsed module against the board's callable capability ids and
  its stack limit. Returns `:ok` or `{:error, reason}`.
  """
  @spec validate(Bvm1.t(), Enumerable.t(), non_neg_integer()) :: :ok | {:error, term()}
  def validate(%{max_stack: 0}, _caps, _board_max_stack), do: {:error, :max_stack_is_zero}

  def validate(%{max_stack: max_stack}, _caps, board_max_stack)
      when max_stack > board_max_stack,
      do: {:error, :declared_stack_too_large}

  def validate(%{code: code, const_pool: pool, flags: flags, max_stack: max_stack}, caps, _) do
    caps = MapSet.new(caps)
    starts = instruction_starts(code)
    depth = if (flags &&& Bvm1.flag_requests_persistent_handles()) != 0, do: 1, else: 0
    walk(code, 0, depth, %{caps: caps, pool: pool, max_stack: max_stack, starts: starts})
  end

  @doc "Parse then validate a module binary in one step."
  @spec validate_binary(binary(), Enumerable.t(), non_neg_integer()) :: :ok | {:error, term()}
  def validate_binary(bytes, caps, board_max_stack) do
    with {:ok, module} <- Bvm1.parse(bytes) do
      validate(module, caps, board_max_stack)
    end
  end

  defp walk(code, ip, _depth, _ctx) when ip >= byte_size(code), do: :ok

  defp walk(code, ip, depth, ctx) do
    with {:ok, op, next_ip} <- decode(code, ip),
         {:ok, depth} <- stack(op, ip, depth, ctx.max_stack),
         :ok <- local(op, ip),
         :ok <- capability(op, ctx.caps),
         :ok <- const_pool(op, ip, ctx.pool),
         :ok <- jump(op, next_ip, byte_size(code), ctx.starts) do
      walk(code, next_ip, depth, ctx)
    end
  end

  defp decode(code, ip) do
    case Op.decode(code, ip) do
      {:ok, _, _} = ok -> ok
      {:error, reason} -> {:error, {:decode, reason}}
    end
  end

  defp stack(op, ip, depth, max_stack) do
    {pops, pushes} = Op.stack_effect(op)

    cond do
      depth < pops -> {:error, {:stack_underflow, ip}}
      depth - pops + pushes > max_stack -> {:error, {:stack_overflow, ip}}
      true -> {:ok, depth - pops + pushes}
    end
  end

  defp local({op, index}, ip) when op in [:local_get, :local_set] and index >= @max_locals,
    do: {:error, {:local_out_of_range, ip}}

  defp local(_op, _ip), do: :ok

  defp capability(op, caps) do
    case Op.called_capability(op) do
      nil -> :ok
      id -> if MapSet.member?(caps, id), do: :ok, else: {:error, {:unsupported_capability, id}}
    end
  end

  defp const_pool({:push_bytes, _offset, len}, ip, _pool) when len > @max_byte_buffer,
    do: {:error, {:byte_buffer_too_large, ip}}

  defp const_pool({:push_bytes, offset, len}, ip, pool) when offset + len > byte_size(pool),
    do: {:error, {:const_pool_out_of_bounds, ip}}

  defp const_pool(_op, _ip, _pool), do: :ok

  defp jump({kind, offset}, next_ip, code_len, starts)
       when kind in [:jump_s8, :jump_if_false_s8, :jump_if_true_s8] do
    target = next_ip + offset

    cond do
      # Rust's checked arithmetic underflows here and reports target 0.
      target < 0 -> {:error, {:jump_target_out_of_bounds, 0}}
      target > code_len -> {:error, {:jump_target_out_of_bounds, target}}
      target == code_len -> :ok
      MapSet.member?(starts, target) -> :ok
      true -> {:error, {:jump_target_not_boundary, target}}
    end
  end

  defp jump(_op, _next_ip, _code_len, _starts), do: :ok

  # Every position where an instruction starts, found by decoding from 0. A
  # position that fails to decode is still a start (an instruction begins
  # there, it is just broken); nothing after it is.
  defp instruction_starts(code), do: instruction_starts(code, 0, MapSet.new())

  defp instruction_starts(code, ip, acc) when ip >= byte_size(code), do: acc

  defp instruction_starts(code, ip, acc) do
    acc = MapSet.put(acc, ip)

    case Op.decode(code, ip) do
      {:ok, _op, next} -> instruction_starts(code, next, acc)
      {:error, _} -> acc
    end
  end
end
