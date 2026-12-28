defmodule CodingAdventures.BoardVm.Transport.Serial do
  @moduledoc """
  Board VM over a serial port: a microcontroller on a USB cable.

      Board.start_link(
        transport: {Transport.Serial,
                    path: "/dev/cu.usbmodem101", baud: 115_200, console_prefix: "#BVM"}
      )

  Opening a port does four things, in order:

  1. open it (8N1, no flow control, DTR asserted);
  2. clear the input buffer;
  3. **settle**: wait `:settle_ms`. Many boards reset when their port opens,
     and bytes sent while the boot loader runs are lost;
  4. clear the input again, so boot noise and replies left over from an
     earlier session are never read as answers to this one (request ids
     restart at 1 on every connection).

  Only then does the first write happen.

  ## Options

  | option | default | accepted |
  |---|---|---|
  | `:path` | required | 1..1024 bytes of printable text (or a charlist) |
  | `:baud` | 115,200 | 300..4,000,000 |
  | `:console_prefix` | none | 1..32 printable ASCII; see `Serial.ConsoleFilter` |
  | `:settle_ms` | 2,000 | 0..60,000 |
  | `:write_timeout_ms` | 5,000 | 1..60,000, for one whole frame |
  | `:max_wire_bytes` | 1,024 | 2..70,000, for one reply frame |
  | `:backend` | `Serial.NativePort` | a `Serial.Port` module, or `{module, arg}` |
  | `:sleep` | `&Process.sleep/1` | the settle's clock, a one-argument function |

  An unknown key is `{:error, {:unknown_option, key}}` and a bad value
  `{:error, {:bad_option, key, value}}`, before anything is opened.

  ## Errors

  `{:open_failed, reason}`, `{:configure_failed, reason}` (the port is closed
  again), `{:send_failed, reason}` (`:short_write` when the frame is not all
  taken within `:write_timeout_ms`, as when the board stops reading), `:timeout`, `:closed` (the device has gone), `{:recv_failed,
  reason}`, `:frame_too_large`, `:console_chunk_too_large` and
  `:too_many_console_chunks`. A `Board` treats every one as a lost link: it
  tells the caller and exits, and its supervisor opens the port afresh.

  A serial line has no authentication: BVM01's request ids correlate replies,
  they do not authenticate them.
  """

  @behaviour CodingAdventures.BoardVm.Transport

  alias CodingAdventures.BoardVm.StreamDecoder
  alias CodingAdventures.BoardVm.Transport.Serial.{ConsoleFilter, NativePort}

  # One read waits at most this long, so no dirty scheduler thread is held
  # for a whole response timeout and the deadline is checked often.
  @read_slice_ms 100
  @read_max 4096

  @defaults %{
    path: nil,
    baud: 115_200,
    console_prefix: nil,
    settle_ms: 2_000,
    write_timeout_ms: 5_000,
    max_wire_bytes: 1024,
    backend: NativePort,
    sleep: &Process.sleep/1
  }

  @ranges %{
    baud: 300..4_000_000,
    settle_ms: 0..60_000,
    write_timeout_ms: 1..60_000,
    max_wire_bytes: 2..70_000
  }

  @impl true
  def connect(opts) do
    with {:ok, opts} <- check_options(opts) do
      {backend, arg} = opts.backend

      case backend.open(arg, opts.path, opts.baud) do
        {:ok, handle} -> prepare(backend, handle, opts)
        {:error, reason} -> {:error, {:open_failed, reason}}
      end
    end
  end

  defp prepare(backend, handle, opts) do
    with :ok <- backend.clear_input(handle),
         :ok <- settle(backend, handle, opts) do
      {:ok,
       %{
         backend: backend,
         handle: handle,
         filter: opts.console_prefix && ConsoleFilter.new(opts.console_prefix),
         decoder: StreamDecoder.new(opts.max_wire_bytes),
         ready: [],
         write_timeout_ms: opts.write_timeout_ms
       }}
    else
      {:error, reason} ->
        _ = backend.close(handle)
        {:error, {:configure_failed, reason}}
    end
  end

  # With no settle there is no boot noise to wait for, so one clear is enough.
  defp settle(_backend, _handle, %{settle_ms: 0}), do: :ok

  defp settle(backend, handle, opts) do
    opts.sleep.(opts.settle_ms)
    backend.clear_input(handle)
  end

  # -- options -----------------------------------------------------------------

  defp check_options(opts) do
    cond do
      is_map(opts) -> check_map(opts)
      Keyword.keyword?(opts) -> check_map(Map.new(opts))
      true -> {:error, {:bad_option, :opts, opts}}
    end
  end

  defp check_map(given) do
    case Map.keys(given) -- Map.keys(@defaults) do
      [] -> normalise(Map.merge(@defaults, given))
      [key | _] -> {:error, {:unknown_option, key}}
    end
  end

  # :path first, so a call with nothing right names the required option.
  defp normalise(opts) do
    keys = [:path | Map.keys(opts) -- [:path]]

    Enum.reduce_while(keys, {:ok, opts}, fn key, {:ok, acc} ->
      case option(key, opts[key]) do
        {:ok, value} -> {:cont, {:ok, %{acc | key => value}}}
        :error -> {:halt, {:error, {:bad_option, key, opts[key]}}}
      end
    end)
  end

  defp option(:path, path) when is_list(path) do
    if List.ascii_printable?(path), do: option(:path, List.to_string(path)), else: :error
  end

  defp option(:path, path) do
    if is_binary(path) and byte_size(path) in 1..1024 and String.printable?(path),
      do: {:ok, path},
      else: :error
  end

  defp option(:console_prefix, nil), do: {:ok, nil}

  defp option(:console_prefix, prefix),
    do: if(ConsoleFilter.valid_prefix?(prefix), do: {:ok, prefix}, else: :error)

  defp option(:backend, {module, arg}), do: backend(module, arg)
  defp option(:backend, module), do: backend(module, nil)

  defp option(:sleep, sleep), do: if(is_function(sleep, 1), do: {:ok, sleep}, else: :error)

  defp option(key, value) do
    if is_integer(value) and value in Map.fetch!(@ranges, key), do: {:ok, value}, else: :error
  end

  defp backend(module, arg) do
    if is_atom(module) and Code.ensure_loaded?(module) and function_exported?(module, :open, 3),
      do: {:ok, {module, arg}},
      else: :error
  end

  # -- sending -----------------------------------------------------------------

  @impl true
  def send_frame(state, wire) do
    deadline = now() + state.write_timeout_ms

    case write_all(state, IO.iodata_to_binary(wire), deadline) do
      :ok -> {:ok, state}
      {:error, reason} -> {:error, {:send_failed, reason}}
    end
  end

  # A port may take part of a frame, or for a moment nothing; offer it the
  # rest until the deadline. A frame still unsent then is a failed send: half
  # a frame is on the wire and the link cannot be trusted.
  defp write_all(_state, <<>>, _deadline), do: :ok

  defp write_all(state, bytes, deadline) do
    remaining = deadline - now()

    if remaining <= 0 do
      {:error, :short_write}
    else
      case state.backend.write(state.handle, bytes, remaining) do
        {:ok, n} when n > 0 and n <= byte_size(bytes) ->
          write_all(state, binary_part(bytes, n, byte_size(bytes) - n), deadline)

        {:ok, 0} ->
          # Full. Pause, so a port that answers at once is not spun on.
          Process.sleep(1)
          write_all(state, bytes, deadline)

        {:ok, _nonsense} ->
          {:error, :short_write}

        {:error, reason} ->
          {:error, reason}
      end
    end
  end

  # -- receiving ---------------------------------------------------------------

  @impl true
  def recv_frame(%{ready: [frame | rest]} = state, _timeout_ms),
    do: {:ok, frame, %{state | ready: rest}}

  def recv_frame(state, timeout_ms), do: await(state, now() + timeout_ms)

  defp await(state, deadline) do
    case deadline - now() do
      remaining when remaining <= 0 ->
        {:error, :timeout}

      remaining ->
        case state.backend.read(state.handle, @read_max, min(remaining, @read_slice_ms)) do
          {:ok, bytes} -> accept(state, bytes, deadline)
          {:error, :closed} -> {:error, :closed}
          {:error, reason} -> {:error, {:recv_failed, reason}}
        end
    end
  end

  # Console text is removed first, because a console chunk may be far longer
  # than the longest frame the decoder accepts.
  defp accept(state, bytes, deadline) do
    with {:ok, bytes, state} <- filtered(state, bytes) do
      {events, decoder} = StreamDecoder.push(state.decoder, bytes)
      state = %{state | decoder: decoder}

      case Enum.find(events, &match?({:error, _}, &1)) do
        {:error, reason} ->
          {:error, reason}

        nil ->
          case Enum.map(events, fn {:frame, f} -> f end) do
            [] -> await(state, deadline)
            [frame | rest] -> {:ok, frame, %{state | ready: rest}}
          end
      end
    end
  end

  defp filtered(%{filter: nil} = state, bytes), do: {:ok, bytes, state}

  defp filtered(state, bytes) do
    with {:ok, kept, filter} <- ConsoleFilter.push(state.filter, bytes),
         do: {:ok, kept, %{state | filter: filter}}
  end

  @impl true
  def close(%{backend: backend, handle: handle}) do
    _ = backend.close(handle)
    :ok
  end

  defp now, do: System.monotonic_time(:millisecond)
end
