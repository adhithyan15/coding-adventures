defmodule CodingAdventures.BoardVm.Transport.Serial.Port do
  @moduledoc """
  The five things `Transport.Serial` needs from a serial port, and nothing
  else.

  The transport never names a concrete port. It is handed a module that
  implements this behaviour: `Serial.NativePort` (the default, the Rust
  port code through the NIF) or anything else, such as a test's scripted
  fake. That is how every failure a cable can produce is tested without a
  cable.

  `handle` is whatever `open/3` returned. `arg` is the second half of a
  `{module, arg}` backend option (`nil` when the option is just a module).
  """

  @type handle :: term()

  @doc "Open `path` at `baud` (8N1, DTR asserted)."
  @callback open(arg :: term(), path :: String.t(), baud :: pos_integer()) ::
              {:ok, handle()} | {:error, term()}

  @doc "Discard everything received and not yet read."
  @callback clear_input(handle()) :: :ok | {:error, term()}

  @doc """
  One write, returning within about `timeout_ms` whatever the far end does.
  `{:ok, n}` says how many bytes were taken, which may be fewer than offered,
  or 0 when there is no room; the transport offers the rest again until its
  own deadline.
  """
  @callback write(handle(), binary(), timeout_ms :: pos_integer()) ::
              {:ok, non_neg_integer()} | {:error, term()}

  @doc """
  Wait up to `timeout_ms` for up to `max` bytes. `{:ok, <<>>}` means nothing
  arrived in time; `{:error, :closed}` means the device has gone.
  """
  @callback read(handle(), max :: pos_integer(), timeout_ms :: non_neg_integer()) ::
              {:ok, binary()} | {:error, term()}

  @doc "Release the port. Safe to call twice."
  @callback close(handle()) :: :ok | {:error, term()}
end
