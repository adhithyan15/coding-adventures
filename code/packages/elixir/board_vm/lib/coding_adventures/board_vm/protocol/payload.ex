defmodule CodingAdventures.BoardVm.Payload do
  @moduledoc """
  BVM01 message payloads: what goes inside a frame.

  Each payload is a fixed sequence of fields. Fixed-width integers are
  little-endian; strings and byte arrays are a ULEB128 length then the bytes;
  booleans are exactly `0` or `1`. In Elixir every payload is a map and
  every encoder is one bit-syntax expression that reads like the spec:

      # BVM01:  program_id u16, format u8, total_len u32, program_crc32 u32
      <<id::little-16, format, total::little-32, crc::little-32>>

  Decoders are written as a chain of small readers, each returning
  `{:ok, value, rest}` or `{:error, reason}`, threaded with `with`. The
  reasons are the language-neutral categories of BVM09 — `:input_too_short`,
  `:trailing_bytes`, `:invalid_utf8`, `{:invalid_bool, b}`,
  `{:unsupported_value, tag}`, `{:reserved_flags, bits}`,
  `:truncated_uleb`, `:uleb_overflow` — so the shared corpus can check them.

  ## Values

  Run reports carry typed values. They are tagged terms here:

      :unit | {:bool, b} | {:u8, n} | {:u16, n} | {:u32, n} | {:i16, n}
      | {:handle, n} | {:bytes, bin} | {:string, utf8}
  """

  import Bitwise

  alias CodingAdventures.BoardVm.Uleb128

  @run_flags 0b111
  @boot_policies [0, 1, 2]
  @statuses %{0 => :halted, 1 => :running, 2 => :stopped, 3 => :budget_exceeded, 4 => :faulted}
  @status_codes Map.new(@statuses, fn {k, v} -> {v, k} end)

  # ---------------------------------------------------------------------------
  # Readers. Each takes the remaining bytes and returns {:ok, value, rest}.
  # ---------------------------------------------------------------------------

  defp u8(<<v, rest::binary>>), do: {:ok, v, rest}
  defp u8(_), do: {:error, :input_too_short}
  defp u16(<<v::little-16, rest::binary>>), do: {:ok, v, rest}
  defp u16(_), do: {:error, :input_too_short}
  defp u32(<<v::little-32, rest::binary>>), do: {:ok, v, rest}
  defp u32(_), do: {:error, :input_too_short}
  defp i16(<<v::little-signed-16, rest::binary>>), do: {:ok, v, rest}
  defp i16(_), do: {:error, :input_too_short}

  defp bool(bytes) do
    case u8(bytes) do
      {:ok, 0, rest} -> {:ok, false, rest}
      {:ok, 1, rest} -> {:ok, true, rest}
      {:ok, other, _} -> {:error, {:invalid_bool, other}}
      error -> error
    end
  end

  defp byte_array(bytes) do
    with {:ok, len, rest} <- Uleb128.decode_protocol(bytes) do
      case rest do
        <<data::binary-size(len), rest::binary>> -> {:ok, data, rest}
        _ -> {:error, :input_too_short}
      end
    end
  end

  defp string(bytes) do
    with {:ok, data, rest} <- byte_array(bytes) do
      if String.valid?(data), do: {:ok, data, rest}, else: {:error, :invalid_utf8}
    end
  end

  defp finish(value, <<>>), do: {:ok, value}
  defp finish(_value, _rest), do: {:error, :trailing_bytes}

  # Writers for the variable-length fields.
  defp w_bytes(data), do: <<Uleb128.encode(byte_size(data))::binary, data::binary>>
  defp w_bool(true), do: <<1>>
  defp w_bool(false), do: <<0>>

  # ---------------------------------------------------------------------------
  # HELLO / HELLO_ACK
  # ---------------------------------------------------------------------------

  @doc "`HELLO`: min_version u8, max_version u8, host_name string, host_nonce u32."
  def encode_hello(%{min_version: min, max_version: max, host_name: name, host_nonce: nonce}),
    do: <<min, max, w_bytes(name)::binary, nonce::little-32>>

  def decode_hello(bytes) do
    with {:ok, min, rest} <- u8(bytes),
         {:ok, max, rest} <- u8(rest),
         {:ok, name, rest} <- string(rest),
         {:ok, nonce, rest} <- u32(rest) do
      finish(%{min_version: min, max_version: max, host_name: name, host_nonce: nonce}, rest)
    end
  end

  @doc """
  `HELLO_ACK`: selected_version u8, board_name string, runtime_name string,
  host_nonce u32, board_nonce u32, max_frame_payload u16.
  """
  def encode_hello_ack(v) do
    <<v.selected_version, w_bytes(v.board_name)::binary, w_bytes(v.runtime_name)::binary,
      v.host_nonce::little-32, v.board_nonce::little-32, v.max_frame_payload::little-16>>
  end

  def decode_hello_ack(bytes) do
    with {:ok, version, rest} <- u8(bytes),
         {:ok, board, rest} <- string(rest),
         {:ok, runtime, rest} <- string(rest),
         {:ok, host_nonce, rest} <- u32(rest),
         {:ok, board_nonce, rest} <- u32(rest),
         {:ok, max_payload, rest} <- u16(rest) do
      finish(
        %{
          selected_version: version,
          board_name: board,
          runtime_name: runtime,
          host_nonce: host_nonce,
          board_nonce: board_nonce,
          max_frame_payload: max_payload
        },
        rest
      )
    end
  end

  # ---------------------------------------------------------------------------
  # CAPS_REPORT
  # ---------------------------------------------------------------------------

  @doc "A capability descriptor: id u16, version u8, flags u16, name string."
  def encode_capability(%{id: id, version: version, flags: flags, name: name}),
    do: <<id::little-16, version, flags::little-16, w_bytes(name)::binary>>

  defp capability(bytes) do
    with {:ok, id, rest} <- u16(bytes),
         {:ok, version, rest} <- u8(rest),
         {:ok, flags, rest} <- u16(rest),
         {:ok, name, rest} <- string(rest) do
      {:ok, %{id: id, version: version, flags: flags, name: name}, rest}
    end
  end

  def decode_capability(bytes) do
    with {:ok, cap, rest} <- capability(bytes), do: finish(cap, rest)
  end

  @doc """
  `CAPS_REPORT`: board_id string, runtime_id string, max_program_bytes u32,
  max_stack_values u8, max_handles u8, supports_store_program bool,
  capability_count uleb128, then that many descriptors.
  """
  def encode_caps_report(report) do
    caps = report.capabilities

    IO.iodata_to_binary([
      w_bytes(report.board_id),
      w_bytes(report.runtime_id),
      <<report.max_program_bytes::little-32, report.max_stack_values, report.max_handles>>,
      w_bool(report.supports_store_program),
      Uleb128.encode(length(caps)),
      Enum.map(caps, &encode_capability/1)
    ])
  end

  @doc """
  Decode the `CAPS_REPORT` header only, returning `{:ok, header, rest}` with
  the descriptor bytes still in `rest` (the corpus's `caps_header`
  boundary).
  """
  def decode_caps_header(bytes) do
    with {:ok, board_id, rest} <- string(bytes),
         {:ok, runtime_id, rest} <- string(rest),
         {:ok, max_program, rest} <- u32(rest),
         {:ok, max_stack, rest} <- u8(rest),
         {:ok, max_handles, rest} <- u8(rest),
         {:ok, store, rest} <- bool(rest),
         {:ok, count, rest} <- Uleb128.decode_protocol(rest) do
      {:ok,
       %{
         board_id: board_id,
         runtime_id: runtime_id,
         max_program_bytes: max_program,
         max_stack_values: max_stack,
         max_handles: max_handles,
         supports_store_program: store,
         capability_count: count
       }, rest}
    end
  end

  @doc """
  Decode a whole `CAPS_REPORT`. The declared count is untrusted: a count
  larger than the remaining bytes could not possibly be honest (each
  descriptor is at least six bytes), so it is refused before any decoding
  loop runs.
  """
  def decode_caps_report(bytes) do
    with {:ok, header, rest} <- decode_caps_header(bytes),
         :ok <- plausible_count(header.capability_count, rest, 6),
         {:ok, caps, rest} <- repeat(&capability/1, header.capability_count, rest, []) do
      finish(header |> Map.delete(:capability_count) |> Map.put(:capabilities, caps), rest)
    end
  end

  defp plausible_count(count, rest, min_size) do
    if count * min_size <= byte_size(rest), do: :ok, else: {:error, :input_too_short}
  end

  defp repeat(_reader, 0, rest, acc), do: {:ok, Enum.reverse(acc), rest}

  defp repeat(reader, n, bytes, acc) do
    with {:ok, item, rest} <- reader.(bytes), do: repeat(reader, n - 1, rest, [item | acc])
  end

  # ---------------------------------------------------------------------------
  # Upload: PROGRAM_BEGIN / PROGRAM_CHUNK / PROGRAM_END
  # ---------------------------------------------------------------------------

  @doc """
  `PROGRAM_BEGIN`: program_id u16, format u8 (1 = BVM1), total_len u32,
  program_crc32 u32. Version 1 defines only format 1; encoding any other
  raises, so this SDK never sends what its own decoder would refuse.
  """
  def encode_program_begin(%{program_id: id, format: 1, total_len: len, program_crc32: crc}),
    do: <<id::little-16, 1, len::little-32, crc::little-32>>

  def encode_program_begin(%{format: format}),
    do: raise(ArgumentError, "program format #{inspect(format)} is not 1 (BVM1)")

  def decode_program_begin(bytes) do
    with {:ok, id, rest} <- u16(bytes),
         {:ok, format, rest} <- u8(rest),
         :ok <- if(format == 1, do: :ok, else: {:error, {:unsupported_value, format}}),
         {:ok, len, rest} <- u32(rest),
         {:ok, crc, rest} <- u32(rest) do
      finish(%{program_id: id, format: format, total_len: len, program_crc32: crc}, rest)
    end
  end

  @doc "`PROGRAM_CHUNK`: program_id u16, offset u32, bytes byte_array."
  def encode_program_chunk(%{program_id: id, offset: offset, bytes: data}),
    do: <<id::little-16, offset::little-32, w_bytes(data)::binary>>

  def decode_program_chunk(bytes) do
    with {:ok, id, rest} <- u16(bytes),
         {:ok, offset, rest} <- u32(rest),
         {:ok, data, rest} <- byte_array(rest) do
      finish(%{program_id: id, offset: offset, bytes: data}, rest)
    end
  end

  @doc "`PROGRAM_END`: program_id u16."
  def encode_program_end(%{program_id: id}), do: <<id::little-16>>

  def decode_program_end(bytes) do
    with {:ok, id, rest} <- u16(bytes), do: finish(%{program_id: id}, rest)
  end

  # ---------------------------------------------------------------------------
  # RUN / RUN_REPORT / STORE_PROGRAM
  # ---------------------------------------------------------------------------

  @doc """
  `RUN`: program_id u16, flags u8 (bit 0 reset_vm_before_run, bit 1
  keep_handles_after_run, bit 2 background_run), instruction_budget u32,
  time_budget_ms u32. Reserved flag bits raise on encode.
  """
  def encode_run_request(%{program_id: id, flags: flags} = run) do
    if (flags &&& ~~~@run_flags) != 0,
      do: raise(ArgumentError, "run flags #{inspect(flags)} set reserved bits")

    <<id::little-16, flags, run.instruction_budget::little-32, run.time_budget_ms::little-32>>
  end

  def decode_run_request(bytes) do
    with {:ok, id, rest} <- u16(bytes),
         {:ok, flags, rest} <- u8(rest),
         :ok <- run_flags(flags),
         {:ok, budget, rest} <- u32(rest),
         {:ok, time, rest} <- u32(rest) do
      finish(
        %{program_id: id, flags: flags, instruction_budget: budget, time_budget_ms: time},
        rest
      )
    end
  end

  defp run_flags(flags) when (flags &&& ~~~@run_flags) != 0,
    do: {:error, {:reserved_flags, flags &&& ~~~@run_flags &&& 0xFF}}

  defp run_flags(_), do: :ok

  @doc "Run status byte to atom (`0` → `:halted` ... `4` → `:faulted`)."
  def status_name(code), do: Map.get(@statuses, code)

  @doc "Run status atom to byte."
  def status_code(name), do: Map.fetch!(@status_codes, name)

  @doc """
  `RUN_REPORT`: program_id u16, status u8, instructions_executed u32,
  elapsed_ms u32, stack_depth u8, open_handles u8, return_count uleb128,
  then that many values.
  """
  def encode_run_report(report) do
    returns = Map.get(report, :returns, [])

    IO.iodata_to_binary([
      <<report.program_id::little-16, status_code(report.status),
        report.instructions_executed::little-32, report.elapsed_ms::little-32, report.stack_depth,
        report.open_handles>>,
      Uleb128.encode(length(returns)),
      Enum.map(returns, &encode_value/1)
    ])
  end

  @doc "Decode the report header, leaving the values in `rest`."
  def decode_run_report_header(bytes) do
    with {:ok, id, rest} <- u16(bytes),
         {:ok, status_byte, rest} <- u8(rest),
         {:ok, status} <- status(status_byte),
         {:ok, executed, rest} <- u32(rest),
         {:ok, elapsed, rest} <- u32(rest),
         {:ok, depth, rest} <- u8(rest),
         {:ok, handles, rest} <- u8(rest),
         {:ok, count, rest} <- Uleb128.decode_protocol(rest) do
      {:ok,
       %{
         program_id: id,
         status: status,
         instructions_executed: executed,
         elapsed_ms: elapsed,
         stack_depth: depth,
         open_handles: handles,
         return_count: count
       }, rest}
    end
  end

  defp status(byte) do
    case status_name(byte) do
      nil -> {:error, {:unsupported_value, byte}}
      name -> {:ok, name}
    end
  end

  @doc """
  Decode a whole `RUN_REPORT`. BVM01: the declared return count is
  untrusted and must not exceed the bytes left (every value is at least its
  one-byte tag) *before* any value is decoded or any storage reserved.
  """
  def decode_run_report(bytes) do
    with {:ok, header, rest} <- decode_run_report_header(bytes),
         :ok <- return_count(header.return_count, rest),
         {:ok, values, rest} <- repeat(&value/1, header.return_count, rest, []) do
      finish(header |> Map.delete(:return_count) |> Map.put(:returns, values), rest)
    end
  end

  defp return_count(count, rest) when count > byte_size(rest),
    do: {:error, {:return_count_exceeds_payload, count, byte_size(rest)}}

  defp return_count(_count, _rest), do: :ok

  @doc "`STORE_PROGRAM`: program_id u16, slot u8, boot_policy u8 (0, 1 or 2)."
  def encode_store_program(%{program_id: id, slot: slot, boot_policy: policy}) do
    unless policy in @boot_policies,
      do: raise(ArgumentError, "boot policy #{inspect(policy)} is not 0, 1 or 2")

    <<id::little-16, slot, policy>>
  end

  def decode_store_program(bytes) do
    with {:ok, id, rest} <- u16(bytes),
         {:ok, slot, rest} <- u8(rest),
         {:ok, policy, rest} <- u8(rest),
         :ok <-
           if(policy in @boot_policies, do: :ok, else: {:error, {:unsupported_value, policy}}) do
      finish(%{program_id: id, slot: slot, boot_policy: policy}, rest)
    end
  end

  # ---------------------------------------------------------------------------
  # ERROR / PING / PONG
  # ---------------------------------------------------------------------------

  @doc """
  `ERROR`: code u16, request_id u16, program_id u16, bytecode_offset u32,
  message string. `program_id` `0xFFFF` and `bytecode_offset` `0xFFFFFFFF`
  mean "not applicable".
  """
  def encode_error(e) do
    <<e.code::little-16, e.request_id::little-16, e.program_id::little-16,
      e.bytecode_offset::little-32, w_bytes(e.message)::binary>>
  end

  def decode_error(bytes) do
    with {:ok, code, rest} <- u16(bytes),
         {:ok, request_id, rest} <- u16(rest),
         {:ok, program_id, rest} <- u16(rest),
         {:ok, offset, rest} <- u32(rest),
         {:ok, message, rest} <- string(rest) do
      finish(
        %{
          code: code,
          request_id: request_id,
          program_id: program_id,
          bytecode_offset: offset,
          message: message
        },
        rest
      )
    end
  end

  @doc "The four-byte `PING`/`PONG` nonce form (the empty form has no payload)."
  def encode_nonce(nonce), do: <<nonce::little-32>>

  def decode_nonce(bytes) do
    with {:ok, nonce, rest} <- u32(bytes), do: finish(nonce, rest)
  end

  # ---------------------------------------------------------------------------
  # Values
  # ---------------------------------------------------------------------------

  @doc """
  Encode a tagged value.

      iex> CodingAdventures.BoardVm.Payload.encode_value({:u32, 1})
      <<4, 1, 0, 0, 0>>
  """
  def encode_value(:unit), do: <<0x00>>
  def encode_value({:bool, b}), do: <<0x01, w_bool(b)::binary>>
  def encode_value({:u8, v}), do: <<0x02, v>>
  def encode_value({:u16, v}), do: <<0x03, v::little-16>>
  def encode_value({:u32, v}), do: <<0x04, v::little-32>>
  def encode_value({:i16, v}), do: <<0x05, v::little-signed-16>>
  def encode_value({:handle, v}), do: <<0x06, v::little-16>>
  def encode_value({:bytes, v}), do: <<0x07, w_bytes(v)::binary>>
  def encode_value({:string, v}), do: <<0x08, w_bytes(v)::binary>>

  defp value(bytes) do
    case u8(bytes) do
      {:ok, 0x00, rest} -> {:ok, :unit, rest}
      {:ok, 0x01, rest} -> tag(:bool, bool(rest))
      {:ok, 0x02, rest} -> tag(:u8, u8(rest))
      {:ok, 0x03, rest} -> tag(:u16, u16(rest))
      {:ok, 0x04, rest} -> tag(:u32, u32(rest))
      {:ok, 0x05, rest} -> tag(:i16, i16(rest))
      {:ok, 0x06, rest} -> tag(:handle, u16(rest))
      {:ok, 0x07, rest} -> tag(:bytes, byte_array(rest))
      {:ok, 0x08, rest} -> tag(:string, string(rest))
      {:ok, other, _} -> {:error, {:unsupported_value, other}}
      error -> error
    end
  end

  defp tag(name, {:ok, v, rest}), do: {:ok, {name, v}, rest}
  defp tag(_name, error), do: error

  def decode_value(bytes) do
    with {:ok, v, rest} <- value(bytes), do: finish(v, rest)
  end
end
