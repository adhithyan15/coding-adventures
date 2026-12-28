defmodule CodingAdventures.BoardVm.Test.FakeSerialPort do
  @moduledoc """
  A scripted `Transport.Serial.Port` with a virtual board on the far end.

  Every operation is logged, and each has a queue of faults consumed one per
  call. With no fault queued it behaves like a healthy cable to a `Sim`
  board: bytes written are collected until a `0x00`, the frame is given to
  the board, and the reply waits to be read. `:console` puts text chunks, as
  the bench firmware prints them, before every reply.

  Faults:

  * any operation: `{:error, reason}`;
  * `:write`: `{:ok, n}` takes only the first `n` bytes;
  * `:read`: `{:data, bytes}` delivers exactly these first, `:silence`
    delivers nothing and keeps what was waiting.

  Ways for the line to misbehave: `:mute` (the board never answers),
  `:chatter` (bytes it repeats whenever nothing else is waiting), `:flood`
  (`{bytes, writes}`: every read returns `bytes` until that many writes have
  been made, as a replaying driver does until something really arrives). A
  `:clock` from `clock/0` is advanced by reads, so deadlines are reached
  without waiting.

  Nothing is patched: the transport is handed this module (CI-S16).
  """

  use Agent

  @behaviour CodingAdventures.BoardVm.Transport.Serial.Port

  alias CodingAdventures.BoardVm.Sim

  @doc "A counter to use as the transport's clock: `{ref, fn -> ms end}`."
  def clock do
    ref = :atomics.new(1, [])
    {ref, fn -> :atomics.get(ref, 1) end}
  end

  def start_link(opts \\ []) do
    Agent.start_link(fn ->
      %{
        sim: Sim.new(),
        faults: Map.new(Keyword.get(opts, :faults, [])),
        console: Keyword.get(opts, :console, <<>>),
        read_size: Keyword.get(opts, :read_size),
        clock: Keyword.get(opts, :clock),
        mute: Keyword.get(opts, :mute, false),
        chatter: Keyword.get(opts, :chatter),
        flood: Keyword.get(opts, :flood),
        writes: 0,
        log: [],
        tx: <<>>,
        rx: <<>>,
        open: 0
      }
    end)
  end

  @doc "Every call, oldest first."
  def log(port), do: Agent.get(port, &Enum.reverse(&1.log))

  @doc "Record an event of the test's own, in order with the port's calls."
  def note(port, event), do: Agent.update(port, &%{&1 | log: [event | &1.log]})

  @doc "How many handles are open now."
  def open_count(port), do: Agent.get(port, & &1.open)

  @doc "Queue more faults for one operation."
  def fault(port, op, faults),
    do:
      Agent.update(port, fn s ->
        %{s | faults: Map.update(s.faults, op, faults, &(&1 ++ faults))}
      end)

  @impl true
  def open(port, path, baud) do
    run(port, :open, {:open, path, baud}, fn
      # The board is not reset by an open: its decoder keeps what it had.
      nil, s -> {{:ok, port}, %{s | open: s.open + 1}}
      {:error, _} = e, s -> {e, s}
    end)
  end

  @impl true
  def clear_input(port) do
    run(port, :clear_input, :clear_input, fn
      nil, s -> {:ok, %{s | rx: <<>>}}
      {:error, _} = e, s -> {e, s}
    end)
  end

  @impl true
  def write(port, bytes, _timeout_ms) do
    Agent.update(port, &%{&1 | writes: &1.writes + 1})

    run(port, :write, {:write, bytes}, fn
      nil, s -> {{:ok, byte_size(bytes)}, feed(s, bytes)}
      {:ok, n}, s -> {{:ok, n}, feed(s, binary_part(bytes, 0, min(n, byte_size(bytes))))}
      {:error, _} = e, s -> {e, s}
    end)
  end

  @impl true
  def read(port, max, timeout_ms) do
    result =
      run(port, :read, :read, fn
        nil, s -> take(s, max)
        :pass, s -> take(s, max)
        :silence, s -> {{:ok, <<>>}, s}
        {:data, bytes}, s -> {{:ok, bytes}, s}
        {:error, _} = e, s -> {e, s}
      end)

    # A real read blocks while the line is quiet; do a little of that, or
    # advance the test's clock by it.
    clock = Agent.get(port, & &1.clock)

    case {result, clock} do
      {{:ok, <<>>}, nil} -> Process.sleep(min(timeout_ms, 1))
      {{:ok, <<>>}, ref} -> :atomics.add(ref, 1, max(timeout_ms, 1))
      {_, ref} when ref != nil -> :atomics.add(ref, 1, 1)
      _ -> :ok
    end

    result
  end

  @impl true
  def close(port) do
    run(port, :close, :close, fn
      nil, s -> {:ok, %{s | open: s.open - 1, rx: <<>>}}
      {:error, _} = e, s -> {e, %{s | open: s.open - 1}}
    end)
  end

  defp run(port, op, entry, fun) do
    Agent.get_and_update(port, fn s ->
      s = %{s | log: [entry | s.log]}

      case Map.get(s.faults, op, []) do
        [fault | rest] -> fun.(fault, %{s | faults: Map.put(s.faults, op, rest)})
        [] -> fun.(nil, s)
      end
    end)
  end

  defp take(%{flood: {bytes, writes}} = s, _max) when s.writes < writes,
    do: {{:ok, bytes}, s}

  defp take(%{rx: <<>>, chatter: chatter} = s, _max) when chatter != nil,
    do: {{:ok, chatter}, s}

  defp take(s, max) do
    n = min(byte_size(s.rx), min(max, s.read_size || max))
    <<head::binary-size(n), rest::binary>> = s.rx
    {{:ok, head}, %{s | rx: rest}}
  end

  defp feed(s, bytes) do
    case :binary.split(s.tx <> bytes, <<0>>) do
      [partial] ->
        %{s | tx: partial}

      [frame, rest] ->
        {:ok, %{reply: reply}} = Sim.exchange(s.sim, frame <> <<0>>)
        # The empty chunk of a leading 00 gets no console text of its own.
        said = if reply == <<>> or s.mute, do: <<>>, else: s.console <> reply
        feed(%{s | tx: <<>>, rx: s.rx <> said}, rest)
    end
  end
end
