defmodule CodingAdventures.BoardVm.Op do
  @moduledoc """
  One BVM1 instruction: encode it to bytes, decode it from bytes.

  Board VM bytecode is a stack machine with one-byte opcodes and small
  little-endian immediates (BVM02). In Elixir an instruction is a plain term:
  an atom when it has no operand, a tuple when it has one.

      :dup                     <<0x20>>
      {:push_u8, 13}           <<0x12, 13>>
      {:push_u16, 250}         <<0x13, 250, 0>>          # little-endian
      {:jump_s8, -20}          <<0x30, 0xEC>>            # signed byte
      {:call_u8, 0x01}         <<0x40, 0x01>>            # gpio.open

  The bit syntax makes each row of BVM02's opcode table one line of code:
  `<<0x13, value::little-16>>` is the spec's `PUSH_U16 u16_le`, and the same
  pattern, used on the left of a match, decodes it. Encoding and decoding are
  therefore two readings of a single table, which is the best guarantee that
  they are inverses.

  ## The table

  | Opcode | Instruction            | Operand       | Bytes |
  |-------:|------------------------|---------------|------:|
  | `0x00` | `:halt`                |               | 1 |
  | `0x01` | `:nop`                 |               | 1 |
  | `0x10` | `:push_false`          |               | 1 |
  | `0x11` | `:push_true`           |               | 1 |
  | `0x12` | `{:push_u8, n}`        | u8            | 2 |
  | `0x13` | `{:push_u16, n}`       | u16 le        | 3 |
  | `0x14` | `{:push_u32, n}`       | u32 le        | 5 |
  | `0x15` | `{:push_i16, n}`       | i16 le        | 3 |
  | `0x16` | `{:push_bytes, o, l}`  | u16 le, u8    | 4 |
  | `0x20`..`0x23` | `:dup :drop :swap :over` |     | 1 |
  | `0x24` | `{:local_get, i}`      | u8            | 2 |
  | `0x25` | `{:local_set, i}`      | u8            | 2 |
  | `0x30` | `{:jump_s8, off}`      | i8            | 2 |
  | `0x31` | `{:jump_if_false_s8, off}` | i8        | 2 |
  | `0x32` | `{:jump_if_true_s8, off}`  | i8        | 2 |
  | `0x40` | `{:call_u8, id}`       | u8            | 2 |
  | `0x41` | `{:call_u16, id}`      | u16 le        | 3 |
  | `0x50` | `:return_top`          |               | 1 |
  | `0x60`..`0x6B` | `:add_u32` ... `:bool_to_u32` |  | 1 |
  """

  import Bitwise

  alias CodingAdventures.BoardVm.Capability

  @type t ::
          atom()
          | {:push_u8 | :push_u16 | :push_u32 | :push_i16, integer()}
          | {:push_bytes, non_neg_integer(), non_neg_integer()}
          | {:local_get | :local_set, non_neg_integer()}
          | {:jump_s8 | :jump_if_false_s8 | :jump_if_true_s8, integer()}
          | {:call_u8 | :call_u16, non_neg_integer()}

  # Instructions with no operand, by opcode. Kept as data so that encode,
  # decode and the list of valid atoms are all derived from one place.
  @bare %{
    0x00 => :halt,
    0x01 => :nop,
    0x10 => :push_false,
    0x11 => :push_true,
    0x20 => :dup,
    0x21 => :drop,
    0x22 => :swap,
    0x23 => :over,
    0x50 => :return_top,
    0x60 => :add_u32,
    0x61 => :sub_u32,
    0x62 => :mul_u32,
    0x63 => :and_u32,
    0x64 => :or_u32,
    0x65 => :xor_u32,
    0x66 => :shl_u32,
    0x67 => :shr_u32,
    0x68 => :eq_u32,
    0x69 => :lt_u32,
    0x6A => :nez_u32,
    0x6B => :bool_to_u32
  }
  @bare_codes Map.new(@bare, fn {code, name} -> {name, code} end)

  @binary_u32 [:add_u32, :sub_u32, :mul_u32, :and_u32, :or_u32, :xor_u32, :shl_u32, :shr_u32]
  @compare_u32 [:eq_u32, :lt_u32]

  @doc "The instruction atoms that take no operand."
  @spec bare_instructions() :: [atom()]
  def bare_instructions, do: Map.values(@bare)

  @doc """
  Encode one instruction. Raises `ArgumentError` for an operand outside its
  field's range: silently truncating `{:push_u8, 256}` to `0` would be the
  worst possible behaviour for an encoder whose whole job is exact bytes.

      iex> CodingAdventures.BoardVm.Op.encode({:push_u16, 250})
      <<0x13, 0xFA, 0x00>>
  """
  @spec encode(t()) :: binary()
  def encode(op) when is_atom(op) do
    case Map.fetch(@bare_codes, op) do
      {:ok, code} -> <<code>>
      :error -> raise ArgumentError, "unknown instruction #{inspect(op)}"
    end
  end

  def encode({:push_u8, n}), do: <<0x12, u!(n, 8)>>
  def encode({:push_u16, n}), do: <<0x13, u!(n, 16)::little-16>>
  def encode({:push_u32, n}), do: <<0x14, u!(n, 32)::little-32>>
  def encode({:push_i16, n}), do: <<0x15, s!(n, 16)::little-signed-16>>
  def encode({:push_bytes, o, l}), do: <<0x16, u!(o, 16)::little-16, u!(l, 8)>>
  def encode({:local_get, i}), do: <<0x24, u!(i, 8)>>
  def encode({:local_set, i}), do: <<0x25, u!(i, 8)>>
  def encode({:jump_s8, off}), do: <<0x30, s!(off, 8)::signed-8>>
  def encode({:jump_if_false_s8, off}), do: <<0x31, s!(off, 8)::signed-8>>
  def encode({:jump_if_true_s8, off}), do: <<0x32, s!(off, 8)::signed-8>>
  def encode({:call_u8, id}), do: <<0x40, u!(id, 8)>>
  def encode({:call_u16, id}), do: <<0x41, u!(id, 16)::little-16>>
  def encode(other), do: raise(ArgumentError, "unknown instruction #{inspect(other)}")

  defp u!(n, bits) when is_integer(n) and n >= 0 and n < 1 <<< bits, do: n

  defp u!(n, bits),
    do: raise(ArgumentError, "operand #{inspect(n)} does not fit an unsigned #{bits}-bit field")

  defp s!(n, bits) when is_integer(n) and n >= -(1 <<< (bits - 1)) and n < 1 <<< (bits - 1),
    do: n

  defp s!(n, bits),
    do: raise(ArgumentError, "operand #{inspect(n)} does not fit a signed #{bits}-bit field")

  @doc "Encode a list of instructions into one code binary."
  @spec encode_all([t()]) :: binary()
  def encode_all(ops), do: ops |> Enum.map(&encode/1) |> IO.iodata_to_binary()

  @doc """
  Size in bytes of an instruction once encoded (opcode plus immediate).
  Branches are always 2, which is what lets the assembler lay out every
  label in a single pass.
  """
  @spec encoded_len(t()) :: pos_integer()
  def encoded_len({op, _})
      when op in [:push_u8, :local_get, :local_set, :jump_s8, :jump_if_false_s8] or
             op in [:jump_if_true_s8, :call_u8],
      do: 2

  def encoded_len({op, _}) when op in [:push_u16, :push_i16, :call_u16], do: 3
  def encoded_len({:push_bytes, _, _}), do: 4
  def encoded_len({:push_u32, _}), do: 5
  def encoded_len(_), do: 1

  @doc """
  Decode the instruction starting at byte `ip` of `code`.

  Returns `{:ok, op, next_ip}`, `{:error, :unexpected_eof}` when the opcode
  or its immediate runs past the end, or `{:error, {:unknown_opcode, byte}}`.

      iex> CodingAdventures.BoardVm.Op.decode(<<0x12, 0x0D, 0x30, 0xEC>>, 2)
      {:ok, {:jump_s8, -20}, 4}
  """
  @spec decode(binary(), non_neg_integer()) ::
          {:ok, t(), non_neg_integer()} | {:error, term()}
  def decode(code, ip) when is_binary(code) and is_integer(ip) and ip >= 0 do
    case code do
      <<_::binary-size(ip), rest::binary>> -> decode_at(rest, ip)
      _ -> {:error, :unexpected_eof}
    end
  end

  defp decode_at(<<>>, _ip), do: {:error, :unexpected_eof}
  defp decode_at(<<0x12, n, _::binary>>, ip), do: {:ok, {:push_u8, n}, ip + 2}
  defp decode_at(<<0x13, n::little-16, _::binary>>, ip), do: {:ok, {:push_u16, n}, ip + 3}
  defp decode_at(<<0x14, n::little-32, _::binary>>, ip), do: {:ok, {:push_u32, n}, ip + 5}

  defp decode_at(<<0x15, n::little-signed-16, _::binary>>, ip),
    do: {:ok, {:push_i16, n}, ip + 3}

  defp decode_at(<<0x16, o::little-16, l, _::binary>>, ip),
    do: {:ok, {:push_bytes, o, l}, ip + 4}

  defp decode_at(<<0x24, i, _::binary>>, ip), do: {:ok, {:local_get, i}, ip + 2}
  defp decode_at(<<0x25, i, _::binary>>, ip), do: {:ok, {:local_set, i}, ip + 2}
  defp decode_at(<<0x30, o::signed-8, _::binary>>, ip), do: {:ok, {:jump_s8, o}, ip + 2}

  defp decode_at(<<0x31, o::signed-8, _::binary>>, ip),
    do: {:ok, {:jump_if_false_s8, o}, ip + 2}

  defp decode_at(<<0x32, o::signed-8, _::binary>>, ip),
    do: {:ok, {:jump_if_true_s8, o}, ip + 2}

  defp decode_at(<<0x40, id, _::binary>>, ip), do: {:ok, {:call_u8, id}, ip + 2}
  defp decode_at(<<0x41, id::little-16, _::binary>>, ip), do: {:ok, {:call_u16, id}, ip + 3}

  defp decode_at(<<code, _::binary>>, ip) do
    case Map.fetch(@bare, code) do
      {:ok, op} ->
        {:ok, op, ip + 1}

      :error ->
        # A known opcode whose immediate is cut short falls through every
        # clause above; only a truly unknown byte is an unknown opcode.
        if code in [0x12, 0x13, 0x14, 0x15, 0x16, 0x24, 0x25, 0x30, 0x31, 0x32, 0x40, 0x41],
          do: {:error, :unexpected_eof},
          else: {:error, {:unknown_opcode, code}}
    end
  end

  @doc """
  Decode a whole code section into `[{ip, op}]`, or the first error as
  `{:error, {ip, reason}}`.
  """
  @spec decode_all(binary()) :: {:ok, [{non_neg_integer(), t()}]} | {:error, term()}
  def decode_all(code), do: decode_all(code, 0, [])

  defp decode_all(code, ip, acc) when ip >= byte_size(code), do: {:ok, Enum.reverse(acc)}

  defp decode_all(code, ip, acc) do
    case decode(code, ip) do
      {:ok, op, next} -> decode_all(code, next, [{ip, op} | acc])
      {:error, reason} -> {:error, {ip, reason}}
    end
  end

  @doc """
  `{pops, pushes}` for an instruction, identical to the Rust IR's
  `stack_effect`. Branches report the fall-through path; a conditional
  branch pops its condition on both paths.
  """
  @spec stack_effect(t()) :: {non_neg_integer(), non_neg_integer()}
  def stack_effect(op) when op in [:halt, :nop], do: {0, 0}
  def stack_effect({:jump_s8, _}), do: {0, 0}
  def stack_effect(op) when op in [:push_false, :push_true], do: {0, 1}
  def stack_effect({op, _}) when op in [:push_u8, :push_u16, :push_u32, :push_i16], do: {0, 1}
  def stack_effect({:push_bytes, _, _}), do: {0, 1}
  def stack_effect(:dup), do: {1, 2}
  def stack_effect(:drop), do: {1, 0}
  def stack_effect(:swap), do: {2, 2}
  def stack_effect(:over), do: {2, 3}
  def stack_effect({op, _}) when op in [:jump_if_false_s8, :jump_if_true_s8], do: {1, 0}
  def stack_effect({op, id}) when op in [:call_u8, :call_u16], do: Capability.stack_effect(id)
  def stack_effect(:return_top), do: {1, 0}
  def stack_effect({:local_get, _}), do: {0, 1}
  def stack_effect({:local_set, _}), do: {1, 0}
  def stack_effect(op) when op in @binary_u32 or op in @compare_u32, do: {2, 1}
  def stack_effect(op) when op in [:nez_u32, :bool_to_u32], do: {1, 1}

  @doc "The capability id a call instruction names, or `nil`."
  @spec called_capability(t()) :: non_neg_integer() | nil
  def called_capability({op, id}) when op in [:call_u8, :call_u16], do: id
  def called_capability(_), do: nil

  @doc "Whether an instruction is one of the three relative branches."
  @spec branch?(t()) :: boolean()
  def branch?({op, _}) when op in [:jump_s8, :jump_if_false_s8, :jump_if_true_s8], do: true
  def branch?(_), do: false
end
