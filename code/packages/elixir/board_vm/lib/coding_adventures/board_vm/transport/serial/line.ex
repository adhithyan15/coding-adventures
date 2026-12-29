defmodule CodingAdventures.BoardVm.Transport.Serial.Line do
  @moduledoc """
  Two things done to a serial line outside any request: writing all of some
  bytes before a deadline, and waiting for the line to go quiet.

  ## Why quiet matters

  On macOS, closing a CP210x USB serial adapter (the bridge on an ESP32
  DevKit) *while bytes are still arriving* leaves its driver broken for the
  next open: every read then returns old input again, zeros and copies of
  the last bytes, several times faster than the line can carry. Flushing
  does not clear it. So a port is only closed once nothing has arrived for
  `quiet_ms/0`, or, so that a board that never stops cannot hold the caller,
  after `close_limit_ms/0`.

  Every function takes the port backend and the clock it is to use.
  """

  @quiet_ms 50
  @close_limit_ms 1_000
  @poll_ms 10
  @read_max 4096

  @doc "A line with nothing on it for this long is quiet."
  def quiet_ms, do: @quiet_ms

  @doc "Longest wait for quiet before a port is closed anyway."
  def close_limit_ms, do: @close_limit_ms

  @doc "How long one read waits, so every deadline is looked at this often."
  def poll_ms, do: @poll_ms

  @doc """
  Read and discard until nothing has arrived for `quiet_ms/0`, for at most
  `limit_ms`. Returns `{:quiet | :noisy, bytes_discarded}`, or the port's
  read error.
  """
  def wait_quiet(backend, handle, clock, limit_ms) do
    now = clock.()
    wait(%{backend: backend, handle: handle, clock: clock}, now, now + limit_ms, 0)
  end

  defp wait(line, last_byte, deadline, count) do
    case line.backend.read(line.handle, @read_max, @poll_ms) do
      {:ok, bytes} ->
        now = line.clock.()
        count = count + byte_size(bytes)
        last_byte = if bytes == <<>>, do: last_byte, else: now

        cond do
          bytes == <<>> and now - last_byte >= @quiet_ms -> {:quiet, count}
          now >= deadline -> {:noisy, count}
          true -> wait(line, last_byte, deadline, count)
        end

      {:error, reason} ->
        {:error, reason}
    end
  end

  @doc """
  Close a port once it is quiet. Every way out of the transport comes here.
  Best effort: a port that fails to read or close is closed or left to the
  garbage collector, and the caller is told `:ok` either way.
  """
  def quiet_close(backend, handle, clock) do
    _ = wait_quiet(backend, handle, clock, @close_limit_ms)
    _ = backend.close(handle)
    :ok
  end

  @doc """
  Write all of `bytes` by `deadline` (a `clock` time). A port may take part,
  or for a moment nothing: the rest is offered again. `:short_write` when
  the deadline passes first; half a frame is then on the wire.
  """
  def write_all(_backend, _handle, <<>>, _deadline, _clock), do: :ok

  def write_all(backend, handle, bytes, deadline, clock) do
    remaining = deadline - clock.()

    if remaining <= 0 do
      {:error, :short_write}
    else
      case backend.write(handle, bytes, remaining) do
        {:ok, n} when n > 0 and n <= byte_size(bytes) ->
          rest = binary_part(bytes, n, byte_size(bytes) - n)
          write_all(backend, handle, rest, deadline, clock)

        {:ok, 0} ->
          # Full. Pause, so a port that answers at once is not spun on.
          Process.sleep(1)
          write_all(backend, handle, bytes, deadline, clock)

        {:ok, _nonsense} ->
          {:error, :short_write}

        {:error, reason} ->
          {:error, reason}
      end
    end
  end
end
