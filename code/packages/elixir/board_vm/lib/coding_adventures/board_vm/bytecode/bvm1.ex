defmodule CodingAdventures.BoardVm.Bvm1 do
  @moduledoc """
  The BVM1 module container (BVM02 "Module Format").

  A program travels as a module: a fixed eight-byte header, then the code
  and the constant pool, each prefixed by its ULEB128 length.

      "BVM1"            magic, 4 bytes
      0x01              version
      flags             bit 0 may run forever, bit 1 uses events,
                        bit 2 requests persistent handles, bits 3..7 zero
      max_stack         declared operand-stack need
      0x00              reserved
      code_len  uleb128
      code      code_len bytes
      const_len uleb128
      const     const_len bytes  (byte-buffer immediates for PUSH_BYTES)

  The parser rejects problems in the order the bytes are serialized, so the
  error it reports for a doubly-broken module is the same in every language:
  header fields first, then the code length and range, then the constant
  pool, then trailing bytes.

  A module is represented as a map:

      %{flags: 0, max_stack: 3, code: <<...>>, const_pool: <<>>}
  """

  import Bitwise

  alias CodingAdventures.BoardVm.Uleb128

  @magic "BVM1"
  @version 1
  @known_flags 0b0000_0111

  @type t :: %{
          flags: non_neg_integer(),
          max_stack: non_neg_integer(),
          code: binary(),
          const_pool: binary()
        }

  @doc "The module flag bits BVM02 defines."
  def flag_may_run_forever, do: 0b001
  def flag_uses_events, do: 0b010
  def flag_requests_persistent_handles, do: 0b100

  @doc """
  Serialize a module. Raises `ArgumentError` for a field that does not fit
  its byte, or a reserved flag bit.

      iex> CodingAdventures.BoardVm.Bvm1.encode(%{flags: 0, max_stack: 1, code: <<0>>, const_pool: <<>>})
      <<"BVM1", 1, 0, 1, 0, 1, 0, 0>>
  """
  @spec encode(t()) :: binary()
  def encode(%{flags: flags, max_stack: max_stack, code: code} = module)
      when is_binary(code) do
    pool = Map.get(module, :const_pool, <<>>)

    unless is_integer(flags) and flags >= 0 and (flags &&& ~~~@known_flags &&& 0xFF) == 0 and
             flags <= 0xFF do
      raise ArgumentError, "module flags #{inspect(flags)} set reserved bits"
    end

    unless is_integer(max_stack) and max_stack in 0..255 do
      raise ArgumentError, "max_stack #{inspect(max_stack)} does not fit a byte"
    end

    IO.iodata_to_binary([
      @magic,
      <<@version, flags, max_stack, 0>>,
      Uleb128.encode(byte_size(code)),
      code,
      Uleb128.encode(byte_size(pool)),
      pool
    ])
  end

  @doc """
  Parse a module binary. Returns `{:ok, module}` or `{:error, reason}`, with
  the reasons and their precedence from BVM02:

  `:too_short`, `:bad_magic`, `{:unsupported_version, v}`,
  `{:reserved_flags, bits}`, `{:reserved_header_byte, b}`,
  `:truncated_uleb`, `:length_out_of_bounds`, `:trailing_bytes`.
  """
  @spec parse(binary()) :: {:ok, t()} | {:error, term()}
  def parse(bytes) when is_binary(bytes) and byte_size(bytes) < 8, do: {:error, :too_short}
  def parse(<<magic::binary-4, _::binary>>) when magic != @magic, do: {:error, :bad_magic}

  def parse(<<@magic, version, _::binary>>) when version != @version,
    do: {:error, {:unsupported_version, version}}

  def parse(<<@magic, _, flags, _::binary>>) when (flags &&& ~~~@known_flags &&& 0xFF) != 0,
    do: {:error, {:reserved_flags, flags &&& ~~~@known_flags &&& 0xFF}}

  def parse(<<@magic, _, _, _, reserved, _::binary>>) when reserved != 0,
    do: {:error, {:reserved_header_byte, reserved}}

  def parse(<<@magic, _, flags, max_stack, 0, rest::binary>>) do
    with {:ok, code, rest} <- section(rest),
         {:ok, pool, rest} <- section(rest),
         <<>> <- rest do
      {:ok, %{flags: flags, max_stack: max_stack, code: code, const_pool: pool}}
    else
      {:error, reason} -> {:error, reason}
      _trailing -> {:error, :trailing_bytes}
    end
  end

  # A length-prefixed section. On the BEAM every u32 is representable as an
  # index, so "cannot convert to usize" never happens; an out-of-input range
  # is the only length error left.
  defp section(bytes) do
    with {:ok, len, rest} <- Uleb128.decode_module(bytes) do
      case rest do
        <<section::binary-size(len), rest::binary>> -> {:ok, section, rest}
        _ -> {:error, :length_out_of_bounds}
      end
    end
  end
end
