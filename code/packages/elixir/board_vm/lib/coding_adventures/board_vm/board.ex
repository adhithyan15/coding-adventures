defmodule CodingAdventures.BoardVm.Board do
  @moduledoc """
  One board, one process: a `GenServer` that owns a link to a Board VM.

  Hardware links are unreliable. A USB cable is unplugged, a board resets
  mid-upload, a bit flips on a long wire, a reply never comes. A client
  *object* that hits one of these is left in an unknown state: was the
  upload half done? which request id is the board expecting? The BEAM's
  answer is not to recover in place but to **let it crash**: the process
  dies, its supervisor starts a fresh one, and the fresh one connects and
  handshakes from nothing. State that might be wrong is thrown away instead
  of patched.

      Supervisor
          `-- Board  (transport, session, cached HELLO_ACK + CAPS_REPORT)
                 |
                 `-- link --> board

  ## Lifecycle

  `init/1` connects the injected transport, sends `HELLO` and `CAPS_QUERY`,
  and keeps the answers. If any of that fails, `init/1` fails and the
  supervisor retries.

  ## Failure policy

  * A **board error** (a correctly correlated `ERROR` reply) to `PING`,
    `RUN`, `STOP` or `RESET_VM` is an ordinary answer: the caller gets
    `{:error, {:board, error}}` and the link stays up. `error.reason` is
    BVM01's name for the code as an atom (`:handle_not_found`, …), and
    `error.code` the number itself.
  * Anything that makes the link's state **ambiguous** — a transport error,
    a timeout, a frame that fails its CRC, a reply with the wrong id or
    shape, or any error in the middle of an upload — is returned to the
    caller as `{:error, reason}`, and then the process exits with
    `{:board_link_failed, reason}`. The supervisor restarts it.
  * A program the board would refuse is refused **before** any byte is
    sent: `{:error, {:invalid_program, reason}}`, checked with the same
    validator the board runs, against the capabilities the board reported.

  ## Options

  * `:transport` — `{module, opts}` implementing `Transport` (required;
    there is deliberately no default backend);
  * `:response_timeout_ms` — how long to wait for each reply (default
    2,000);
  * `:nonce` — a zero-arity function returning a `u32` for `HELLO` (default:
    derived from `:erlang.unique_integer/1`; the nonce correlates, it does
    not authenticate);
  * `:min_frame_payload` — refuse a board whose `HELLO_ACK` advertises a
    smaller `max_frame_payload` (default 32). BVM01 sets no minimum, but a
    board advertising almost none would force one byte per round trip and
    stretch an upload into hours;
  * `:name` — passed to `GenServer.start_link/3`.

  ## Linking

  `start_link/1` links the board process to its caller, as every OTP
  `start_link` does. A board that fails its handshake therefore sends the
  caller an exit signal, so call it from a supervisor (see
  `BoardSupervisor`) or from a process that traps exits. For a quick try in
  IEx or a script, `start/1` starts the same process without linking.

  Erlang callers use the same functions:

      {ok, Board} = 'Elixir.CodingAdventures.BoardVm.Board':start(
          [{transport, {'Elixir.CodingAdventures.BoardVm.Transport.Tcp',
                        [{host, "127.0.0.1"}, {port, 7000}]}}]),
      {ok, Report} = 'Elixir.CodingAdventures.BoardVm.Board':load_and_run(Board, Module, []).
  """

  use GenServer

  alias CodingAdventures.BoardVm.{Bvm1, Capability, Frame, Session, Validator}

  @default_timeout 2_000
  @default_budget 100_000
  @run_reset_vm 0x01

  # -- API ---------------------------------------------------------------------

  @default_min_frame_payload 32

  @doc "Start a board process linked to the caller. See the moduledoc for options."
  def start_link(opts) do
    {gen_opts, opts} = Keyword.split(opts, [:name])
    GenServer.start_link(__MODULE__, opts, gen_opts)
  end

  @doc "Start a board process without linking (for IEx and scripts; see \"Linking\")."
  def start(opts) do
    {gen_opts, opts} = Keyword.split(opts, [:name])
    GenServer.start(__MODULE__, opts, gen_opts)
  end

  @doc false
  def child_spec(opts) do
    %{
      id: Keyword.get(opts, :id, __MODULE__),
      start: {__MODULE__, :start_link, [Keyword.delete(opts, :id)]}
    }
  end

  @doc """
  What the board said about itself: `%{hello: hello_ack, caps: caps_report,
  callable: MapSet of callable capability ids}`.
  """
  def info(board), do: GenServer.call(board, :info)

  @doc "`PING`. Pass `nonce: n` for the strict four-byte form."
  def ping(board, opts \\ []) do
    with :ok <- check_keyword(opts),
         :ok <- check_nonce(Keyword.get(opts, :nonce)),
         do: call(board, {:ping, Keyword.get(opts, :nonce)}, opts)
  end

  @doc """
  Upload a module as `program_id`, in chunks sized to the board's
  `max_frame_payload`. Returns `{:ok, begin_echo}`.
  """
  def upload(board, program_id, module, opts \\ []) do
    with :ok <- check_program_id(program_id),
         :ok <- check_module(module),
         :ok <- check_keyword(opts),
         do: call(board, {:upload, program_id, module}, opts)
  end

  @doc """
  `RUN` an uploaded program. Returns `{:ok, run_report}`.

  Options:

  * `:reset_vm` — start from a fresh VM (default `true`);
  * `:keep_handles` — leave GPIO and other handles open after the run
    (default `false`);
  * `:background` — return after the first budget slice while the program
    keeps running; `stop/1` ends it (default `false`);
  * `:instruction_budget` (default 100,000) and `:time_budget_ms`
    (default 0, none);
  * `:flags` — the raw BVM01 flag byte, which replaces the three booleans.
  """
  def run(board, program_id, opts \\ []) do
    with :ok <- check_program_id(program_id),
         :ok <- check_run_opts(opts),
         do: call(board, {:run, program_id, opts}, opts)
  end

  @doc "`STOP` the running program. Returns `{:ok, run_report}`."
  def stop(board, opts \\ []), do: call(board, :stop, opts)

  @doc "`RESET_VM`: release every runtime resource on the board."
  def reset_vm(board, opts \\ []), do: call(board, :reset_vm, opts)

  @doc """
  Validate locally against what the board advertised, upload, then run.
  Options as for `run/3`, plus `:program_id` (default 1).
  """
  def load_and_run(board, module, opts \\ []) do
    with :ok <- check_run_opts(opts), do: call(board, {:load_and_run, module, opts}, opts)
  end

  # Run options are checked in the caller's process, so a mistyped option
  # comes back as `{:error, {:bad_option, key, value}}` instead of crashing
  # the board process (and, for load_and_run, after an upload).
  @run_bool_opts [:reset_vm, :keep_handles, :background]
  # Only bits 0..2 of the RUN flag byte are defined; the encoder refuses the rest.
  @run_ranges [
    flags: 0..0b111,
    instruction_budget: 0..0xFFFF_FFFF,
    time_budget_ms: 0..0xFFFF_FFFF
  ]

  defp check_nonce(nil), do: :ok
  defp check_nonce(n) when is_integer(n) and n in 0..0xFFFF_FFFF, do: :ok
  defp check_nonce(n), do: {:error, {:bad_option, :nonce, n}}

  defp check_module(module) when is_binary(module), do: :ok
  defp check_module(module), do: {:error, {:bad_option, :module, module}}

  defp check_keyword(opts) do
    if Keyword.keyword?(opts), do: :ok, else: {:error, {:bad_option, :opts, opts}}
  end

  defp check_program_id(id) when is_integer(id) and id in 0..0xFFFF, do: :ok
  defp check_program_id(id), do: {:error, {:bad_option, :program_id, id}}

  # Options must be a keyword list: Keyword.get would also find a key in a
  # longer tuple such as {:flags, 1, :x}, which the checks below never see.
  defp check_run_opts(opts) do
    with :ok <- check_keyword(opts), do: check_run_values(opts)
  end

  defp check_run_values(opts) do
    Enum.find_value(opts, :ok, fn
      {key, value} when key in @run_bool_opts and not is_boolean(value) ->
        {:error, {:bad_option, key, value}}

      {key, value} when is_map_key(%{flags: 0, instruction_budget: 0, time_budget_ms: 0}, key) ->
        if is_integer(value) and value in Keyword.fetch!(@run_ranges, key),
          do: nil,
          else: {:error, {:bad_option, key, value}}

      {:program_id, value} when not (is_integer(value) and value in 0..0xFFFF) ->
        {:error, {:bad_option, :program_id, value}}

      _ ->
        nil
    end)
  end

  # A call's own deadline must outlast every reply it waits for, or the
  # caller would give up while the board process is still working.
  defp call(board, request, opts) do
    GenServer.call(board, request, Keyword.get(opts, :call_timeout, :infinity))
  end

  # -- GenServer ---------------------------------------------------------------

  @impl true
  def init(opts) do
    {transport, transport_opts} = Keyword.fetch!(opts, :transport)
    timeout = Keyword.get(opts, :response_timeout_ms, @default_timeout)
    nonce_fun = Keyword.get(opts, :nonce, &default_nonce/0)

    with {:ok, link} <- transport.connect(transport_opts),
         state = %{
           transport: transport,
           link: link,
           session: Session.new(),
           timeout: timeout,
           min_frame_payload: Keyword.get(opts, :min_frame_payload, @default_min_frame_payload),
           hello: nil,
           caps: nil,
           callable: MapSet.new()
         },
         {:ok, state} <- handshake(state, nonce_fun.()) do
      {:ok, state}
    else
      {:error, reason, state} ->
        state.transport.close(state.link)
        {:stop, {:board_link_failed, reason}}

      {:error, reason} ->
        {:stop, {:board_link_failed, reason}}
    end
  end

  # BVM01's error codes as atoms, so a caller can match
  # `{:error, {:board, %{reason: :handle_not_found}}}` instead of 0x0102.
  # The numeric `code` stays in the map; a code this table does not know
  # (a newer board, a vendor extension) is `:unknown`.
  @error_reasons %{
    0x0001 => :invalid_frame,
    0x0002 => :unsupported_version,
    0x0003 => :unsupported_message,
    0x0004 => :payload_too_large,
    0x0005 => :bad_crc,
    0x0100 => :unsupported_capability,
    0x0101 => :resource_busy,
    0x0102 => :handle_not_found,
    0x0200 => :invalid_program,
    0x0201 => :invalid_bytecode,
    0x0202 => :stack_overflow,
    0x0203 => :stack_underflow,
    0x0204 => :budget_exceeded,
    0x0300 => :storage_unavailable,
    0x0301 => :storage_full,
    0x0400 => :board_fault
  }

  defp reason(code), do: Map.get(@error_reasons, code, :unknown)

  defp default_nonce, do: Bitwise.band(:erlang.unique_integer([:positive]), 0xFFFF_FFFF)

  defp handshake(state, nonce) do
    with {:ok, payload, state} <- exchange(state, &Session.hello(&1, nonce), :hello_ack),
         {:ok, hello} <- tag(Session.check_hello_ack(payload, nonce), state),
         :ok <- frame_room(hello, state),
         {:ok, payload, state} <- exchange(state, &Session.caps_query/1, :caps_report),
         {:ok, caps} <- tag(Session.check_caps_report(payload), state) do
      {:ok,
       %{state | hello: hello, caps: caps, callable: Capability.callable_ids(caps.capabilities)}}
    else
      {:board_error, error, state} -> {:error, {:board, error}, state}
      other -> other
    end
  end

  # RunRequest flag bits (BVM01): 0 reset_vm_before_run,
  # 1 keep_handles_after_run, 2 background_run.
  defp run_flags(opts) do
    [
      {Keyword.get(opts, :reset_vm, true), @run_reset_vm},
      {Keyword.get(opts, :keep_handles, false), 0x02},
      {Keyword.get(opts, :background, false), 0x04}
    ]
    |> Enum.reduce(0, fn
      {true, bit}, flags -> Bitwise.bor(flags, bit)
      {false, _bit}, flags -> flags
    end)
  end

  defp frame_room(%{max_frame_payload: n}, %{min_frame_payload: min} = state) when n < min,
    do: {:error, {:frame_payload_too_small, n}, state}

  defp frame_room(_hello, _state), do: :ok

  defp tag({:error, reason}, state), do: {:error, reason, state}
  defp tag(ok, _state), do: ok

  @impl true
  def handle_call(:info, _from, state),
    do: {:reply, %{hello: state.hello, caps: state.caps, callable: state.callable}, state}

  def handle_call({:ping, nonce}, _from, state) do
    state
    |> exchange(&Session.ping(&1, nonce), :pong)
    |> then_check(fn payload ->
      if nonce, do: Session.check_pong(payload, nonce), else: Session.check_empty(payload)
    end)
    |> finish(:recoverable)
  end

  def handle_call({:upload, program_id, module}, _from, state),
    do: state |> do_upload(program_id, module) |> finish(:fatal)

  def handle_call({:run, program_id, opts}, _from, state),
    do: state |> run_program(program_id, opts) |> finish(:recoverable)

  def handle_call(:stop, _from, state) do
    state
    |> exchange(&Session.stop/1, :run_report)
    |> then_check(&Session.check_run_report/1)
    |> finish(:recoverable)
  end

  def handle_call(:reset_vm, _from, state) do
    state
    |> exchange(&Session.reset_vm/1, :reset_vm)
    |> then_check(&Session.check_empty/1)
    |> finish(:recoverable)
  end

  def handle_call({:load_and_run, module, opts}, _from, state) do
    program_id = Keyword.get(opts, :program_id, 1)

    case check_program(state, module) do
      :ok ->
        case do_upload(state, program_id, module) do
          {:ok, _begin, state} -> state |> run_program(program_id, opts) |> finish(:recoverable)
          failure -> finish(failure, :fatal)
        end

      {:error, reason} ->
        {:reply, {:error, {:invalid_program, reason}}, state}
    end
  end

  @impl true
  def terminate(_reason, %{transport: transport, link: link}) do
    transport.close(link)
  end

  # -- operations ---------------------------------------------------------------

  # The board validates on PROGRAM_END; doing it here first turns a refused
  # upload (fatal: the link is mid-upload) into a clean local error.
  defp check_program(state, module) when is_binary(module) do
    with {:ok, parsed} <- Bvm1.parse(module) do
      Validator.validate(parsed, state.callable, state.caps.max_stack_values)
    end
  end

  defp check_program(_state, other), do: {:error, {:not_a_module, other}}

  defp do_upload(state, program_id, module) do
    begin = Session.begin_payload(program_id, module)
    size = max(Session.chunk_size(state.hello.max_frame_payload), 1)

    with {:ok, payload, state} <-
           exchange(state, &Session.program_begin(&1, program_id, module), :program_begin),
         :ok <- tag_ok(Session.check_echo(:program_begin, payload, begin), state),
         {:ok, state} <- chunks(state, program_id, module, 0, size),
         {:ok, payload, state} <-
           exchange(state, &Session.program_end(&1, program_id), :program_end),
         :ok <-
           tag_ok(Session.check_echo(:program_end, payload, %{program_id: program_id}), state) do
      {:ok, begin, state}
    end
  end

  defp tag_ok(:ok, _state), do: :ok
  defp tag_ok({:error, reason}, state), do: {:error, reason, state}

  defp chunks(state, _id, module, offset, _size) when offset >= byte_size(module),
    do: {:ok, state}

  defp chunks(state, id, module, offset, size) do
    bytes = binary_part(module, offset, min(size, byte_size(module) - offset))
    expected = %{program_id: id, offset: offset, bytes: bytes}

    with {:ok, payload, state} <-
           exchange(state, &Session.program_chunk(&1, id, offset, bytes), :program_chunk),
         :ok <- tag_ok(Session.check_echo(:program_chunk, payload, expected), state) do
      chunks(state, id, module, offset + byte_size(bytes), size)
    end
  end

  defp run_program(state, program_id, opts) do
    flags = Keyword.get_lazy(opts, :flags, fn -> run_flags(opts) end)
    budget = Keyword.get(opts, :instruction_budget, @default_budget)
    time = Keyword.get(opts, :time_budget_ms, 0)

    state
    |> exchange(&Session.run(&1, program_id, flags, budget, time), :run_report)
    |> then_check(&Session.check_run_report/1)
    |> check_program_id(program_id)
  end

  # BVM01: a RUN_REPORT must name the program that was run.
  defp check_program_id({:ok, %{program_id: id} = report, state}, id), do: {:ok, report, state}

  defp check_program_id({:ok, %{program_id: other}, state}, _id),
    do: {:error, {:run_report_program_mismatch, other}, state}

  defp check_program_id(other, _id), do: other

  # -- the exchange --------------------------------------------------------------

  # Send one request and wait for the one reply that answers it.
  # Returns {:ok, payload, state} | {:board_error, error, state} | {:error, reason, state}.
  defp exchange(state, build, expected) do
    {id, wire, session} = build.(state.session)
    state = %{state | session: session}

    with {:ok, link} <- wrap(state.transport.send_frame(state.link, wire), state),
         state = %{state | link: link},
         {:ok, reply, link} <- wrap(state.transport.recv_frame(state.link, state.timeout), state),
         state = %{state | link: link},
         {:ok, frame} <- wrap(Frame.decode_wire(reply), state) do
      case Session.admit(frame, id, expected) do
        {:ok, payload} ->
          {:ok, payload, state}

        {:board_error, error} ->
          {:board_error, Map.put(error, :reason, reason(error.code)), state}

        {:error, reason} ->
          {:error, reason, state}
      end
    end
  end

  defp wrap({:error, reason}, state), do: {:error, reason, state}
  defp wrap(ok, _state), do: ok

  defp then_check({:ok, payload, state}, check) do
    case check.(payload) do
      :ok -> {:ok, :ok, state}
      {:ok, value} -> {:ok, value, state}
      {:error, reason} -> {:error, reason, state}
    end
  end

  defp then_check(other, _check), do: other

  # Map an operation's outcome to a GenServer reply, applying the policy.
  defp finish({:ok, :ok, state}, _kind), do: {:reply, :ok, state}
  defp finish({:ok, value, state}, _kind), do: {:reply, {:ok, value}, state}

  defp finish({:board_error, error, state}, :recoverable),
    do: {:reply, {:error, {:board, error}}, state}

  defp finish({:board_error, error, state}, :fatal),
    do: {:stop, {:board_link_failed, {:board, error}}, {:error, {:board, error}}, state}

  defp finish({:error, reason, state}, _kind),
    do: {:stop, {:board_link_failed, reason}, {:error, reason}, state}
end
