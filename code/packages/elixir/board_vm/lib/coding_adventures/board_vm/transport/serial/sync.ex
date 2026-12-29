defmodule CodingAdventures.BoardVm.Transport.Serial.Sync do
  @moduledoc """
  Getting in step with a serial line before trusting it (the reference design
  is `board-vm-session`'s `sync.rs`).

  A freshly opened port is not a clean slate. Waiting on it may be answers to
  an earlier, aborted session's requests, half a frame in the board's
  decoder, the tail of a console chunk, or bytes the board never sent (see
  `Serial.Line`). Clearing the input does not remove what is still on its
  way. So before the first request:

      host  00 HELLO(n1) ........250 ms........ 00 HELLO(n2) ...
      line  <noise> <old answers> <junk+ACK(n1)>    ACK(n2) <quiet>
                                   ^ undecodable: dropped    ^ in step

  * The leading `00` ends whatever half frame the board's decoder holds.
  * Each HELLO has a fresh nonce. Everything that is not a `HELLO_ACK`
    echoing one of *this start-up's* nonces is discarded.
  * Waits double from 250 ms, for at most 8 HELLOs. The timeout bounds the
    wait for a first answer; a board that has answered gets the remaining
    rounds at 250 ms each.
  * After the answer the line must go quiet (`Serial.Line.quiet_ms/0`
    within 200 ms), which swallows answers to the other HELLOs.

  The request ids start at `0xB000`; the board process counts from 1, so a
  late answer to one of these can never be taken for one of its replies.

  ## Failure reasons

  * `{:silent, seen}`: nothing at all came back.
  * `{:unanswered, seen}`: bytes came back, never an answer to us.
  * `{:never_quiet, seen}`: we were answered, but input never stopped.

  `seen` is `%{waited_ms, hellos, bytes, frames, faster_than_line}`: `frames`
  counts intact frames answering somebody else, and `faster_than_line` means
  more arrived than the baud rate can carry, so the host's driver is
  replaying old input. A port failure is its own reason.
  """

  alias CodingAdventures.BoardVm.{Native, Session}
  alias CodingAdventures.BoardVm.Transport.Serial.Line

  @first_round_ms 250
  @max_rounds 8
  @quiet_limit_ms 200
  @max_chunk 1024
  @read_max 4096
  @request_id 0xB000

  @doc "Most HELLOs one start-up sends."
  def max_rounds, do: @max_rounds

  @doc """
  Bring the port into step. `port` is a map with `:backend`, `:handle`,
  `:clock` (milliseconds), `:nonce` (a fresh `u32` per call), `:baud`,
  `:timeout_ms` and `:write_timeout_ms`.
  """
  def run(port) do
    start = port.clock.()

    next_round(%{
      port: port,
      start: start,
      deadline: start + port.timeout_ms,
      wait: @first_round_ms,
      sent: [],
      answered: false,
      chunk: <<>>,
      bytes: 0,
      frames: 0
    })
  end

  defp next_round(state) do
    if length(state.sent) < @max_rounds and
         (state.answered or state.port.clock.() < state.deadline),
       do: hello(state),
       else: give_up(state)
  end

  defp hello(%{port: port} = state) do
    nonce = port.nonce.()

    with :ok <- check_nonce(nonce),
         {:ok, %{wire: wire}} <-
           Native.encode_request(
             @request_id + length(state.sent),
             {:hello, Session.host_name(), nonce}
           ),
         :ok <- send_bytes(port, <<0, wire::binary>>) do
      state = %{state | sent: [nonce | state.sent]}

      round_end =
        cond do
          state.answered -> port.clock.() + @first_round_ms
          length(state.sent) == @max_rounds -> state.deadline
          true -> min(state.deadline, port.clock.() + state.wait)
        end

      listen(%{state | wait: state.wait * 2}, round_end)
    end
  end

  defp check_nonce(n) when is_integer(n) and n in 0..0xFFFF_FFFF, do: :ok
  defp check_nonce(n), do: {:error, {:bad_option, :nonce, n}}

  defp send_bytes(port, bytes) do
    deadline = port.clock.() + port.write_timeout_ms

    case Line.write_all(port.backend, port.handle, bytes, deadline, port.clock) do
      :ok -> :ok
      {:error, reason} -> {:error, {:send_failed, reason}}
    end
  end

  # Read until `round_end`, or until a chunk answers one of our HELLOs.
  defp listen(%{port: port} = state, round_end) do
    case port.backend.read(port.handle, @read_max, Line.poll_ms()) do
      {:ok, bytes} ->
        state = %{state | bytes: state.bytes + byte_size(bytes)}

        case scan(state, bytes) do
          {:answered, state} ->
            settle(%{state | answered: true, chunk: <<>>})

          {:waiting, state} ->
            if port.clock.() >= round_end,
              do: next_round(state),
              else: listen(state, round_end)
        end

      {:error, reason} ->
        {:error, reason}
    end
  end

  defp scan(state, bytes) do
    case :binary.match(bytes, <<0>>) do
      :nomatch ->
        {:waiting, %{state | chunk: keep(state.chunk, bytes)}}

      {at, 1} ->
        <<head::binary-size(at), 0, rest::binary>> = bytes
        chunk = keep(state.chunk, head) <> <<0>>
        state = %{state | chunk: <<>>}

        case classify(chunk, state.sent) do
          # The accepted answer is not "discarded"; what follows it in this
          # read is left unread, and the quiet wait judges what comes next.
          :ours -> {:answered, %{state | bytes: state.bytes - byte_size(chunk)}}
          :stale -> scan(%{state | frames: state.frames + 1}, rest)
          :noise -> scan(state, rest)
        end
    end
  end

  # Past the size of any HELLO_ACK the rest of a chunk is dropped.
  defp keep(chunk, bytes) do
    room = max(@max_chunk - byte_size(chunk), 0)
    chunk <> binary_part(bytes, 0, min(room, byte_size(bytes)))
  end

  defp classify(chunk, sent) do
    case Session.decode(chunk) do
      {:ok, %{is_response: true, is_error: false, body: {:hello_ack, ack}}} ->
        if ack.host_nonce in sent, do: :ours, else: :stale

      {:ok, _other} ->
        :stale

      {:error, _} ->
        :noise
    end
  end

  defp settle(%{port: port} = state) do
    case Line.wait_quiet(port.backend, port.handle, port.clock, @quiet_limit_ms) do
      {:quiet, _extra} -> :ok
      # Still noisy: ask again. A real arrival is what ends a replay.
      {:noisy, extra} -> next_round(%{state | bytes: state.bytes + extra})
      {:error, reason} -> {:error, reason}
    end
  end

  defp give_up(%{port: port} = state) do
    waited = port.clock.() - state.start

    seen = %{
      waited_ms: waited,
      hellos: length(state.sent),
      bytes: state.bytes,
      frames: state.frames,
      # A byte takes ten bit times on the wire.
      faster_than_line: state.bytes > div(port.baud * waited, 10_000)
    }

    cond do
      state.answered -> {:error, {:never_quiet, seen}}
      state.bytes == 0 -> {:error, {:silent, seen}}
      true -> {:error, {:unanswered, seen}}
    end
  end
end
