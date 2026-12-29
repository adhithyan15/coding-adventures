defmodule CodingAdventures.BoardVm.Test.Fixtures do
  @moduledoc """
  Readers for the shared, language-neutral test data.

  The protocol corpus lives in `code/fixtures/board-vm/protocol/v1/` and is
  read by the Rust, TypeScript, Java and C# packages too: the same rows,
  with expected values written by an independent Python reference, not by
  any of the codecs under test. The BVM20 goldens live inside this package
  (`test/fixtures/bvm20/`) because they were produced once by the Rust
  `bvm-bench emit` tool and are only meaningful next to this SDK's DSL.
  """

  @protocol_dir Path.expand("../../../../../fixtures/board-vm/protocol/v1", __DIR__)
  @bvm20_dir Path.expand("../fixtures/bvm20", __DIR__)

  def protocol_path(name), do: Path.join(@protocol_dir, name)
  def bvm20_path(name), do: Path.join(@bvm20_dir, name)

  @doc "Lowercase hex to bytes; `-` and the empty string are the empty binary."
  def unhex("-"), do: <<>>
  def unhex(""), do: <<>>
  def unhex(hex), do: Base.decode16!(hex, case: :lower)

  def hex(bytes), do: Base.encode16(bytes, case: :lower)

  @doc "Rows of a TSV file whose header line names the columns."
  def tsv(path, opts \\ []) do
    lines =
      path
      |> File.read!()
      |> String.split("\n", trim: true)

    skip = Keyword.get(opts, :skip_comments, true)

    {header, rows} =
      case Keyword.get(opts, :header) do
        nil ->
          [h | rest] = Enum.reject(lines, &(skip and String.starts_with?(&1, "#")))
          {String.split(h, "\t"), rest}

        :comment ->
          [h | rest] = lines
          {h |> String.trim_leading("# ") |> String.split("\t"), rest}
      end

    rows
    |> Enum.reject(&String.starts_with?(&1, "#"))
    |> Enum.map(fn line ->
      fields = String.split(line, "\t")
      Map.new(Enum.zip(header, fields ++ List.duplicate("", length(header) - length(fields))))
    end)
  end

  @doc "The golden module bytes, by name."
  def golden_modules do
    "golden.tsv"
    |> bvm20_path()
    |> tsv()
    |> Map.new(fn %{"name" => name, "module_hex" => hex} -> {name, unhex(hex)} end)
  end

  @doc """
  A Rust VM trace: `{return_kind, return_value, instructions, events}`
  where each event is `{kind, pin, arg}`.
  """
  def vmtrace(name) do
    [first | events] =
      name
      |> Kernel.<>(".vmtrace")
      |> bvm20_path()
      |> File.read!()
      |> String.split("\n", trim: true)

    [_, kind, value, insns] =
      Regex.run(~r/^return kind=(\d+) value=(\d+) insns=(\d+)$/, first)

    events =
      Enum.map(events, fn line ->
        [k, p, a] = line |> String.split(" ") |> Enum.map(&String.to_integer/1)
        {k, p, a}
      end)

    {String.to_integer(kind), String.to_integer(value), String.to_integer(insns), events}
  end
end
