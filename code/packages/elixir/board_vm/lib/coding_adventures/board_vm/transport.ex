defmodule CodingAdventures.BoardVm.Transport do
  @moduledoc """
  The one place the outside world enters: a behaviour for moving wire
  frames to and from a board.

  Everything else in this package is pure. The `Board` process is handed a
  transport *module and its options* by whoever starts it — there is no
  default and no global — so a test passes `Transport.Fake`, an application
  passes `Transport.Tcp`, and a future serial transport would slot in
  without touching any other code:

      Board.start_link(transport: {Transport.Tcp, host: ~c"127.0.0.1", port: 7000})

  A transport moves *wire frames* (COBS-encoded, `0x00`-terminated). It does
  not interpret them. `recv_frame/2` returns one complete frame or an error;
  a transport over a byte stream uses `StreamDecoder` to find the frame
  boundaries.

  Errors are plain terms. The board process treats any of them as a lost
  link: it reports the error to the caller and crashes so its supervisor can
  start over with a fresh connection.
  """

  @type state :: term()

  @doc "Open the link. Called by the board process in `init/1`."
  @callback connect(opts :: term()) :: {:ok, state()} | {:error, term()}

  @doc "Send one wire frame."
  @callback send_frame(state(), wire :: iodata()) :: {:ok, state()} | {:error, term()}

  @doc "Wait up to `timeout_ms` for one complete wire frame."
  @callback recv_frame(state(), timeout_ms :: non_neg_integer()) ::
              {:ok, binary(), state()} | {:error, term()}

  @doc "Release the link. Must not raise."
  @callback close(state()) :: :ok
end
