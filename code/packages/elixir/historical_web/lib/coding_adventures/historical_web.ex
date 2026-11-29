defmodule CodingAdventures.HistoricalWeb.Error do
  @moduledoc "A typed error in one of the historical Web profiles."
  defexception [:kind, :offset, :message]
end

defmodule CodingAdventures.HistoricalWeb.HtmlDocument do
  @moduledoc false
  @enforce_keys [:nodes, :attributes, :root_count, :first_root]
  defstruct [:nodes, :attributes, :root_count, :first_root]
end

defmodule CodingAdventures.HistoricalWeb do
  @moduledoc """
  Byte explicit HTTP/0.9 and HTML Tags 1992 profiles from HWEB00.

  HTTP inputs are byte binaries. HTML input must be strict UTF-8; syntax is
  scanned through ASCII delimiters and all exposed tree records are detached.
  """

  alias CodingAdventures.HistoricalWeb.{Error, HtmlDocument}

  @containers ~w(title address a h1 h2 h3 h4 h5 h6 ul menu dir li dl dt dd xmp listing)
  @empty ~w(p isindex)
  @lists ~w(ul menu dir)
  @terms ~w(dt dd)
  @headings ~w(h1 h2 h3 h4 h5 h6)
  @known @containers ++ @empty ++ ["plaintext"]
  @space [32, 9, 10, 13, 12]

  def encode_http09_request(address) when is_binary(address) do
    bytes = :binary.bin_to_list(address)

    cond do
      bytes == [] ->
        fail(:invalid_address, nil, "HTTP/0.9 address must not be empty")

      true ->
        case Enum.find_index(bytes, &(&1 < 0x21 or &1 > 0x7E)) do
          nil ->
            "GET " <> address <> "\r\n"

          offset ->
            fail(:invalid_address, offset, "HTTP/0.9 address must contain printable ASCII bytes")
        end
    end
  end

  def encode_http09_request(_),
    do: fail(:invalid_address, nil, "HTTP/0.9 address must be a binary")

  def parse_http09_request(wire) when is_binary(wire) do
    prefix = "GET "
    mismatch = first_mismatch(wire, prefix)

    cond do
      mismatch != nil ->
        fail(:invalid_request, mismatch, "Malformed HTTP/0.9 request")

      byte_size(wire) < 4 ->
        fail(:invalid_request, byte_size(wire), "Malformed HTTP/0.9 request")

      :binary.last(wire) != 10 ->
        fail(:invalid_request, byte_size(wire), "Malformed HTTP/0.9 request")

      true ->
        ending =
          if byte_size(wire) >= 2 and binary_part(wire, byte_size(wire) - 2, 2) == "\r\n",
            do: 2,
            else: 1

        length = byte_size(wire) - 4 - ending
        if length <= 0, do: fail(:invalid_request, 4, "HTTP/0.9 address must not be empty")
        address = binary_part(wire, 4, length)

        case find_byte(address, 0, fn b -> b < 0x21 or b > 0x7E end) do
          nil ->
            address

          offset ->
            fail(
              :invalid_request,
              offset + 4,
              "HTTP/0.9 address must contain printable ASCII bytes"
            )
        end
    end
  end

  def parse_http09_request(_), do: fail(:invalid_request, nil, "Malformed HTTP/0.9 request")

  def decode_http09_response(body) when is_binary(body) do
    case find_byte(body, 0, &(&1 > 0x7F)) do
      nil -> body
      offset -> fail(:invalid_response, offset, "HTTP/0.9 response must contain ASCII bytes")
    end
  end

  def decode_http09_response(_),
    do: fail(:invalid_response, nil, "HTTP/0.9 response must be a binary")

  def parse_html_tags_1992(source) when is_binary(source) do
    case :unicode.characters_to_binary(source, :utf8, :utf8) do
      ^source ->
        parse_html(:binary.copy(source))

      {:error, valid, _} ->
        fail(:invalid_unicode, byte_size(valid), "HTML input is not valid scalar UTF-8")

      {:incomplete, valid, _} ->
        fail(:invalid_unicode, byte_size(valid), "HTML input is not valid scalar UTF-8")
    end
  end

  def parse_html_tags_1992(_),
    do: fail(:invalid_unicode, nil, "HTML input must be a UTF-8 binary")

  def node_count(%HtmlDocument{nodes: ns}), do: tuple_size(ns)
  def attribute_count(%HtmlDocument{attributes: as}), do: tuple_size(as)
  def root_count(%HtmlDocument{root_count: n}), do: n
  def first_root(%HtmlDocument{first_root: i}), do: i

  def node_at(%HtmlDocument{nodes: ns}, i) when is_integer(i) and i >= 0 and i < tuple_size(ns),
    do: ns |> elem(i) |> Map.new()

  def node_at(_, _), do: nil

  def attribute_at(%HtmlDocument{attributes: as}, i)
      when is_integer(i) and i >= 0 and i < tuple_size(as),
      do: as |> elem(i) |> Map.new()

  def attribute_at(_, _), do: nil
  def nodes(%HtmlDocument{nodes: ns}), do: Tuple.to_list(ns) |> Enum.map(&Map.new/1)
  def attributes(%HtmlDocument{attributes: as}), do: Tuple.to_list(as) |> Enum.map(&Map.new/1)

  defp fail(kind, offset, message), do: raise(Error, kind: kind, offset: offset, message: message)

  defp first_mismatch(wire, prefix), do: mismatch_at(wire, prefix, 0)
  defp mismatch_at(<<>>, _prefix, _offset), do: nil
  defp mismatch_at(_wire, <<>>, _offset), do: nil

  defp mismatch_at(<<a, aw::binary>>, <<b, bw::binary>>, offset) do
    if a == b, do: mismatch_at(aw, bw, offset + 1), else: offset
  end

  defp find_byte(<<>>, _offset, _predicate), do: nil

  defp find_byte(<<byte, rest::binary>>, offset, predicate) do
    if predicate.(byte), do: offset, else: find_byte(rest, offset + 1, predicate)
  end

  # Parsing uses a process-local state keyed by a fresh reference. The state is
  # private to this call; no caller can mutate or retain its arenas.
  defp parse_html(source) do
    source = String.replace(source, "\r\n", "\n")
    key = {__MODULE__, make_ref()}

    Process.put(key, %{
      nodes: :array.new(),
      node_count: 0,
      attrs: :array.new(),
      attr_count: 0,
      stack: [],
      stack_depth: 0,
      roots: [],
      root_count: 0,
      first_root: -1,
      last_root: -1,
      last_child: %{},
      pending: [],
      pending_parent: nil,
      positions: %{}
    })

    try do
      scan(source, 0, key)
      flush(key)
      s = Process.get(key)

      %HtmlDocument{
        nodes: s.nodes |> :array.to_list() |> List.to_tuple(),
        attributes: s.attrs |> :array.to_list() |> List.to_tuple(),
        root_count: s.root_count,
        first_root: s.first_root
      }
    after
      Process.delete(key)
    end
  end

  defp scan(src, pos, _key) when pos >= byte_size(src), do: :ok

  defp scan(src, pos, key) do
    rest = binary_part(src, pos, byte_size(src) - pos)

    case :binary.match(rest, "<") do
      :nomatch ->
        add_text(decode_entities(copy(rest)), key)

      {rel, 1} ->
        start = pos + rel

        if start > pos,
          do: add_text(decode_entities(copy(binary_part(src, pos, start - pos))), key)

        tail = binary_part(src, start, byte_size(src) - start)

        cond do
          String.starts_with?(tail, "<!--") ->
            case :binary.match(tail, "-->") do
              :nomatch -> :ok
              {i, 3} -> scan(src, start + i + 3, key)
            end

          true ->
            case parse_tag(tail) do
              nil ->
                add_text("<", key)
                scan(src, start + 1, key)

              {closing, name, attrs, consumed} ->
                handle_tag(src, start, name, closing, attrs, consumed, key)
            end
        end
    end
  end

  defp parse_tag(<<"</", rest::binary>>) do
    parse_tag_body(rest, true, 2)
  end

  defp parse_tag(<<"<", rest::binary>>) do
    parse_tag_body(rest, false, 1)
  end

  defp parse_tag_body(rest, closing, prefix_size) do
    with {name, n} <- read_name(rest),
         true <- name != "",
         {:ok, attrs, consumed} <- tag_tail(rest, n) do
      {closing, ascii_down(name), attrs, consumed + prefix_size}
    else
      _ -> nil
    end
  end

  defp tag_tail(rest, n) do
    if n < byte_size(rest) and :binary.at(rest, n) == ?> do
      {:ok, "", n + 1}
    else
      if n < byte_size(rest) and :binary.at(rest, n) in @space do
        case tag_tail_scan(rest, n, nil) do
          {:ok, at} -> {:ok, binary_part(rest, n, at - n), at + 1}
          :error -> :error
        end
      else
        :error
      end
    end
  end

  defp tag_tail_scan(rest, i, _quote) when i >= byte_size(rest), do: :error

  defp tag_tail_scan(rest, i, quote) do
    c = :binary.at(rest, i)

    cond do
      quote != nil and c == ?< -> :error
      quote != nil and c == quote -> tag_tail_scan(rest, i + 1, nil)
      quote != nil -> tag_tail_scan(rest, i + 1, quote)
      c == ?> -> {:ok, i}
      c == ?< -> :error
      c in [?', ?"] -> tag_tail_scan(rest, i + 1, c)
      true -> tag_tail_scan(rest, i + 1, nil)
    end
  end

  defp read_name(<<c, _::binary>> = rest) when c in ?A..?Z or c in ?a..?z do
    n = read_name_length(rest, 1)
    {binary_part(rest, 0, n), n}
  end

  defp read_name(_), do: {"", 0}

  defp read_name_length(rest, n) when n >= byte_size(rest), do: n

  defp read_name_length(rest, n) do
    c = :binary.at(rest, n)

    if c in ?A..?Z or c in ?a..?z or c in ?0..?9 or c == ?-,
      do: read_name_length(rest, n + 1),
      else: n
  end

  defp handle_tag(src, start, name, closing, raw_attrs, consumed, key) do
    s = Process.get(key)
    next = start + consumed

    if not (closing and name in @empty) and name in @known do
      slot =
        cond do
          closing -> latest(name, s)
          name == "li" -> latest_scoped(["li"], @lists, s)
          name in @terms -> latest_scoped(@terms, ["dl"], s)
          name in @headings -> latest_any(@headings, s)
          true -> nil
        end

      if not closing or slot != nil, do: flush(key)
      if slot != nil, do: close_at(slot, key)
      s = Process.get(key)

      if not closing do
        attrs = if name == "a", do: parse_attrs(raw_attrs), else: []
        attr_start = if attrs == [], do: -1, else: s.attr_count

        idx =
          add_node(
            %{
              kind: :element,
              parent_index: -1,
              first_child_index: -1,
              next_sibling_index: -1,
              tag: name,
              text: nil,
              first_attribute_index: attr_start,
              attribute_count: length(attrs)
            },
            key
          )

        s = Process.get(key)

        s =
          Enum.reduce(attrs, s, fn a, st ->
            %{st | attrs: :array.set(st.attr_count, a, st.attrs), attr_count: st.attr_count + 1}
          end)

        Process.put(key, s)

        s =
          if name in @empty do
            s
          else
            depth = s.stack_depth
            stack = [%{tag: name, node: idx} | s.stack]
            positions = Map.update(s.positions, name, [depth], &[depth | &1])
            %{s | stack: stack, stack_depth: depth + 1, positions: positions}
          end

        Process.put(key, s)

        cond do
          name == "plaintext" ->
            add_text(copy(binary_part(src, next, byte_size(src) - next)), key)
            flush(key)

          name in ["xmp", "listing"] ->
            needle = "</" <> name <> ">"

            case find_case_insensitive(src, needle, next) do
              nil ->
                add_text(copy(binary_part(src, next, byte_size(src) - next)), key)
                flush(key)

              {at, after_at} ->
                add_text(copy(binary_part(src, next, at - next)), key)
                flush(key)
                close_at(Process.get(key).stack_depth - 1, key)
                scan(src, after_at, key)
            end

          true ->
            scan(src, next, key)
        end
      else
        scan(src, next, key)
      end
    else
      scan(src, next, key)
    end
  end

  defp parent(s) do
    case s.stack do
      [] -> -1
      [e | _] -> e.node
    end
  end

  defp add_node(node, key) do
    s = Process.get(key)
    idx = s.node_count
    p = parent(s)
    node = Map.put(node, :parent_index, p)
    nodes = :array.set(idx, node, s.nodes)
    s = %{s | nodes: nodes, node_count: idx + 1}

    if p < 0 do
      if s.root_count == 0 do
        s = %{s | first_root: idx, last_root: idx, root_count: 1}
        Process.put(key, s)
      else
        previous = :array.get(s.last_root, s.nodes)
        nodes = :array.set(s.last_root, %{previous | next_sibling_index: idx}, s.nodes)
        Process.put(key, %{s | nodes: nodes, last_root: idx, root_count: s.root_count + 1})
      end
    else
      pn = :array.get(p, s.nodes)

      if pn.first_child_index == -1 do
        nodes = :array.set(p, %{pn | first_child_index: idx}, s.nodes)
        Process.put(key, %{s | nodes: nodes, last_child: Map.put(s.last_child, p, idx)})
      else
        prev = Map.fetch!(s.last_child, p)
        old = :array.get(prev, s.nodes)
        nodes = :array.set(prev, %{old | next_sibling_index: idx}, s.nodes)
        Process.put(key, %{s | nodes: nodes, last_child: Map.put(s.last_child, p, idx)})
      end
    end

    idx
  end

  defp add_text("", _), do: :ok

  defp add_text(text, key) do
    s = Process.get(key)
    p = parent(s)
    if s.pending != [] and s.pending_parent != p, do: flush(key)
    s = Process.get(key)
    Process.put(key, %{s | pending: [text | s.pending], pending_parent: p})
  end

  defp flush(key) do
    s = Process.get(key)

    case s.pending do
      [] ->
        :ok

      parts ->
        text = :binary.copy(IO.iodata_to_binary(Enum.reverse(parts)))

        add_node(
          %{
            kind: :text,
            parent_index: s.pending_parent,
            first_child_index: -1,
            next_sibling_index: -1,
            tag: nil,
            text: text,
            first_attribute_index: -1,
            attribute_count: 0
          },
          key
        )

        now = Process.get(key)
        Process.put(key, %{now | pending: [], pending_parent: nil})
    end
  end

  defp latest(name, s), do: List.first(Map.get(s.positions, name, []))

  defp latest_any(names, s),
    do: names |> Enum.map(&latest(&1, s)) |> Enum.reject(&is_nil/1) |> Enum.max(fn -> nil end)

  defp latest_scoped(names, bounds, s) do
    m = latest_any(names, s)
    b = latest_any(bounds, s)
    if m != nil and (b == nil or m > b), do: m
  end

  defp close_at(slot, key) do
    s = Process.get(key)
    pop_count = s.stack_depth - slot
    {removed, kept} = Enum.split(s.stack, pop_count)

    positions =
      Enum.reduce(removed, s.positions, fn e, acc ->
        [_ | remain] = Map.get(acc, e.tag, [])
        if remain == [], do: Map.delete(acc, e.tag), else: Map.put(acc, e.tag, remain)
      end)

    Process.put(key, %{s | stack: kept, stack_depth: slot, positions: positions})
  end

  defp parse_attrs(raw) do
    attr_scan(raw, 0, [], MapSet.new())
  end

  defp attr_scan(raw, pos, acc, _seen) when pos >= byte_size(raw), do: Enum.reverse(acc)

  defp attr_scan(raw, pos, acc, seen) do
    pos = skip_space(raw, pos)

    if pos >= byte_size(raw) or not name_start?(:binary.at(raw, pos)) do
      Enum.reverse(acc)
    else
      {name, after_name} = read_attr_name(raw, pos)
      p = skip_space(raw, after_name)

      {value, next} =
        if p < byte_size(raw) and :binary.at(raw, p) == ?= do
          attr_value(raw, skip_space(raw, p + 1))
        else
          {nil, after_name}
        end

      name = ascii_down(name)
      recognized = name in ["href", "name", "type"]

      acc =
        if recognized and not MapSet.member?(seen, name) do
          [
            %{name: name, value: if(is_nil(value), do: nil, else: decode_entities(copy(value)))}
            | acc
          ]
        else
          acc
        end

      seen = if recognized, do: MapSet.put(seen, name), else: seen
      if next <= pos, do: Enum.reverse(acc), else: attr_scan(raw, next, acc, seen)
    end
  end

  defp attr_value(raw, pos) when pos >= byte_size(raw), do: {nil, pos}

  defp attr_value(raw, pos) do
    c = :binary.at(raw, pos)

    if c in [?', ?"] do
      attr_quoted(raw, pos + 1, c)
    else
      stop =
        Enum.find(pos..(byte_size(raw) - 1), byte_size(raw), fn i ->
          i < byte_size(raw) and
            (:binary.at(raw, i) in @space or :binary.at(raw, i) in [?', ?", ?=, ?<, ?>])
        end)

      if stop == pos, do: {nil, pos}, else: {binary_part(raw, pos, stop - pos), stop}
    end
  end

  defp attr_quoted(raw, pos, quote) do
    if pos >= byte_size(raw) do
      {nil, pos}
    else
      byte = :binary.at(raw, pos)

      cond do
        byte == quote ->
          {binary_part(raw, pos, 0), pos + 1}

        byte == ?< ->
          {nil, pos}

        true ->
          case :binary.match(raw, <<quote>>, scope: {pos, byte_size(raw) - pos}) do
            :nomatch ->
              {nil, pos}

            {at, 1} ->
              case :binary.match(raw, "<", scope: {pos, at - pos}) do
                :nomatch -> {binary_part(raw, pos, at - pos), at + 1}
                {less, 1} -> {nil, less}
              end
          end
      end
    end
  end

  defp read_attr_name(raw, pos) do
    stop =
      Enum.find(pos..(byte_size(raw) - 1), byte_size(raw), fn i ->
        i < byte_size(raw) and
          (:binary.at(raw, i) in @space or :binary.at(raw, i) in [44, ?=, ?>])
      end)

    {binary_part(raw, pos, stop - pos), stop}
  end

  defp name_start?(c), do: c in ?A..?Z or c in ?a..?z
  defp skip_space(raw, pos) when pos >= byte_size(raw), do: pos

  defp skip_space(raw, pos),
    do: if(:binary.at(raw, pos) in @space, do: skip_space(raw, pos + 1), else: pos)

  defp ascii_down(s), do: for(<<c <- s>>, into: "", do: <<if(c in ?A..?Z, do: c + 32, else: c)>>)
  defp copy(s), do: :binary.copy(s)

  defp decode_entities(s),
    do:
      s
      |> String.replace("&lt;", "<")
      |> String.replace("&gt;", ">")
      |> String.replace("&amp;", "&")

  defp find_case_insensitive(src, needle, from) do
    segment = binary_part(src, from, byte_size(src) - from)
    name = binary_part(needle, 2, byte_size(needle) - 3)
    regex = Regex.compile!("</" <> Regex.escape(name) <> ">", "i")

    case Regex.run(regex, segment, return: :index) do
      [{i, n}] -> {from + i, from + i + n}
      _ -> nil
    end
  end
end
