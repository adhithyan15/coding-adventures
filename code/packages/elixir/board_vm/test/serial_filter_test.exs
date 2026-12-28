defmodule CodingAdventures.BoardVm.SerialFilterTest do
  # The console filter alone: a pure function from received bytes to the
  # bytes the frame decoder may see.
  use ExUnit.Case, async: true

  alias CodingAdventures.BoardVm.Transport.Serial.ConsoleFilter
  alias CodingAdventures.TestBootstrap.Pbt.{Gens, Options, Runner}

  # Feed a list of pieces, collecting what passes; stops at the first error.
  defp feed(pieces, filter \\ ConsoleFilter.new("#BVM")) do
    Enum.reduce_while(pieces, {:ok, <<>>, filter}, fn piece, {:ok, out, filter} ->
      case ConsoleFilter.push(filter, piece) do
        {:ok, kept, filter} -> {:cont, {:ok, out <> kept, filter}}
        error -> {:halt, error}
      end
    end)
  end

  defp passed(pieces) do
    {:ok, out, _} = feed(pieces)
    out
  end

  test "what passes and what is dropped" do
    for {pieces, out} <- [
          {["#BVM ready\0"], ""},
          {["~~noise#BVM ready\0"], ""},
          {["text before #BVM\0"], ""},
          {[<<5, 1, 2, 0>>], <<5, 1, 2, 0>>},
          {["#BVM a\0", <<5, 1, 0>>, "#BVM b\0", <<6, 2, 0>>], <<5, 1, 0, 6, 2, 0>>},
          {["\0\0\0", <<5, 0>>], <<5, 0>>},
          {["#BV\0", "#bvm\0"], "#BV\0#bvm\0"},
          {["#B", "VM split", " text", <<0, 7>>, <<8>>, <<0>>], <<7, 8, 0>>},
          {[<<7, 8>>], ""},
          {["", <<>>], ""}
        ] do
      assert passed(pieces) == out, inspect(pieces)
    end
  end

  test "a chunk may be 65,536 bytes and no longer, terminated or not" do
    max = ConsoleFilter.max_chunk_bytes()
    exact = :binary.copy("a", max)

    assert passed([exact, <<0>>]) == exact <> <<0>>
    assert feed([exact <> "a\0"]) == {:error, :console_chunk_too_large}
    assert feed([exact, "a"]) == {:error, :console_chunk_too_large}
    assert feed([exact, "a\0"]) == {:error, :console_chunk_too_large}
    # Console text is under the same bound.
    assert feed(["#BVM" <> exact <> <<0>>]) == {:error, :console_chunk_too_large}
  end

  test "16 console chunks in a row are accepted, the 17th is not" do
    text = List.duplicate("#BVM x\0", ConsoleFilter.max_discarded())

    assert {:ok, "", filter} = feed(text)
    assert feed(["#BVM x\0"], filter) == {:error, :too_many_console_chunks}

    # An empty chunk is counted like console text, and does not forgive.
    assert feed(["\0"], filter) == {:error, :too_many_console_chunks}
    assert feed([String.duplicate("\0", 17)]) == {:error, :too_many_console_chunks}
    assert {:ok, "", _} = feed([String.duplicate("\0", 16)])

    # A frame starts the count again, within one push or across several.
    assert {:ok, <<1, 0>>, filter} = feed([<<1, 0>>], filter)
    assert {:ok, "", _} = feed(text, filter)
    assert {:ok, <<1, 0, 1, 0>>, _} = feed(text ++ [<<1, 0>>] ++ text ++ [<<1, 0>>])
  end

  test "prefixes are 1 to 32 printable ASCII characters" do
    for good <- ["#", "#BVM", " ", "~", String.duplicate("x", 32)],
        do: assert(ConsoleFilter.valid_prefix?(good), inspect(good))

    for bad <- ["", String.duplicate("x", 33), "a\n", "a\0", "é", ~c"#BVM", :bvm, nil],
        do: refute(ConsoleFilter.valid_prefix?(bad), inspect(bad))
  end

  test "however the stream is cut, exactly the frames come through" do
    # Frames from an alphabet without '#', so none can contain the prefix.
    item =
      Gens.one_of([
        Gens.tuple([
          Gens.constant(:frame),
          Gens.list(Gens.integer(1, 30), 1, 12)
        ]),
        Gens.tuple([
          Gens.constant(:console),
          Gens.list(Gens.integer(1, 30), 0, 12)
        ])
      ])

    gen =
      Gens.tuple([
        Gens.list(item, 0, 12),
        Gens.integer(1, 9)
      ])

    property = fn {items, size} ->
      stream =
        for {kind, bytes} <- items, into: <<>> do
          case kind do
            :frame -> :binary.list_to_bin(bytes) <> <<0>>
            :console -> :binary.list_to_bin(bytes) <> "#BVM" <> <<0>>
          end
        end

      frames =
        for {:frame, bytes} <- items, into: <<>>, do: :binary.list_to_bin(bytes) <> <<0>>

      passed(cut(stream, size)) == frames
    end

    options = Options.new(num_tests: 300, max_shrink_steps: 200, ci: :off)
    verdict = Runner.check(1, gen, options, property)

    assert verdict.passed, inspect(verdict.minimal || verdict.counterexample)
    assert verdict.cases_run == 300
  end

  defp cut(bytes, size) when byte_size(bytes) <= size, do: [bytes]

  defp cut(bytes, size) do
    <<head::binary-size(size), rest::binary>> = bytes
    [head | cut(rest, size)]
  end
end
