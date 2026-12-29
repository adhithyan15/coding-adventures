defmodule CodingAdventures.BoardVm.ResetVmTest do
  # RESET_VM end to end (#24250): the board process, over real frames, against
  # a virtual board. The rows are the ones every SDK runs.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm.{Asm, Board, Sim}
  alias CodingAdventures.BoardVm.Transport.Fake
  alias CodingAdventures.BoardVm.Transport.Fake.Link

  @rows_file Path.expand("../../../../fixtures/board-vm/reset-vm/sim.tsv", __DIR__)
  @external_resource @rows_file

  @rows @rows_file
        |> File.read!()
        |> String.split("\n", trim: true)
        |> Enum.reject(&(String.starts_with?(&1, "#") or String.starts_with?(&1, "id\t")))
        |> Enum.map(&String.split(&1, "\t"))

  # gpio.open(13, output), then return the handle: nothing is left on the VM
  # stack, so it can be run again.
  @open_d13 [{:push_u8, 13}, {:push_u8, 1}, {:call_u8, 0x01}, :return_top]
  @keep [reset_vm: false, keep_handles: true]

  defp start(scenario) do
    {:ok, link} = Link.start_link(sim_opts: [scenario: scenario])
    {:ok, board} = Board.start_link(transport: {Fake, link: link})
    {link, board}
  end

  defp open_and_keep(board) do
    {:ok, module} = Asm.assemble(@open_d13, max_stack: 2)
    {:ok, _} = Board.upload(board, 1, module)
    {:ok, %{status: :halted}} = Board.run(board, 1, @keep)
  end

  # The events the board records while `fun` runs.
  defp events_of(link, fun) do
    seen = length(Link.events(link))
    fun.()
    Enum.drop(Link.events(link), seen)
  end

  test "a refused close has no .vmtrace kind, and is left out of a trace" do
    assert Sim.trace([{:gpio_close_failed, 13}, {:gpio_close, 13}]) == [{4, 13, 0}]
  end

  # The control: what RESET_VM is being asked to undo.
  test "without a reset the kept pin is in the way" do
    {_link, board} = start("board esp32")
    open_and_keep(board)
    assert {:error, {:board, %{message: message}}} = Board.run(board, 1, @keep)
    assert message =~ "resource busy while kept handles"
  end

  test "there are three shared rows, in the columns this reads" do
    assert "# bvm-reset-vm-v2\n" <> _ = File.read!(@rows_file)
    assert length(@rows) == 3
  end

  test "a run refused for its stack depth says so" do
    {_link, board} = start("board esp32")
    # Returns a copy of the handle, leaving one on the stack.
    {:ok, module} = Asm.assemble(List.insert_at(@open_d13, -2, :dup), max_stack: 2)
    {:ok, _} = Board.upload(board, 1, module)
    {:ok, %{status: :halted}} = Board.run(board, 1, @keep)
    assert {:error, {:board, %{message: message}}} = Board.run(board, 1, @keep)
    assert message =~ "entry stack depth 1, expected 0"
  end

  for [name, scenario, closes, reply] <- @rows do
    test "#{name}: a reset releases what a program kept open" do
      {link, board} = start(String.replace(unquote(scenario), "|", "\n"))
      opened = events_of(link, fn -> open_and_keep(board) end)
      assert opened == [{:gpio_open, 13, :output}]

      events =
        events_of(link, fn ->
          case unquote(reply) do
            "ok" ->
              assert Board.reset_vm(board) == :ok

            report ->
              assert {:error, error} = Board.reset_vm(board)
              assert inspect(error) =~ report
          end
        end)

      seen =
        for {kind, pin} <- events, kind in [:gpio_close, :gpio_close_failed], do: "#{kind}:#{pin}"

      assert Enum.join(seen, ";") == unquote(closes)

      # A new program can open it, whatever the reset had to report.
      assert {:gpio_open, 13, :output} in events_of(link, fn -> open_and_keep(board) end)
    end
  end
end
