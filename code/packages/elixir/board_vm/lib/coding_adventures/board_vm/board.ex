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
    `{:error, {:board, error}}` and the link stays up.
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
  * `:name` — passed to `GenServer.start_link/3`.

  Erlang callers use the same functions:

      {ok, Board} = 'Elixir.CodingAdventures.BoardVm.Board':start_link(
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

  @doc "Start a board process. See the moduledoc for options."
  def start_link(opts) do
    {gen_opts, opts} = Keyword.split(opts, [:name])
    GenServer.start_link(__MODULE__, opts, gen_opts)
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
  def ping(board, opts \\ []), do: call(board, {:ping, Keyword.get(opts, :nonce)}, opts)

  @doc """
  Upload a module as `program_id`, in chunks sized to the board's
  `max_frame_payload`. Returns `{:ok, begin_echo}`.
  """
  def upload(board, program_id, module, opts \\ []),
    do: call(board, {:upload, program_id, module}, opts)

  @doc """
  `RUN` an uploaded program. Options: `:flags` (default
  `reset_vm_before_run`), `:instruction_budget` (default 100,000),
  `:time_budget_ms` (default 0, none). Returns `{:ok, run_report}`.
  """
  def run(board, program_id, opts \\ []), do: call(board, {:run, program_id, opts}, opts)

  @doc "`STOP` the running program. Returns `{:ok, run_report}`."
  def stop(board, opts \\ []), do: call(board, :stop, opts)

  @doc "`RESET_VM`: release every runtime resource on the board."
  def reset_vm(board, opts \\ []), do: call(board, :reset_vm, opts)

  @doc """
  Validate locally against what the board advertised, upload, then run.
  Options as for `run/3`, plus `:program_id` (default 1).
  """
  def load_and_run(board, module, opts \\ []) do
    call(board, {:load_and_run, module, opts}, opts)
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

  defp default_nonce, do: Bitwise.band(:erlang.unique_integer([:positive]), 0xFFFF_FFFF)

  defp handshake(state, nonce) do
    with {:ok, payload, state} <- exchange(state, &Session.hello(&1, nonce), :hello_ack),
         {:ok, hello} <- tag(Session.check_hello_ack(payload, nonce), state),
         {:ok, payload, state} <- exchange(state, &Session.caps_query/1, :caps_report),
         {:ok, caps} <- tag(Session.check_caps_report(payload), state) do
      {:ok,
       %{state | hello: hello, caps: caps, callable: Capability.callable_ids(caps.capabilities)}}
    else
      {:board_error, error, state} -> {:error, {:board, error}, state}
      other -> other
    end
  end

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
    flags = Keyword.get(opts, :flags, @run_reset_vm)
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
        {:ok, payload} -> {:ok, payload, state}
        {:board_error, error} -> {:board_error, error, state}
        {:error, reason} -> {:error, reason, state}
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
