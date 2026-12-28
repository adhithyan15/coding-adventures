defmodule CodingAdventures.BoardVm.BoardSupervisor do
  @moduledoc """
  A supervisor that keeps one `Board` alive.

  When the link to a board fails, the `Board` process exits on purpose
  (see `Board`'s failure policy). This supervisor restarts it, and the new
  process reconnects and handshakes from scratch. If the link keeps failing
  — the board is unplugged, the network is down — the restart intensity
  (`max_restarts` within `max_seconds`) is exceeded and the supervisor
  itself gives up, passing the problem to *its* supervisor. That escalation
  is the whole point: each level only handles the failures it can.

      children = [
        {CodingAdventures.BoardVm.BoardSupervisor,
         name: MyApp.BenchBoardSup,
         board: [name: MyApp.BenchBoard,
                 transport: {CodingAdventures.BoardVm.Transport.Tcp,
                             host: ~c"192.168.1.40", port: 7000}]}
      ]

  Options: `:board` (the `Board.start_link/1` options), `:max_restarts`
  (default 5), `:max_seconds` (default 10), `:name`.
  """

  use Supervisor

  alias CodingAdventures.BoardVm.Board

  def start_link(opts) do
    with :ok <- check_opts(opts), do: do_start_link(opts)
  end

  # A typo such as max_restart: would otherwise leave the default in force.
  defp check_opts(opts) do
    cond do
      not Keyword.keyword?(opts) ->
        {:error, {:bad_option, :opts, opts}}

      key =
          Enum.find(Keyword.keys(opts), &(&1 not in [:board, :max_restarts, :max_seconds, :name])) ->
        {:error, {:unknown_option, key}}

      not Keyword.has_key?(opts, :board) ->
        {:error, {:bad_option, :board, nil}}

      Keyword.has_key?(opts, :name) and not Board.valid_name?(opts[:name]) ->
        {:error, {:bad_option, :name, opts[:name]}}

      true ->
        Enum.find_value([max_restarts: 0, max_seconds: 1], :ok, fn {key, min} ->
          case Keyword.fetch(opts, key) do
            {:ok, n} when is_integer(n) and n >= min -> nil
            {:ok, n} -> {:error, {:bad_option, key, n}}
            :error -> nil
          end
        end)
    end
  end

  defp do_start_link(opts) do
    {name, opts} = Keyword.pop(opts, :name)

    if name,
      do: Supervisor.start_link(__MODULE__, opts, name: name),
      else: Supervisor.start_link(__MODULE__, opts)
  end

  @doc "The pid of the supervised board, or `nil` while it is restarting."
  def board(supervisor) do
    supervisor
    |> Supervisor.which_children()
    |> Enum.find_value(fn
      {Board, pid, :worker, _} when is_pid(pid) -> pid
      _ -> nil
    end)
  end

  @impl true
  def init(opts) do
    children = [
      %{
        id: Board,
        start: {Board, :start_link, [Keyword.fetch!(opts, :board)]},
        restart: :permanent
      }
    ]

    Supervisor.init(children,
      strategy: :one_for_one,
      max_restarts: Keyword.get(opts, :max_restarts, 5),
      max_seconds: Keyword.get(opts, :max_seconds, 10)
    )
  end
end
