defmodule CodingAdventures.BoardVm.Transport.Fake do
  @moduledoc """
  A transport to a virtual board, with faults injected from below.

  The far end of the "wire" is a `Fake.Link` process that owns a `Sim`
  board and a *fault plan*. Each request the host sends consumes the next
  fault in the plan (or `:pass` when the plan is empty):

  | Fault             | What the host sees                                   |
  |-------------------|------------------------------------------------------|
  | `:pass`           | the board's real reply                               |
  | `:drop`           | nothing: the request (or its reply) was lost         |
  | `{:corrupt, i}`   | the reply with one bit flipped at raw byte `i`, re-framed, so COBS parses and the CRC fails |
  | `:reset`          | the link goes down; reconnecting finds a fresh board |
  | `{:garbage, bin}` | line noise before the reply (COBS must resync)       |
  | `:duplicate`      | the *previous* reply again, then this one            |
  | `{:reply, wire}`  | exactly these bytes instead of the reply             |

  The link lives in its own process so it outlives a crashing board
  process: the test can watch the supervisor restart the board and find the
  same link, its fault plan and its request log, on the other side.

      {:ok, link} = Fake.Link.start_link(faults: [:pass, :pass, :drop])
      Board.start_link(transport: {Fake, link: link})

  Timeouts are simulated: when no bytes are waiting, `recv_frame/2` returns
  `{:error, :timeout}` at once instead of sleeping, so fault tests are fast
  and deterministic.
  """

  @behaviour CodingAdventures.BoardVm.Transport

  alias CodingAdventures.BoardVm.StreamDecoder
  alias CodingAdventures.BoardVm.Transport.Fake.Link

  @impl true
  def connect(opts) do
    link = opts |> Map.new() |> Map.fetch!(:link)

    case Link.connect(link) do
      :ok -> {:ok, %{link: link, decoder: StreamDecoder.new(1024), ready: []}}
      {:error, reason} -> {:error, reason}
    end
  end

  @impl true
  def send_frame(state, wire) do
    case Link.send_wire(state.link, IO.iodata_to_binary(wire)) do
      :ok -> {:ok, state}
      {:error, reason} -> {:error, reason}
    end
  end

  @impl true
  def recv_frame(%{ready: [frame | rest]} = state, _timeout),
    do: {:ok, frame, %{state | ready: rest}}

  def recv_frame(state, _timeout) do
    case Link.take(state.link) do
      {:ok, <<>>} ->
        {:error, :timeout}

      {:ok, bytes} ->
        {events, decoder} = StreamDecoder.push(state.decoder, bytes)
        state = %{state | decoder: decoder}

        case events do
          [{:error, reason} | _] -> {:error, reason}
          [] -> {:error, :timeout}
          frames -> deliver(state, Enum.map(frames, fn {:frame, f} -> f end))
        end

      {:error, reason} ->
        {:error, reason}
    end
  end

  defp deliver(state, [frame | rest]), do: {:ok, frame, %{state | ready: rest}}

  @impl true
  def close(%{link: link}) do
    Link.disconnect(link)
    :ok
  end
end

