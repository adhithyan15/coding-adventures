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
    Rust validator the board runs, against the capabilities the board
    reported.

  ## The bytes

  Every frame this process sends is built, and every reply decoded, by the
  shared Rust core through `CodingAdventures.BoardVm.Native` (see
  `Session`). This module decides *when* to send what, which reply answers
  which request, and when a link can no longer be trusted.

  ## Options

  * `:transport` — `{module, opts}` implementing `Transport` (required;
    there is deliberately no default backend);
  * `:response_timeout_ms` — how long to wait for each reply (default
    2,000);
  * `:nonce` — a zero-arity function returning a `u32` for `HELLO` (default:
    derived from `:erlang.unique_integer/1`; the nonce correlates, it does
    not authenticate). A value outside `u32` stops `init` with
    `{:bad_option, :nonce, value}` before any link opens;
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

  alias CodingAdventures.BoardVm.{Asm, Capability, Session}

  @default_timeout 2_000
  @default_budget 100_000
  @run_reset_vm 0x01

  # Options are checked in the caller's process, so a mistyped option comes
  # back as `{:error, {:bad_option, key, value}}` or
  # `{:error, {:unknown_option, key}}` instead of crashing the board process
  # (and, for load_and_run, after an upload) or being silently ignored.
  # `:call_timeout` bounds the GenServer call itself.
  @call_opts [:call_timeout]
  @run_opts [
    :reset_vm,
    :keep_handles,
    :background,
    :flags,
    :instruction_budget,
    :time_budget_ms,
    :call_timeout
  ]

  # -- API ---------------------------------------------------------------------

  @default_min_frame_payload 32

  @doc "Start a board process linked to the caller. See the moduledoc for options."
  def start_link(opts) do
    with :ok <- check_keyword(opts),
         :ok <- check_name(opts) do
      {gen_opts, opts} = Keyword.split(opts, [:name])
      GenServer.start_link(__MODULE__, opts, gen_opts)
    end
  end

  @doc "Start a board process without linking (for IEx and scripts; see \"Linking\")."
  def start(opts) do
    with :ok <- check_keyword(opts),
         :ok <- check_name(opts) do
      {gen_opts, opts} = Keyword.split(opts, [:name])
      GenServer.start(__MODULE__, opts, gen_opts)
    end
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

  @doc """
  `PING`: is the board there and answering? Returns `:ok`.

  This is the empty `PING`. BVM01 also defines a four-byte nonce form, but
  the shared Rust host builds only the empty one, and this SDK sends only
  frames Rust builds; the request id already ties the `PONG` to the `PING`.
  """
  def ping(board, opts \\ []) do
    with :ok <- check_opts(opts, @call_opts), do: call(board, :ping, opts)
  end

  @doc """
  Upload a module as `program_id`, in chunks sized to the board's
  `max_frame_payload`. Returns `{:ok, begin_echo}`.

  The module is checked first as `load_and_run/3` checks it: against the
  board's `max_program_bytes`, its callable capabilities and its stack
  limit. A module the board would refuse returns `{:error,
  {:invalid_program, reason}}` before any byte is sent, and the link stays
  up. A refusal in the middle of an upload would leave the link mid-upload,
  which the board process treats as fatal.
  """
  def upload(board, program_id, module, opts \\ []) do
    with :ok <- check_program_id(program_id),
         :ok <- check_module(module),
         :ok <- check_opts(opts, @call_opts),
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
         :ok <- check_run_opts(opts, @run_opts),
         do: call(board, {:run, program_id, opts}, opts)
  end

  @doc "`STOP` the running program. Returns `{:ok, run_report}`."
  def stop(board, opts \\ []) do
    with :ok <- check_opts(opts, @call_opts), do: call(board, :stop, opts)
  end

  @doc "`RESET_VM`: release every runtime resource on the board."
  def reset_vm(board, opts \\ []) do
    with :ok <- check_opts(opts, @call_opts), do: call(board, :reset_vm, opts)
  end

  @doc """
  Validate locally against what the board advertised, upload, then run.
  Options as for `run/3`, plus `:program_id` (default 1).
  """
  def load_and_run(board, module, opts \\ []) do
    with :ok <- check_module_size(module),
         :ok <- check_run_opts(opts, [:program_id | @run_opts]),
         do: call(board, {:load_and_run, module, opts}, opts)
  end

  @run_bool_opts [:reset_vm, :keep_handles, :background]
  # Only bits 0..2 of the RUN flag byte are defined; the encoder refuses the rest.
  @run_ranges [
    flags: 0..0b111,
    instruction_budget: 0..0xFFFF_FFFF,
    time_budget_ms: 0..0xFFFF_FFFF
  ]

  # The NIF takes modules of at most 1 MiB and raises past that; refusing
  # here keeps a caller's oversized module from crashing the board process
  # (and, repeated, from exhausting its supervisor). The error names the
  # size, not the bytes.
  @max_module_bytes 1_048_576

  defp check_module(module) when is_binary(module) and byte_size(module) <= @max_module_bytes,
    do: :ok

  defp check_module(module) when is_binary(module),
    do: {:error, {:bad_option, :module, {:too_large, byte_size(module)}}}

  defp check_module(module), do: {:error, {:bad_option, :module, module}}

  # load_and_run reports a non-binary as an invalid program (below), so
  # only the size is checked in the caller.
  defp check_module_size(module) when is_binary(module), do: check_module(module)
  defp check_module_size(_module), do: :ok

  defp check_keyword(opts) do
    if Keyword.keyword?(opts), do: :ok, else: {:error, {:bad_option, :opts, opts}}
  end

  defp check_opts(opts, allowed) do
    with :ok <- check_keyword(opts), do: check_known(opts, allowed)
  end

  defp check_known(opts, allowed) do
    case Enum.find(opts, fn {key, _} -> key not in allowed end) do
      nil -> :ok
      {key, _} -> {:error, {:unknown_option, key}}
    end
  end

  defp check_program_id(id) when is_integer(id) and id in 0..0xFFFF, do: :ok
  defp check_program_id(id), do: {:error, {:bad_option, :program_id, id}}

  # Options must be a keyword list: Keyword.get would also find a key in a
  # longer tuple such as {:flags, 1, :x}, which the checks below never see.
  defp check_run_opts(opts, allowed) do
    with :ok <- check_opts(opts, allowed), do: check_run_values(opts)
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
  # A bad :call_timeout is an error value, not a FunctionClauseError from
  # GenServer.call in the caller.
  defp call(board, request, opts) do
    case Keyword.get(opts, :call_timeout, :infinity) do
      # Erlang's receive timeout is at most 2^32 - 1 ms; past it
      # GenServer.call would raise after the request was already queued.
      t when t == :infinity or (is_integer(t) and t in 0..0xFFFF_FFFF) ->
        GenServer.call(board, request, t)

      t ->
        {:error, {:bad_option, :call_timeout, t}}
    end
  end

  # -- GenServer ---------------------------------------------------------------

  @impl true
  def init(opts) do
    with {:ok, opts} <- check_start_opts(opts),
         {transport, transport_opts} = opts.transport,
         {:ok, nonce} <- check_nonce(opts.nonce.()),
         {:ok, link} <- transport.connect(transport_opts),
         state = %{
           transport: transport,
           link: link,
           session: Session.new(),
           timeout: opts.response_timeout_ms,
           min_frame_payload: opts.min_frame_payload,
           hello: nil,
           caps: nil,
           callable: MapSet.new()
         },
         {:ok, state} <- handshake(state, nonce) do
      {:ok, state}
    else
      {:error, reason, state} ->
        state.transport.close(state.link)
        {:stop, {:board_link_failed, reason}}

      {:error, {:bad_option, _, _} = reason} ->
        {:stop, reason}

      {:error, {:unknown_option, _} = reason} ->
        {:stop, reason}

      {:error, reason} ->
        {:stop, {:board_link_failed, reason}}
    end
  end

  defp reason(code), do: Session.error_reason(code)

  @doc false
  def default_nonce, do: Bitwise.band(:erlang.unique_integer([:positive]), 0xFFFF_FFFF)

  # Start options are checked before connecting, so a typo opens no link
  # and is not silently ignored: an unknown key is {:unknown_option, key},
  # a bad value {:bad_option, key, value}.
  # :transport is required; its nil default is reported as a bad option.
  @start_defaults %{
    transport: nil,
    response_timeout_ms: @default_timeout,
    nonce: &__MODULE__.default_nonce/0,
    min_frame_payload: @default_min_frame_payload
  }

  defp check_start_opts(opts) do
    with :ok <- check_keyword(opts),
         :ok <- check_known(opts, Map.keys(@start_defaults)) do
      opts = Map.merge(@start_defaults, Map.new(opts))
      Enum.find_value(opts, {:ok, opts}, &bad_start_opt/1)
    end
  end

  # The transport module must exist and implement connect/1; otherwise
  # init would crash with :undef instead of returning an option error.
  defp bad_start_opt({:transport, {module, _}} = opt)
       when is_atom(module) and not is_nil(module) do
    if Code.ensure_loaded?(module) and function_exported?(module, :connect, 1),
      do: nil,
      else: bad_start_opt_value(opt)
  end

  defp bad_start_opt({:response_timeout_ms, t}) when is_integer(t) and t in 1..3_600_000, do: nil
  defp bad_start_opt({:nonce, f}) when is_function(f, 0), do: nil
  defp bad_start_opt({:min_frame_payload, n}) when is_integer(n) and n in 0..0xFFFF, do: nil
  defp bad_start_opt(opt), do: bad_start_opt_value(opt)

  defp bad_start_opt_value({key, value}), do: {:error, {:bad_option, key, value}}

  # A GenServer name: an atom, {:global, term} or {:via, module, term}.
  # BoardSupervisor checks its own :name with the same rule.
  defp check_name(opts) do
    case Keyword.fetch(opts, :name) do
      :error -> :ok
      {:ok, name} -> if valid_name?(name), do: :ok, else: {:error, {:bad_option, :name, name}}
    end
  end

  @doc false
  # nil and false mean "no name" to start_link, and :undefined is what
  # whereis returns for an unregistered name: none of them is a name.
  def valid_name?(name) when name in [nil, false, true, :undefined], do: false
  def valid_name?(name) when is_atom(name), do: true
  def valid_name?({:global, _}), do: true

  def valid_name?({:via, module, _}) when is_atom(module),
    do: Code.ensure_loaded?(module) and function_exported?(module, :register_name, 2)

  def valid_name?(_), do: false

  # Checked before connecting, so a bad nonce function opens no link.
  defp check_nonce(n) when is_integer(n) and n in 0..0xFFFF_FFFF, do: {:ok, n}
  defp check_nonce(n), do: {:error, {:bad_option, :nonce, n}}

  defp handshake(state, nonce) do
    with {:ok, hello, state} <-
           exchange(state, {:hello, Session.host_name(), nonce}, :hello_ack),
         {:ok, hello} <- tag(Session.check_hello_ack(hello, nonce), state),
         :ok <- frame_room(hello, state),
         {:ok, caps, state} <- exchange(state, :caps_query, :caps_report) do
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

  def handle_call(:ping, _from, state) do
    state
    |> exchange(:ping, :pong)
    |> then_check(&Session.check_empty/1)
    |> finish(:recoverable)
  end

  def handle_call({:upload, program_id, module}, _from, state) do
    case check_program(state, module) do
      :ok -> state |> do_upload(program_id, module) |> finish(:fatal)
      {:error, reason} -> {:reply, {:error, {:invalid_program, reason}}, state}
    end
  end

  def handle_call({:run, program_id, opts}, _from, state),
    do: state |> run_program(program_id, opts) |> finish(:recoverable)

  def handle_call(:stop, _from, state) do
    state
    |> exchange(:stop, :run_report)
    |> then_check(&{:ok, &1})
    |> finish(:recoverable)
  end

  def handle_call(:reset_vm, _from, state) do
    state
    |> exchange(:reset_vm, :reset_vm)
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

  # OTP logs the last message and the state when a board process exits
  # abnormally ({:board_link_failed, _}). A module is caller data that may
  # hold anything in its constant pool, so the log shows its size, not its
  # bytes.
  #
  # The :sys debug log (after :sys.log/2) records the same calls, so its
  # entries are redacted too. Some copies are out of this callback's reach:
  # :sys.get_status/1 and :sys.log(board, :get) return sys's own raw debug
  # structure next to the formatted one (both need access to the node),
  # requests still queued in its mailbox (SASL crash reports list them),
  # and the request inside a caller's own exit reason when its call times
  # out or the board dies while it waits.
  @impl true
  def format_status(status) do
    status
    |> redact_key(:message, &redact/1)
    |> redact_key(:log, fn log when is_list(log) -> Enum.map(log, &redact_deep(&1, 4)) end)
  end

  defp redact_key(status, key, fun) do
    case status do
      %{^key => value} -> %{status | key => fun.(value)}
      _ -> status
    end
  end

  defp redact({:upload, id, module}) when is_binary(module),
    do: {:upload, id, {:module_bytes, byte_size(module)}}

  defp redact({:load_and_run, module, opts}) when is_binary(module),
    do: {:load_and_run, {:module_bytes, byte_size(module)}, opts}

  defp redact(message), do: message

  # A debug-log entry wraps the call, e.g. {:in, {:"$gen_call", from,
  # {:upload, ...}}}; walk a few tuple levels to find it.
  defp redact_deep(term, 0), do: term

  defp redact_deep(term, depth) when is_tuple(term) do
    case redact(term) do
      ^term -> term |> Tuple.to_list() |> Enum.map(&redact_deep(&1, depth - 1)) |> List.to_tuple()
      redacted -> redacted
    end
  end

  defp redact_deep(term, _depth), do: term

  @impl true
  def terminate(_reason, %{transport: transport, link: link}) do
    transport.close(link)
  end

  # -- operations ---------------------------------------------------------------

  # The board validates on PROGRAM_END; doing it here first turns a refused
  # upload (fatal: the link is mid-upload) into a clean local error. It is
  # the board's own check: Rust's validator, against the ids the board
  # advertised and its stack limit.
  #
  # Size first: a module past the board's advertised max_program_bytes gets
  # PAYLOAD_TOO_LARGE on PROGRAM_BEGIN, and a module past the NIF's 1 MiB
  # bound would make validate raise inside this process.
  defp check_program(state, module) when is_binary(module) do
    max = state.caps.max_program_bytes

    cond do
      byte_size(module) > max -> {:error, {:too_large, byte_size(module), max}}
      check_module(module) != :ok -> {:error, {:too_large, byte_size(module), @max_module_bytes}}
      true -> Asm.validate(module, state.callable, state.caps.max_stack_values)
    end
  end

  defp check_program(_state, other), do: {:error, {:not_a_module, other}}

  defp do_upload(state, program_id, module) do
    with {:ok, begin, state} <- echoed(state, {:program_begin, program_id, module}),
         {:ok, state} <- chunks(state, program_id, module, 0),
         {:ok, _end, state} <- echoed(state, {:program_end, program_id}) do
      {:ok, begin, state}
    end
  end

  # One upload step whose reply must echo the request exactly.
  defp echoed(state, request) do
    case Session.request(state.session, request) do
      {:ok, built, session} -> %{state | session: session} |> transact(built) |> echo(built)
      {:error, reason} -> {:error, reason, state}
    end
  end

  defp echo({:ok, body, state}, built), do: tag_body(Session.check_echo(body, built), body, state)
  defp echo(other, _built), do: other

  defp tag_body(:ok, body, state), do: {:ok, body, state}
  defp tag_body({:error, reason}, _body, state), do: {:error, reason, state}

  defp chunks(state, _id, module, offset) when offset >= byte_size(module), do: {:ok, state}

  defp chunks(state, id, module, offset) do
    room = state.hello.max_frame_payload

    case Session.program_chunk(state.session, id, module, offset, room) do
      {:ok, built, bytes, session} ->
        with {:ok, _echo, state} <- %{state | session: session} |> transact(built) |> echo(built),
             do: chunks(state, id, module, offset + byte_size(bytes))

      {:error, reason} ->
        {:error, reason, state}
    end
  end

  defp run_program(state, program_id, opts) do
    flags = Keyword.get_lazy(opts, :flags, fn -> run_flags(opts) end)
    budget = Keyword.get(opts, :instruction_budget, @default_budget)
    time = Keyword.get(opts, :time_budget_ms, 0)

    state
    |> exchange({:run, program_id, flags, budget, time}, :run_report)
    |> then_check(&{:ok, &1})
    |> check_program_id(program_id)
  end

  # BVM01: a RUN_REPORT must name the program that was run.
  defp check_program_id({:ok, %{program_id: id} = report, state}, id), do: {:ok, report, state}

  defp check_program_id({:ok, %{program_id: other}, state}, _id),
    do: {:error, {:run_report_program_mismatch, other}, state}

  defp check_program_id(other, _id), do: other

  # -- the exchange --------------------------------------------------------------

  # Build a request with Rust, send it, and wait for the one reply that
  # answers it. Returns {:ok, body, state} | {:board_error, error, state} |
  # {:error, reason, state}.
  defp exchange(state, request, expected) do
    case Session.request(state.session, request) do
      {:ok, built, session} -> transact(%{state | session: session}, built, expected)
      {:error, reason} -> {:error, reason, state}
    end
  end

  defp transact(state, built), do: transact(state, built, elem(built.expect, 0))

  defp transact(state, built, expected) do
    with {:ok, link} <- wrap(state.transport.send_frame(state.link, built.wire), state),
         state = %{state | link: link},
         {:ok, reply, link} <- wrap(state.transport.recv_frame(state.link, state.timeout), state),
         state = %{state | link: link},
         {:ok, response} <- wrap(Session.decode(reply), state) do
      case Session.admit(response, built.request_id, expected) do
        {:ok, body} ->
          {:ok, body, state}

        {:board_error, error} ->
          {:board_error, Map.put(error, :reason, reason(error.code)), state}

        {:error, reason} ->
          {:error, reason, state}
      end
    end
  end

  defp wrap({:error, reason}, state), do: {:error, reason, state}
  defp wrap(ok, _state), do: ok

  defp then_check({:ok, body, state}, check) do
    case check.(body) do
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
