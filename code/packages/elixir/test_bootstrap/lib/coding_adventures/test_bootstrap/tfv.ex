defmodule CodingAdventures.TestBootstrap.Tfv do
  @moduledoc """
  Strict parser, typed AST, canonical encoder, IEEE-754 bit operations, and
  TF01 deep equality for TFV v1 (TF01 §2, §3.1, §8.1).

  TFV v1 is a line-oriented transport so any language can parse conformance
  corpora with zero third-party JSON dependencies:

      tfv 1
      # comment
      <id> R<n> K<field> <value> K<field> <value> ...

  Values use prefix notation:

      N                     null                   (:null)
      T  F                  true, false            ({:bool, boolean()})
      I<int>                decimal integer        ({:int, integer()}), <= 1000 digits
      D<16 hex>             IEEE-754 f64 bits      ({:f64, 0..2^64-1}), exact bit pattern
      X<hex>  S<hex>        bytes / UTF-8 text     ({:bytes, binary()} / {:text, String.t()})
      L<n> v1 ... vn        ordered list           ({:list, [value()]})
      M<n> k1 v1 ... kn vn  distinct-key map       ({:map, [{value(), value()}]})

  Because Erlang/BEAM `float` terms can only represent finite IEEE-754 doubles
  (NaNs and infinities do not match `<<f::float-big-64>>`), `{:f64, bits}`
  stores the raw unsigned 64-bit IEEE-754 pattern directly. Native finite
  floats convert through `<<x::float-big-64>>` / `<<bits::unsigned-big-64>>`,
  preserving `-0.0` (`0x8000000000000000`) distinct from `+0.0`.
  """
  import Bitwise
  alias CodingAdventures.TestBootstrap.CorpusJson.Canon

  @header "tfv 1"
  @max_depth 64
  @max_int_digits 1000
  @max_input 1 <<< 20
  @mask64 0xFFFF_FFFF_FFFF_FFFF
  @nan_canon 0x7FF8_0000_0000_0000
  @f64_exp_mask 0x7FF0_0000_0000_0000
  @f64_mantissa_mask 0x000F_FFFF_FFFF_FFFF

  @type value ::
          :null
          | {:bool, boolean()}
          | {:int, integer()}
          | {:f64, non_neg_integer()}
          | {:bytes, binary()}
          | {:text, String.t()}
          | {:list, [value()]}
          | {:map, [{value(), value()}]}

  defmodule Record do
    @moduledoc "One parsed TFV v1 record with ordered `{field_name, value}` pairs."
    @enforce_keys [:id]
    defstruct [:id, fields: []]

    @type t :: %__MODULE__{
            id: String.t(),
            fields: [{String.t(), CodingAdventures.TestBootstrap.Tfv.value()}]
          }
  end

  defmodule InvalidTfvError do
    @moduledoc "Raised when a TFV v1 document or value violates TF01 §2 / §8.1."
    defexception [:message, :line]
  end

  defp fail(message, line \\ nil),
    do: raise(InvalidTfvError, message: "invalid TFV: " <> message, line: line)

  @doc "Returns `true` if `text` is a valid TFV v1 document within the 1 MiB guard."
  @spec valid?(term()) :: boolean()
  def valid?(text) do
    validate(text)
    true
  rescue
    InvalidTfvError -> false
  end

  defp q(text) do
    shown = if String.length(text) > 64, do: String.slice(text, 0, 64) <> "...", else: text
    "\"" <> Canon.escape(shown, quote: true) <> "\""
  end

  @doc "Returns `:ok` for a well-formed document within 1 MiB, raises `InvalidTfvError` otherwise."
  @spec validate(term()) :: :ok
  def validate(text) when is_binary(text) do
    if byte_size(text) > @max_input,
      do: fail("input of #{byte_size(text)} bytes exceeds #{@max_input}")

    _ = parse_file(text)
    :ok
  end

  def validate(_), do: fail("input must be a binary")

  @doc """
  Parses a TFV v1 document into an ordered list of `%Tfv.Record{}` structs.
  Raises `Tfv.InvalidTfvError` on any violation of TF01 §2 and §8.1.
  """
  @spec parse_file(term()) :: [Record.t()]
  def parse_file(text) when is_binary(text) do
    unless String.valid?(text), do: fail("document is not valid UTF-8")

    lines = String.split(text, "\n")
    # One trailing newline is standard; remove only that single empty tail.
    lines = if List.last(lines) == "", do: Enum.drop(lines, -1), else: lines

    if lines == [] or hd(lines) != @header,
      do: fail("the first line must be exactly #{q(@header)}", 1)

    {records, _seen} =
      lines
      |> Enum.with_index(1)
      |> Enum.drop(1)
      |> Enum.reduce({[], %{}}, fn {line, n}, {acc, seen} ->
        if line == "" or String.starts_with?(line, "#") do
          {acc, seen}
        else
          record =
            try do
              parse_record(line)
            rescue
              e in InvalidTfvError ->
                fail("line #{n}: " <> String.replace_prefix(e.message, "invalid TFV: ", ""), n)
            end

          if Map.has_key?(seen, record.id),
            do: fail("line #{n}: duplicate record id #{q(record.id)}", n)

          {[record | acc], Map.put(seen, record.id, true)}
        end
      end)

    Enum.reverse(records)
  end

  def parse_file(_), do: fail("input must be a binary")

  # -- IEEE-754 f64 bit operations -------------------------------------------------------

  @doc """
  Extracts the big-endian IEEE-754 float64 bit pattern from a BEAM float.
  Keeps `-0.0` (`0x8000000000000000`) distinct from `+0.0` (`0x0000000000000000`).
  """
  @spec float_to_f64_bits(float()) :: non_neg_integer()
  def float_to_f64_bits(value) when is_float(value) do
    <<bits::unsigned-big-64>> = <<value::float-big-64>>
    bits
  end

  @doc """
  Decodes an unsigned 64-bit IEEE-754 pattern to `{:ok, float}` when finite, or
  `{:error, :non_finite}` for infinities and NaNs (which BEAM floats cannot hold).
  """
  @spec f64_bits_to_float(non_neg_integer()) :: {:ok, float()} | {:error, :non_finite}
  def f64_bits_to_float(bits) when is_integer(bits) and bits >= 0 and bits <= @mask64 do
    case <<bits::unsigned-big-64>> do
      <<f::float-big-64>> -> {:ok, f}
      _ -> {:error, :non_finite}
    end
  end

  @doc """
  Canonicalizes any IEEE-754 NaN bit pattern to `0x7FF8000000000000`, leaving
  `-0.0`, `+0.0`, infinities, and all finite doubles unchanged.
  """
  @spec canonical_f64_bits(integer()) :: non_neg_integer()
  def canonical_f64_bits(bits) when is_integer(bits) do
    masked = band(bits, @mask64)

    if band(masked, @f64_exp_mask) == @f64_exp_mask and band(masked, @f64_mantissa_mask) != 0 do
      @nan_canon
    else
      masked
    end
  end

  # -- Deep equality (TF01 §3.1) ---------------------------------------------------------

  @doc """
  TF01 §3.1 kind-sensitive deep equality on TFV AST values:
  - Different tags never compare equal (`{:int, 1}` != `{:f64, ...}`, `{:bytes, ...}` != `{:text, ...}`).
  - `:f64` compares `canonical_f64_bits/1` (all NaNs equal; `-0.0` != `+0.0`).
  - `:list` requires identical length and pairwise equality.
  - `:map` requires identical size and a bijective match regardless of entry order.
  """
  @spec values_equal?(value(), value()) :: boolean()
  def values_equal?(:null, :null), do: true
  def values_equal?({:bool, a}, {:bool, b}), do: a === b
  def values_equal?({:int, a}, {:int, b}), do: a === b
  def values_equal?({:f64, a}, {:f64, b}), do: canonical_f64_bits(a) == canonical_f64_bits(b)
  def values_equal?({:bytes, a}, {:bytes, b}), do: a === b
  def values_equal?({:text, a}, {:text, b}), do: a === b

  def values_equal?({:list, a}, {:list, b}) do
    length(a) == length(b) and
      Enum.all?(Enum.zip(a, b), fn {x, y} -> values_equal?(x, y) end)
  end

  def values_equal?({:map, a}, {:map, b}) do
    length(a) == length(b) and
      Enum.all?(a, fn {k, v} ->
        case Enum.filter(b, fn {bk, _bv} -> values_equal?(k, bk) end) do
          [{_bk, bv}] -> values_equal?(v, bv)
          _ -> false
        end
      end)
  end

  def values_equal?(_, _), do: false

  # Canonical Erlang term key equivalent to `values_equal?/2` for O(n log n) duplicate-key detection.
  defp canonical_key(:null), do: :null
  defp canonical_key({:bool, b}), do: {:bool, b}
  defp canonical_key({:int, n}), do: {:int, n}
  defp canonical_key({:f64, bits}), do: {:f64, canonical_f64_bits(bits)}
  defp canonical_key({:bytes, b}), do: {:bytes, b}
  defp canonical_key({:text, s}), do: {:text, s}
  defp canonical_key({:list, items}), do: {:list, Enum.map(items, &canonical_key/1)}

  defp canonical_key({:map, entries}) do
    {:map,
     entries
     |> Enum.map(fn {k, v} -> {canonical_key(k), canonical_key(v)} end)
     |> Enum.sort()}
  end

  # -- Canonical encoder -----------------------------------------------------------------

  @doc "Encodes one TFV AST value into canonical TFV token text."
  @spec encode_value(value()) :: String.t()
  def encode_value(value), do: value |> encode_tokens([]) |> Enum.reverse() |> Enum.join(" ")

  @doc "Encodes one `%Tfv.Record{}` into a canonical TFV record line."
  @spec encode_record(Record.t()) :: String.t()
  def encode_record(%Record{id: id, fields: fields}) do
    unless valid_id?(id), do: fail("bad record id #{q(inspect(id))}")
    names = Enum.map(fields, fn {name, _} -> name end)

    if length(Enum.uniq(names)) != length(names) or not Enum.all?(names, &valid_field_name?/1) do
      fail("bad or duplicate field names in record #{q(id)}")
    end

    tokens =
      Enum.reduce(fields, ["R#{length(fields)}", id], fn {name, value}, acc ->
        encode_tokens(value, ["K" <> name | acc])
      end)

    tokens |> Enum.reverse() |> Enum.join(" ")
  end

  @doc "Encodes a list of `%Tfv.Record{}` structs into a complete TFV v1 document."
  @spec encode_file([Record.t()]) :: String.t()
  def encode_file(records) when is_list(records) do
    ids = Enum.map(records, & &1.id)
    if length(Enum.uniq(ids)) != length(ids), do: fail("duplicate record id")

    lines = [@header | Enum.map(records, &encode_record/1)]
    Enum.join(lines, "\n") <> "\n"
  end

  defp encode_tokens(:null, acc), do: ["N" | acc]
  defp encode_tokens({:bool, true}, acc), do: ["T" | acc]
  defp encode_tokens({:bool, false}, acc), do: ["F" | acc]

  defp encode_tokens({:int, n}, acc) when is_integer(n) do
    check_int_digits!(n)
    ["I" <> Integer.to_string(n) | acc]
  end

  defp encode_tokens({:f64, bits}, acc) when is_integer(bits) and bits >= 0 and bits <= @mask64 do
    hex = bits |> Integer.to_string(16) |> String.downcase() |> String.pad_leading(16, "0")
    ["D" <> hex | acc]
  end

  defp encode_tokens({:bytes, bin}, acc) when is_binary(bin),
    do: ["X" <> Base.encode16(bin, case: :lower) | acc]

  defp encode_tokens({:text, str}, acc) when is_binary(str) do
    unless String.valid?(str), do: fail("text is not strict UTF-8")
    ["S" <> Base.encode16(str, case: :lower) | acc]
  end

  defp encode_tokens({:list, items}, acc) when is_list(items) do
    acc = ["L#{length(items)}" | acc]
    Enum.reduce(items, acc, &encode_tokens/2)
  end

  defp encode_tokens({:map, entries}, acc) when is_list(entries) do
    acc = ["M#{length(entries)}" | acc]

    Enum.reduce(entries, acc, fn {k, v}, a ->
      a = encode_tokens(k, a)
      encode_tokens(v, a)
    end)
  end

  defp encode_tokens(other, _acc), do: fail("invalid TFV AST value: #{inspect(other)}")

  # -- Elixir term -> TFV AST ------------------------------------------------------------

  @doc """
  Converts an Elixir term (or existing TFV AST value) into a `Tfv.value()`.
  Maps `nil` -> `:null`, booleans -> `{:bool, b}`, integers -> `{:int, n}`,
  floats -> `{:f64, float_to_f64_bits(x)}`, strings -> `{:text, s}`,
  lists -> `{:list, ...}`, plain maps -> `{:map, ...}`, and preserves explicit
  `{:bytes, bin}` / `{:f64, bits}` / `{:text, str}` tagged values.
  """
  @spec to_value(term(), non_neg_integer()) :: value()
  def to_value(term, depth \\ 0)
  def to_value(nil, _depth), do: :null
  def to_value(:null, _depth), do: :null
  def to_value({:null}, _depth), do: :null
  def to_value(b, _depth) when is_boolean(b), do: {:bool, b}
  def to_value({:bool, b}, _depth) when is_boolean(b), do: {:bool, b}
  def to_value(a, _depth) when is_atom(a), do: {:text, Atom.to_string(a)}

  def to_value(n, _depth) when is_integer(n) do
    check_int_digits!(n)
    {:int, n}
  end

  def to_value({:int, n}, _depth) when is_integer(n) do
    check_int_digits!(n)
    {:int, n}
  end

  def to_value(x, _depth) when is_float(x), do: {:f64, float_to_f64_bits(x)}

  def to_value({:f64, bits}, _depth) when is_integer(bits) and bits >= 0 and bits <= @mask64,
    do: {:f64, bits}

  def to_value({:bytes, bin}, _depth) when is_binary(bin), do: {:bytes, bin}

  def to_value({:text, str}, _depth) when is_binary(str) do
    unless String.valid?(str), do: raise(ArgumentError, "text is not valid UTF-8")
    {:text, str}
  end

  def to_value(str, _depth) when is_binary(str) do
    unless String.valid?(str), do: raise(ArgumentError, "text is not valid UTF-8")
    {:text, str}
  end

  def to_value({:list, items}, depth) when is_list(items), do: to_value_list(items, depth)
  def to_value(items, depth) when is_list(items), do: to_value_list(items, depth)

  def to_value({:map, entries}, depth) when is_list(entries) do
    if depth + 1 > @max_depth, do: raise(ArgumentError, "nesting deeper than #{@max_depth}")

    {pairs, _seen} =
      Enum.reduce(entries, {[], MapSet.new()}, fn {k, v}, {acc, seen} ->
        kv = to_value(k, depth + 1)
        vv = to_value(v, depth + 1)
        ck = canonical_key(kv)
        if MapSet.member?(seen, ck), do: raise(ArgumentError, "duplicate map key")
        {[{kv, vv} | acc], MapSet.put(seen, ck)}
      end)

    {:map, Enum.reverse(pairs)}
  end

  def to_value(map, depth) when is_map(map) and not is_struct(map) do
    if depth + 1 > @max_depth, do: raise(ArgumentError, "nesting deeper than #{@max_depth}")

    {pairs, _seen} =
      Enum.reduce(map, {[], MapSet.new()}, fn {k, v}, {acc, seen} ->
        kv = to_value(k, depth + 1)
        vv = to_value(v, depth + 1)
        ck = canonical_key(kv)
        if MapSet.member?(seen, ck), do: raise(ArgumentError, "duplicate map key")
        {[{kv, vv} | acc], MapSet.put(seen, ck)}
      end)

    {:map, Enum.reverse(pairs)}
  end

  def to_value(other, _depth),
    do: raise(ArgumentError, "cannot convert #{inspect(other)} to TFV value")

  defp to_value_list(items, depth) do
    if depth + 1 > @max_depth, do: raise(ArgumentError, "nesting deeper than #{@max_depth}")
    {:list, Enum.map(items, &to_value(&1, depth + 1))}
  end

  defp check_int_digits!(n) do
    digits = n |> abs() |> Integer.to_string() |> byte_size()

    if digits > @max_int_digits do
      fail("integer of #{digits} digits exceeds #{@max_int_digits}")
    end
  end

  # -- Strict parser internals -----------------------------------------------------------

  defp valid_id?(id) when is_binary(id), do: Regex.match?(~r{\A[A-Za-z0-9._/-]+\z}, id)
  defp valid_id?(_), do: false

  defp valid_field_name?(name) when is_binary(name), do: Regex.match?(~r/\A[a-z][a-z0-9_]*\z/, name)
  defp valid_field_name?(_), do: false

  defp lower_hex?(text), do: rem(byte_size(text), 2) == 0 and Regex.match?(~r/\A[0-9a-f]*\z/, text)

  defp canonical_nat(text) do
    cond do
      text == "" -> fail("empty count")
      not Regex.match?(~r/\A[0-9]+\z/, text) -> fail("non-digit in count #{q(text)}")
      byte_size(text) > 1 and String.starts_with?(text, "0") -> fail("leading zero in count #{q(text)}")
      byte_size(text) > 9 -> fail("count #{q(text)} too large")
      true -> String.to_integer(text)
    end
  end

  defp parse_int!(body) do
    {neg, digits} =
      case body do
        "-" <> d -> {true, d}
        d -> {false, d}
      end

    cond do
      digits == "" -> fail("empty integer")
      not Regex.match?(~r/\A[0-9]+\z/, digits) -> fail("non-digit in integer #{q(body)}")
      String.starts_with?(digits, "0") and (byte_size(digits) > 1 or neg) -> fail("non-canonical integer #{q(body)}")
      byte_size(digits) > @max_int_digits -> fail("integer of #{byte_size(digits)} digits exceeds #{@max_int_digits}")
      true -> String.to_integer(body)
    end
  end

  defp parse_record(line) do
    if String.contains?(line, "\r"), do: fail("carriage return in a record line")

    tokens = String.split(line, " ")
    if Enum.any?(tokens, &(&1 == "")), do: fail("leading, trailing or doubled space")
    if length(tokens) < 2, do: fail("a record needs an id and R<n>")

    [id, rcount | rest] = tokens
    unless valid_id?(id), do: fail("bad record id #{q(id)}")
    unless String.starts_with?(rcount, "R"), do: fail("expected R<n>, got #{q(rcount)}")

    count = canonical_nat(binary_part(rcount, 1, byte_size(rcount) - 1))

    {fields_rev, rest, _seen} =
      Enum.reduce(1..count//1, {[], rest, %{}}, fn _, {acc, toks, seen} ->
        {key_tok, toks} = next_token(toks)
        field_name = binary_part(key_tok, 1, byte_size(key_tok) - 1)

        unless String.starts_with?(key_tok, "K") and valid_field_name?(field_name),
          do: fail("bad field key #{q(key_tok)}")

        if Map.has_key?(seen, key_tok), do: fail("duplicate field #{q(field_name)}")
        {val, toks} = read_value(toks, 0)
        {[{field_name, val} | acc], toks, Map.put(seen, key_tok, true)}
      end)

    if rest != [], do: fail("trailing tokens after the last field")
    %Record{id: id, fields: Enum.reverse(fields_rev)}
  end

  defp next_token([]), do: fail("record ends early")
  defp next_token([t | rest]), do: {t, rest}

  defp read_value(tokens, depth) do
    {tok, rest} = next_token(tokens)
    <<tag, body::binary>> = tok

    case tag do
      ?N ->
        if body != "", do: fail("unexpected body in #{q(tok)}")
        {:null, rest}

      ?T ->
        if body != "", do: fail("unexpected body in #{q(tok)}")
        {{:bool, true}, rest}

      ?F ->
        if body != "", do: fail("unexpected body in #{q(tok)}")
        {{:bool, false}, rest}

      ?I ->
        {{:int, parse_int!(body)}, rest}

      ?D ->
        unless byte_size(body) == 16 and lower_hex?(body),
          do: fail("float needs exactly 16 lowercase hex digits: #{q(tok)}")

        {{:f64, String.to_integer(body, 16)}, rest}

      ?X ->
        unless lower_hex?(body), do: fail("bytes need even-length lowercase hex: #{q(tok)}")
        {{:bytes, Base.decode16!(body, case: :lower)}, rest}

      ?S ->
        unless lower_hex?(body), do: fail("text needs even-length lowercase hex: #{q(tok)}")
        decoded = Base.decode16!(body, case: :lower)
        unless String.valid?(decoded), do: fail("text is not strict UTF-8: #{q(tok)}")
        {{:text, decoded}, rest}

      t when t in [?L, ?M] ->
        parse_container(t, body, depth, rest)

      _ ->
        fail("unknown tag in #{q(tok)}")
    end
  end

  defp parse_container(tag, body, depth, rest) do
    if depth + 1 > @max_depth, do: fail("nesting deeper than #{@max_depth}")
    count = canonical_nat(body)

    if tag == ?L do
      # Never reserve memory from an untrusted count; walk `count` tokens incrementally.
      {items, rest} =
        Enum.reduce(1..count//1, {[], rest}, fn _, {acc, toks} ->
          {val, toks} = read_value(toks, depth + 1)
          {[val | acc], toks}
        end)

      {{:list, Enum.reverse(items)}, rest}
    else
      {entries, _keys, rest} =
        Enum.reduce(1..count//1, {[], MapSet.new(), rest}, fn _, {acc, keys, toks} ->
          {k, toks} = read_value(toks, depth + 1)
          {v, toks} = read_value(toks, depth + 1)
          ck = canonical_key(k)
          if MapSet.member?(keys, ck), do: fail("duplicate map key")
          {[{k, v} | acc], MapSet.put(keys, ck), toks}
        end)

      {{:map, Enum.reverse(entries)}, rest}
    end
  end
end
