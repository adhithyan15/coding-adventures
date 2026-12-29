defmodule CodingAdventures.BoardVm.Test.PtyPeer do
  @moduledoc """
  A pseudo-terminal to open in place of a serial port: the only way to run
  the native port code end to end without a device.

  A few lines of `python3` create the pair and relay the far side to this
  process: bytes written to the pseudo-terminal arrive as
  `{peer, {:data, bytes}}` messages, and `send_bytes/2` is what the port
  reads. The pair belongs to the test; no real serial or USB device is
  opened. Unix only.
  """

  @script """
  import os, pty, select, tty
  far, near = pty.openpty()
  tty.setraw(near)
  os.write(1, os.ttyname(near).encode() + b"\\n")
  while True:
      ready, _, _ = select.select([far, 0], [], [])
      if far in ready:
          os.write(1, os.read(far, 4096))
      if 0 in ready:
          data = os.read(0, 4096)
          if not data:
              break
          os.write(far, data)
  """

  # A far end that has stopped reading: what is written only piles up.
  @deaf """
  import os, pty, tty
  far, near = pty.openpty()
  tty.setraw(near)
  os.write(1, os.ttyname(near).encode() + b"\\n")
  while os.read(0, 4096):
      pass
  """

  # A far end that never stops talking.
  @chatter """
  import os, pty, select, time, tty
  far, near = pty.openpty()
  tty.setraw(near)
  os.write(1, os.ttyname(near).encode() + b"\\n")
  while True:
      ready, room, _ = select.select([0], [far], [], 0.05)
      if ready and not os.read(0, 4096):
          break
      if room:
          os.write(far, b"x")
          time.sleep(0.005)
  """

  @doc "Start a pair. Returns `{peer, path}`; the peer ends with its owner."
  def start(mode \\ :relay) do
    python = System.find_executable("python3") || raise "these tests need python3"
    script = %{relay: @script, deaf: @deaf, chatter: @chatter}[mode]
    peer = Port.open({:spawn_executable, python}, [:binary, args: ["-c", script]])
    {peer, read_path(peer, <<>>)}
  end

  def send_bytes(peer, bytes), do: true = Port.command(peer, bytes)

  @doc "Unplug: the pair disappears under whoever has it open."
  def stop(peer) do
    true = Port.close(peer)
    :ok
  end

  @doc "A line speed the pair accepts: macOS refuses to set one on a pty."
  def baud do
    case :os.type() do
      {:unix, :darwin} -> 0
      _ -> 115_200
    end
  end

  defp read_path(peer, acc) do
    receive do
      {^peer, {:data, bytes}} ->
        case String.split(acc <> bytes, "\n", parts: 2) do
          [path, _] -> path
          [partial] -> read_path(peer, partial)
        end
    after
      10_000 -> raise "no pseudo-terminal"
    end
  end
end
