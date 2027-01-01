defmodule CodingAdventures.BoardVm.Transport.Serial.NativePort do
  @moduledoc """
  The production `Serial.Port`: the Rust port code, through the NIF.

  Every call runs on a dirty I/O scheduler. The handle is a NIF resource, so
  a port whose owner dies without closing it is released when the resource
  is garbage collected.
  """

  @behaviour CodingAdventures.BoardVm.Transport.Serial.Port

  alias CodingAdventures.BoardVm.Native

  @impl true
  def open(_arg, path, baud), do: Native.serial_open(path, baud)

  @impl true
  def clear_input(port), do: Native.serial_clear_input(port)

  @impl true
  def write(port, bytes, timeout_ms), do: Native.serial_write(port, bytes, timeout_ms)

  @impl true
  def read(port, max, timeout_ms), do: Native.serial_read(port, max, timeout_ms)

  @impl true
  def close(port), do: Native.serial_close(port)
end
