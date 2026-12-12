defmodule CodingAdventures.HistoricalWebAssuranceTest do
  use ExUnit.Case, async: false
  import Bitwise

  alias CodingAdventures.HistoricalWeb, as: Web
  alias CodingAdventures.HistoricalWeb.Error
  alias CodingAdventures.TestBootstrap.CorpusJson.StrictJson
  alias CodingAdventures.TestBootstrap.Pbt.{Gens, Runner}
  alias CodingAdventures.TestBootstrap.Pbt.Options, as: PbtOptions
  alias CodingAdventures.TestBootstrap.Fuzz
  alias CodingAdventures.TestBootstrap.Fuzz.{Handle, Report}

  defp fixture do
    root = Path.expand("../../../../specs/fixtures/historical-web-v1/vectors.json", __DIR__)
    root |> File.read!() |> StrictJson.parse()
  end

  defp hex(hex), do: Base.decode16!(hex, case: :mixed)

  defp expected_tree(items) do
    Enum.map(items, fn
      text when is_binary(text) ->
        text

      %{"tag" => tag, "attributes" => attrs, "children" => children} ->
        %{
          tag: tag,
          attributes: Map.reject(attrs, fn {_k, v} -> is_nil(v) end),
          children: expected_tree(children)
        }
    end)
  end

  defp arena_tree(doc) do
    walk = fn walk, index ->
      node = Web.node_at(doc, index) || flunk("node link outside arena")

      if node.kind == :text do
        node.text
      else
        attrs =
          if node.attribute_count == 0 do
            %{}
          else
            Enum.reduce(
              node.first_attribute_index..(node.first_attribute_index + node.attribute_count - 1),
              %{},
              fn i, acc ->
                attr = Web.attribute_at(doc, i) || flunk("attribute range outside arena")
                Map.put(acc, attr.name, attr.value)
              end
            )
          end

        children =
          Stream.iterate(node.first_child_index, fn i ->
            (Web.node_at(doc, i) || %{next_sibling_index: -1}).next_sibling_index
          end)
          |> Enum.take_while(&(&1 != -1))
          |> Enum.map(&walk.(walk, &1))

        %{
          tag: node.tag,
          attributes: Map.reject(attrs, fn {_k, v} -> is_nil(v) end),
          children: children
        }
      end
    end

    Stream.iterate(Web.first_root(doc), fn i ->
      (Web.node_at(doc, i) || %{next_sibling_index: -1}).next_sibling_index
    end)
    |> Enum.take_while(&(&1 != -1))
    |> Enum.map(&walk.(walk, &1))
  end

  test "shared fixture covers requests, responses, HTML, and the complete exchange" do
    data = fixture()
    http = data["http-0.9"]

    for v <- http["requests"] do
      assert Web.encode_http09_request(v["address"]) == "GET " <> v["address"] <> "\r\n"
      assert Web.parse_http09_request(hex(v["wire_hex"])) == v["address"]
    end

    for address <- http["invalid_addresses"] do
      assert_raise Error, fn -> Web.encode_http09_request(address) end
    end

    for request <- http["invalid_request_hex"] do
      assert_raise Error, fn -> Web.parse_http09_request(hex(request)) end
    end

    for v <- http["responses"],
        do: assert(Web.decode_http09_response(hex(v["wire_hex"])) == v["body"])

    for response <- http["invalid_response_hex"] do
      assert_raise Error, fn -> Web.decode_http09_response(hex(response)) end
    end

    assert length(data["html-tags-1992"]) == 13

    for v <- data["html-tags-1992"] do
      actual = arena_tree(Web.parse_html_tags_1992(v["source"]))
      expected = expected_tree(v["tree"])

      assert actual == expected,
             "#{v["id"]} actual=#{inspect(actual)} expected=#{inspect(expected)}"
    end

    assert length(data["exchanges"]) == 1

    for e <- data["exchanges"] do
      assert Web.parse_http09_request(hex(e["request_hex"])) == e["address"]
      assert Web.encode_http09_request(e["address"]) == hex(e["request_hex"])

      assert Web.parse_html_tags_1992(Web.decode_http09_response(hex(e["response_hex"])))
             |> Web.node_count() > 0
    end
  end

  test "typed HTTP errors keep kinds and byte offsets, including malformed argument types" do
    for {call, kind, offset} <- [
          {fn -> Web.encode_http09_request("/bad\0") end, :invalid_address, 4},
          {fn -> Web.parse_http09_request("GET \n") end, :invalid_request, 4},
          {fn -> Web.parse_http09_request("GEx /\n") end, :invalid_request, 2},
          {fn -> Web.parse_http09_request("GET /é\n") end, :invalid_request, 5},
          {fn -> Web.decode_http09_response("a\x80") end, :invalid_response, 1}
        ] do
      error = assert_raise Error, call
      assert error.kind == kind and error.offset == offset
      assert is_binary(Exception.message(error))
    end

    assert_raise Error, fn -> Web.encode_http09_request(nil) end
    assert_raise Error, fn -> Web.parse_http09_request(nil) end
    assert_raise Error, fn -> Web.decode_http09_response(nil) end
    assert_raise Error, fn -> Web.parse_html_tags_1992(nil) end
  end

  test "all 131586 short complete frames agree with an independent wire oracle" do
    oracle = fn wire ->
      line =
        cond do
          String.ends_with?(wire, "\r\n") -> binary_part(wire, 0, byte_size(wire) - 2)
          String.ends_with?(wire, "\n") -> binary_part(wire, 0, byte_size(wire) - 1)
          true -> nil
        end

      case line do
        <<"GET ", address::binary>> when byte_size(address) > 0 ->
          if Enum.all?(:binary.bin_to_list(address), &(&1 in 0x21..0x7E)),
            do: {:ok, address},
            else: :error

        _ ->
          :error
      end
    end

    accepted =
      for length <- 0..2,
          word <- 0..((1 <<< (8 * length)) - 1),
          ending <- ["\n", "\r\n"],
          reduce: 0 do
        acc ->
          shifts = if length == 0, do: [], else: 0..(length - 1)
          payload = for shift <- shifts, into: <<>>, do: <<word >>> (shift * 8) &&& 255>>
          wire = "GET " <> payload <> ending

          actual =
            try do
              {:ok, Web.parse_http09_request(wire)}
            rescue
              error in Error -> {:error, error.kind}
            end

          case {oracle.(wire), actual} do
            {{:ok, expected}, {:ok, expected}} ->
              acc + 1

            {:error, {:error, :invalid_request}} ->
              acc

            {expected, observed} ->
              flunk(
                "frame oracle mismatch #{inspect({length, word, ending, expected, observed})}"
              )
          end
      end

    assert accepted == 17_954
  end

  test "response profile preserves ASCII and rejects every high octet at its byte offset" do
    for byte <- 0..255 do
      input = <<byte>>

      if byte <= 0x7F do
        assert Web.decode_http09_response(input) == input
      else
        try do
          Web.decode_http09_response(input)
          flunk("accepted response octet #{byte}")
        rescue
          error in Error -> assert error.kind == :invalid_response and error.offset == 0
        end
      end
    end
  end

  test "real VER05 generated byte-address cases agree with the independent oracle" do
    gen = Gens.bytes(0, 255)
    options = PbtOptions.new(num_tests: 900, max_shrink_steps: 100, ci: :off)

    verdict =
      Runner.check(0x484542, gen, options, fn address ->
        expected =
          byte_size(address) > 0 and Enum.all?(:binary.bin_to_list(address), &(&1 in 0x21..0x7E))

        observed =
          try do
            {:ok, Web.encode_http09_request(address)}
          rescue
            error in Error -> {:error, error.kind}
          end

        if expected,
          do: observed == {:ok, "GET " <> address <> "\r\n"},
          else: observed == {:error, :invalid_address}
      end)

    assert verdict.passed
    assert verdict.cases_run == 900
  end

  test "real VER06 mutation campaign exercises both parsers without crashes" do
    seeds = ["GET /\r\n", "GET /x\n", "GET \n", "<A HREF=/x>x</A>", "<UL><LI>x</UL>", "\xFF"]

    options =
      CodingAdventures.TestBootstrap.Fuzz.Options.new(
        max_iterations: 2_500,
        seed: 0x484542,
        ci: :off
      )

    report =
      Fuzz.run(seeds, options, fn bytes, handle ->
        Handle.edge(handle, Handle.edge_id("historical-web/input"))

        wire_result =
          try do
            {:ok, Web.parse_http09_request(bytes)}
          rescue
            error in Error -> {:error, error.kind}
          end

        expected =
          if String.ends_with?(bytes, "\r\n"),
            do: binary_part(bytes, 0, byte_size(bytes) - 2),
            else:
              if(String.ends_with?(bytes, "\n"),
                do: binary_part(bytes, 0, byte_size(bytes) - 1),
                else: nil
              )

        expected =
          case expected do
            <<"GET ", address::binary>> when byte_size(address) > 0 ->
              if(Enum.all?(:binary.bin_to_list(address), &(&1 in 0x21..0x7E)),
                do: {:ok, address},
                else: :error
              )

            _ ->
              :error
          end

        unless (expected == :error and match?({:error, :invalid_request}, wire_result)) or
                 (match?({:ok, _}, expected) and wire_result == expected),
               do: raise("request differential mismatch")

        try do
          doc = Web.parse_html_tags_1992(bytes)
          Handle.edge(handle, Handle.edge_id("historical-web/html-accepted"))
          if Web.node_count(doc) < 0, do: raise("negative node count")
        rescue
          error in Error -> if error.kind != :invalid_unicode, do: reraise(error, __STACKTRACE__)
        end

        :ok
      end)

    assert Report.clean?(report)
    assert report.iterations == 2_500
  end

  test "Unicode parser accepts every scalar and reports byte positions for malformed UTF-8" do
    scalar_stream =
      for cp <- 0..0x10FFFF, cp not in 0xD800..0xDFFF, into: <<>> do
        <<cp::utf8>>
      end

    assert Enum.count(0..0x10FFFF, &(&1 not in 0xD800..0xDFFF)) == 1_112_064

    for cp <- 0..0x10FFFF, cp not in 0xD800..0xDFFF do
      scalar = <<cp::utf8>>
      doc = Web.parse_html_tags_1992(scalar)
      assert Web.node_at(doc, Web.first_root(doc)).text == scalar
    end

    complete = Web.parse_html_tags_1992("<PLAINTEXT>" <> scalar_stream)

    text =
      Web.node_at(complete, Web.node_at(complete, Web.first_root(complete)).first_child_index).text

    assert text == String.replace(scalar_stream, "\r\n", "\n")

    malformed = [
      <<0x80>>,
      <<0xC0, 0x80>>,
      <<0xC1, 0xBF>>,
      <<0xE0, 0x80, 0x80>>,
      <<0xED, 0xA0, 0x80>>,
      <<0xF0, 0x80, 0x80, 0x80>>,
      <<0xF4, 0x90, 0x80, 0x80>>,
      <<0xF5, 0x80, 0x80, 0x80>>,
      <<0xE2, 0x82>>,
      <<0xF0, 0x90, 0x80>>,
      <<0xE2, ?A, 0xAC>>
    ]

    for bytes <- malformed do
      error = assert_raise Error, fn -> Web.parse_html_tags_1992("xy" <> bytes) end
      assert error.kind == :invalid_unicode and error.offset == 2
    end

    short_inputs = for(a <- 0..255, do: <<a>>) ++ for(a <- 0..255, b <- 0..255, do: <<a, b>>)
    assert length(short_inputs) == 65_792

    for input <- short_inputs do
      result =
        try do
          {:ok, Web.parse_html_tags_1992(input)}
        rescue
          error in Error -> {:error, error.offset}
        end

      case :unicode.characters_to_binary(input, :utf8, :utf8) do
        ^input -> assert match?({:ok, _}, result)
        {:error, valid, _} -> assert result == {:error, byte_size(valid)}
        {:incomplete, valid, _} -> assert result == {:error, byte_size(valid)}
      end
    end
  end

  test "arena links, detached snapshots, and a 12000-level tree are sound" do
    doc = Web.parse_html_tags_1992("<A HREF=/x>left<B>middle</B>right</A><P>tail")
    nodes = Web.nodes(doc)
    attrs = Web.attributes(doc)
    assert length(nodes) == Web.node_count(doc)
    assert length(attrs) == Web.attribute_count(doc)
    assert Web.root_count(doc) == 3

    owned_attributes =
      Enum.flat_map(nodes, fn node ->
        if node.attribute_count > 0,
          do:
            Enum.to_list(
              node.first_attribute_index..(node.first_attribute_index + node.attribute_count - 1)
            ),
          else: []
      end)

    for {node, i} <- Enum.with_index(nodes) do
      assert Web.node_at(doc, i) == node
      assert node.parent_index == -1 or node.parent_index in 0..(Web.node_count(doc) - 1)

      assert node.first_child_index == -1 or
               node.first_child_index in 0..(Web.node_count(doc) - 1)

      assert node.next_sibling_index == -1 or
               node.next_sibling_index in 0..(Web.node_count(doc) - 1)

      assert node.first_attribute_index + node.attribute_count <= Web.attribute_count(doc)

      if node.attribute_count > 0 do
        assert Enum.all?(
                 Enum.slice(attrs, node.first_attribute_index, node.attribute_count),
                 &is_map/1
               )
      end

      child_indices =
        Stream.iterate(node.first_child_index, fn child ->
          (Web.node_at(doc, child) || %{next_sibling_index: -1}).next_sibling_index
        end)
        |> Enum.take_while(&(&1 != -1))

      assert Enum.all?(child_indices, &(Web.node_at(doc, &1).parent_index == i))
    end

    assert Enum.sort(owned_attributes) == Enum.to_list(0..(Web.attribute_count(doc) - 1))
    assert Enum.all?(Enum.with_index(attrs), fn {attr, i} -> Web.attribute_at(doc, i) == attr end)
    assert Web.node_at(doc, -1) == nil and Web.node_at(doc, length(nodes)) == nil
    assert Web.attribute_at(doc, -1) == nil and Web.attribute_at(doc, length(attrs)) == nil
    [node | _] = nodes
    _mutated = Map.put(node, :tag, "mutated")
    assert Web.node_at(doc, 0).tag != "mutated"

    deep =
      Web.parse_html_tags_1992(
        String.duplicate("<ADDRESS>", 12_000) <> "x" <> String.duplicate("</ADDRESS>", 12_000)
      )

    assert Web.node_count(deep) == 12_001
    cursor = Web.first_root(deep)
    cursor = Enum.reduce(1..12_000, cursor, fn _, i -> Web.node_at(deep, i).first_child_index end)
    assert Web.node_at(deep, cursor).kind == :text
  end

  test "returned text and attributes do not retain the parsed input binary" do
    text = String.duplicate("ordinary text ", 8_000)
    source = "<A HREF=\"/" <> String.duplicate("x", 100_000) <> "\">" <> text <> "</A>"
    process_before = Map.new(Process.get())
    doc = Web.parse_html_tags_1992(source)
    process_after = Map.new(Process.get())
    assert process_before == process_after
    node = Web.node_at(doc, Web.first_root(doc))
    child = Web.node_at(doc, node.first_child_index)
    attr = Web.attribute_at(doc, node.first_attribute_index)
    assert :binary.referenced_byte_size(child.text) == byte_size(child.text)
    assert :binary.referenced_byte_size(attr.value) == byte_size(attr.value)
  end
end
