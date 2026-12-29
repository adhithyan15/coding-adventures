defmodule CodingAdventures.BoardVm.Transport.Fake do
  @moduledoc """
  A transport to a virtual board, with faults injected from below.

  The far end of the "wire" is a `Fake.Link` process that owns a `Sim`
  board (the real Rust device and VM) and a *fault plan*. A background program goes on between
  requests, as on a board and on `sim://`: a few slices pass before each
  request reaches the board. Each request the host sends consumes the next
  fault in the plan (or `:pass` when the plan is empty):

  | Fault             | What the host sees                                   |
  |-------------------|------------------------------------------------------|
  | `:pass`           | the board's real reply                               |
  | `:drop`           | nothing: the request (or its reply) was lost         |
  | `:echo`           | the request itself, as a shorted TX and RX would     |
  | `{:corrupt, i}`   | the reply with data byte `i` changed (COBS code bytes are skipped), so the frame still splits and parses and its CRC fails |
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
    opts = if is_list(opts) and Keyword.keyword?(opts), do: Map.new(opts), else: opts
    opts = if is_map(opts), do: opts, else: %{}

    case Map.fetch(opts, :link) do
      {:ok, link} ->
        # A pid or a GenServer name. A name nobody holds, a dead pid, or a
        # {:via, ...} module that cannot resolve the name is a bad :link,
        # not an exit or a raise inside the board's init.
        if is_pid(link) or CodingAdventures.BoardVm.Board.valid_name?(link) do
          try do
            case Link.connect(link) do
              :ok -> {:ok, %{link: link, decoder: StreamDecoder.new(1024), ready: []}}
              {:error, reason} -> {:error, reason}
            end
          catch
            _kind, _reason -> {:error, {:bad_option, :link, link}}
          end
        else
          {:error, {:bad_option, :link, link}}
        end

      :error ->
        {:error, {:bad_option, :link, nil}}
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

        # An error anywhere in the batch wins, as in Tcp: the stream can no
        # longer be trusted.
        case Enum.find(events, &match?({:error, _}, &1)) do
          {:error, reason} -> {:error, reason}
          nil when events == [] -> {:error, :timeout}
          nil -> deliver(state, Enum.map(events, fn {:frame, f} -> f end))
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

  alias CodingAdventures.BoardVm.Sim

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

  @doc """
  Every request received, as the wire bytes the host sent (COBS-encoded,
  with the terminator), oldest first, across reconnects. Decode one with
  `CodingAdventures.BoardVm.Native.decode_response/1`, which reads any
  frame.
  """
  def requests(link), do: GenServer.call(link, :requests)

  @doc """
  What programs did to the current virtual board, oldest first, since it
  was created (a `:reset` starts a new board and a new list).
  """
  def events(link), do: GenServer.call(link, :events)

  @doc """
  How many events the current board had no room for: those of its exchanges
  and of the time on the link before them. Like `events/1`, a `:reset` starts
  again from none.
  """
  def events_dropped(link), do: GenServer.call(link, :events_dropped)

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
       requests: [],
       events: [],
       events_dropped: 0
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
  def handle_call(:events, _from, s), do: {:reply, Enum.reverse(s.events), s}
  def handle_call(:events_dropped, _from, s), do: {:reply, s.events_dropped, s}
  def handle_call(:connections, _from, s), do: {:reply, s.connections, s}

  def handle_call({:send, _wire}, _from, %{connected: false} = s),
    do: {:reply, {:error, :closed}, s}

  def handle_call({:send, wire}, _from, s) do
    {fault, faults} =
      case s.faults do
        [fault | rest] -> {fault, rest}
        [] -> {:pass, []}
      end

    # The board went on while this request was on its way.
    {:ok, %{events: before, events_dropped: lost_before}} = Sim.link_time(s.sim)
    {:ok, %{reply: reply, events: events, events_dropped: lost}} = Sim.exchange(s.sim, wire)
    events = before ++ events

    s = %{
      s
      | faults: faults,
        requests: [wire | s.requests],
        events: Enum.reverse(events, s.events),
        events_dropped: s.events_dropped + lost_before + lost
    }

    # An echo needs the request, which only this function has.
    fault = if fault == :echo, do: {:reply, wire}, else: fault
    s = apply_fault(fault, reply, s)
    {:reply, :ok, %{s | last_reply: if(reply == <<>>, do: s.last_reply, else: reply)}}
  end

  def handle_call(:take, _from, %{connected: false} = s), do: {:reply, {:error, :closed}, s}

  def handle_call(:take, _from, s),
    do: {:reply, {:ok, IO.iodata_to_binary(Enum.reverse(s.outbox))}, %{s | outbox: []}}

  defp apply_fault(:pass, reply, s), do: queue(s, reply)
  defp apply_fault(:drop, _reply, s), do: s
  defp apply_fault({:garbage, bytes}, reply, s), do: s |> queue(bytes) |> queue(reply)
  defp apply_fault({:reply, wire}, _reply, s), do: queue(s, wire)

  # A stale copy of the previous reply arrives first.
  defp apply_fault(:duplicate, reply, s), do: s |> queue(s.last_reply) |> queue(reply)

  defp apply_fault({:corrupt, index}, reply, s), do: queue(s, corrupt(reply, index))

  defp apply_fault(:reset, _reply, s),
    do: %{
      s
      | connected: false,
        outbox: [],
        sim: Sim.new(s.sim_opts),
        events: [],
        events_dropped: 0
    }

  defp queue(s, bytes), do: %{s | outbox: [bytes | s.outbox]}

  # Change one *data* byte of the COBS-encoded reply, leaving the COBS
  # structure intact, so the frame still splits at its terminator and
  # decodes, and the damage reaches the CRC check. COBS code bytes sit at
  # 0, then at each code byte's position plus its value; every other byte
  # before the terminator is data. A data byte is never 0, and the
  # replacement (b + 1, or 0xFE for 0xFF) is never 0 either.
  defp corrupt(<<>>, _index), do: <<>>

  defp corrupt(wire, index) do
    body = binary_part(wire, 0, byte_size(wire) - 1)
    codes = code_positions(body, 0, MapSet.new())
    data = for i <- 0..(byte_size(body) - 1), not MapSet.member?(codes, i), do: i

    case data do
      [] ->
        wire

      _ ->
        at = Enum.at(data, rem(index, length(data)))
        <<before::binary-size(at), byte, rest::binary>> = wire
        <<before::binary, if(byte == 0xFF, do: 0xFE, else: byte + 1), rest::binary>>
    end
  end

  defp code_positions(body, at, acc) when at >= byte_size(body), do: acc

  defp code_positions(body, at, acc),
    do: code_positions(body, at + :binary.at(body, at), MapSet.put(acc, at))
end