defmodule CodingAdventures.BoardVm.Transport.Fake.Link do
  @moduledoc """
  The far end of a `Transport.Fake`: a process owning a `Sim` board, a fault
  plan and a log of every request it received.
  """

  use GenServer

  import Bitwise

  alias CodingAdventures.BoardVm.{Cobs, Frame, Sim}

  @doc """
  Options: `:sim_opts` (passed to `Sim.new/1`, also used after a `:reset`),
  `:faults` (the initial plan), `:refuse_connects` (how many `connect`
  attempts fail before one succeeds), `:name`.
  """
  def start_link(opts \\ []) do
    {name, opts} = Keyword.pop(opts, :name)

    if name,
      do: GenServer.start_link(__MODULE__, opts, name: name),
      else: GenServer.start_link(__MODULE__, opts)
  end

  @doc "Append faults to the plan."
  def add_faults(link, faults) when is_list(faults),
    do: GenServer.call(link, {:add_faults, faults})

  @doc "Every raw request frame received, oldest first (across reconnects)."
  def requests(link), do: GenServer.call(link, :requests)

  @doc "The current virtual board."
  def sim(link), do: GenServer.call(link, :sim)

  @doc "How many successful connects there have been."
  def connections(link), do: GenServer.call(link, :connections)

  @doc false
  def connect(link), do: GenServer.call(link, :connect)
  @doc false
  def send_wire(link, wire), do: GenServer.call(link, {:send, wire})
  @doc false
  def take(link), do: GenServer.call(link, :take)

  @doc false
  def disconnect(link) do
    GenServer.call(link, :disconnect)
  catch
    :exit, _ -> :ok
  end

  @impl true
  def init(opts) do
    sim_opts = Keyword.get(opts, :sim_opts, [])

    {:ok,
     %{
       sim_opts: sim_opts,
       sim: Sim.new(sim_opts),
       faults: Keyword.get(opts, :faults, []),
       refuse: Keyword.get(opts, :refuse_connects, 0),
       connected: false,
       connections: 0,
       outbox: [],
       last_reply: <<>>,
       requests: []
     }}
  end

  @impl true
  def handle_call(:connect, _from, %{refuse: n} = s) when n > 0,
    do: {:reply, {:error, :econnrefused}, %{s | refuse: n - 1}}

  def handle_call(:connect, _from, s),
    do: {:reply, :ok, %{s | connected: true, outbox: [], connections: s.connections + 1}}

  def handle_call(:disconnect, _from, s), do: {:reply, :ok, %{s | connected: false, outbox: []}}

  def handle_call({:add_faults, faults}, _from, s),
    do: {:reply, :ok, %{s | faults: s.faults ++ faults}}

  def handle_call(:requests, _from, s), do: {:reply, Enum.reverse(s.requests), s}
  def handle_call(:sim, _from, s), do: {:reply, s.sim, s}
  def handle_call(:connections, _from, s), do: {:reply, s.connections, s}

  def handle_call({:send, _wire}, _from, %{connected: false} = s),
    do: {:reply, {:error, :closed}, s}

  def handle_call({:send, wire}, _from, s) do
    {fault, faults} =
      case s.faults do
        [fault | rest] -> {fault, rest}
        [] -> {:pass, []}
      end

    {replies, sim} = Sim.handle_wire(s.sim, wire)
    reply = IO.iodata_to_binary(replies)

    s = %{s | faults: faults, sim: sim, requests: request_log(wire, s.requests)}
    s = apply_fault(fault, reply, s)
    {:reply, :ok, %{s | last_reply: if(reply == <<>>, do: s.last_reply, else: reply)}}
  end

  def handle_call(:take, _from, %{connected: false} = s), do: {:reply, {:error, :closed}, s}

  def handle_call(:take, _from, s),
    do: {:reply, {:ok, IO.iodata_to_binary(Enum.reverse(s.outbox))}, %{s | outbox: []}}

  defp request_log(wire, log) do
    case Frame.decode_wire_raw(wire) do
      {:ok, raw} -> [raw | log]
      {:error, _} -> [{:undecodable, wire} | log]
    end
  end

  defp apply_fault(:pass, reply, s), do: queue(s, reply)
  defp apply_fault(:drop, _reply, s), do: s
  defp apply_fault({:garbage, bytes}, reply, s), do: s |> queue(bytes) |> queue(reply)
  defp apply_fault({:reply, wire}, _reply, s), do: queue(s, wire)

  # A stale copy of the previous reply arrives first.
  defp apply_fault(:duplicate, reply, s), do: s |> queue(s.last_reply) |> queue(reply)

  defp apply_fault({:corrupt, index}, reply, s), do: queue(s, corrupt(reply, index))

  defp apply_fault(:reset, _reply, s),
    do: %{s | connected: false, outbox: [], sim: Sim.new(s.sim_opts)}

  defp queue(s, bytes), do: %{s | outbox: [bytes | s.outbox]}

  # Flip one bit inside the raw frame (not the COBS bytes), then re-frame,
  # so the damage reaches the CRC check instead of breaking COBS.
  defp corrupt(<<>>, _index), do: <<>>

  defp corrupt(wire, index) do
    {:ok, raw} = Frame.decode_wire_raw(wire)
    at = rem(index, byte_size(raw))
    <<before::binary-size(at), byte, rest::binary>> = raw
    <<Cobs.encode(<<before::binary, bxor(byte, 0x01), rest::binary>>)::binary, 0>>
  end
end
