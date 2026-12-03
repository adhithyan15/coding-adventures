defmodule TfvAstTest do
  use ExUnit.Case, async: true

  import Bitwise
  alias CodingAdventures.TestBootstrap.Tfv
  alias CodingAdventures.TestBootstrap.Tfv.{InvalidTfvError, Record}

  test "cases.tfv parses into 85 records and round-trips every record line byte-for-byte" do
    raw = File.read!(Fx.test_bootstrap_path("cases.tfv"))
    records = Tfv.parse_file(raw)
    assert length(records) == 85
    assert Tfv.encode_file(records) == raw

    record_lines =
      raw
      |> String.split("\n", trim: true)
      |> tl()

    for {rec, line} <- Enum.zip(records, record_lines) do
      assert Tfv.encode_record(rec) == line
    end
  end

  test "header-only, comments with CR, and blank lines preserve 1-based line numbers" do
    assert Tfv.parse_file("tfv 1") == []
    assert Tfv.parse_file("tfv 1\n") == []
    assert Tfv.encode_file([]) == "tfv 1\n"

    doc = "tfv 1\n# comment with \r inside\n\nr/a.1-b_c R2 Kx N Ky T\n"
    assert [%Record{id: "r/a.1-b_c", fields: [{"x", :null}, {"y", {:bool, true}}]}] = Tfv.parse_file(doc)

    err =
      assert_raise InvalidTfvError, fn ->
        Tfv.parse_file("tfv 1\n# ok\n\nbad id R0\n")
      end

    assert err.line == 4
    assert err.message =~ "line 4:"
  end

  test "strict parser rejection vectors from TF01 8.1" do
    long_1000 = String.duplicate("9", 1000)
    long_1001 = String.duplicate("9", 1001)
    assert Tfv.valid?("tfv 1\nr R1 Ka I#{long_1000}\nr2 R1 Ka I-#{long_1000}\n")

    # NUL and noncharacters U+FFFE/U+FFFF are valid UTF-8 in S<hex>
    assert [%Record{fields: [{"s", {:text, <<0, 0xEF, 0xBF, 0xBE, 0xEF, 0xBF, 0xBF>>}}]}] =
             Tfv.parse_file("tfv 1\nr R1 Ks S00efbfbeefbfbf\n")

    # Depth 64 accepted, depth 65 rejected (lists, maps, mixed)
    assert Tfv.valid?("tfv 1\nr R1 Kx " <> String.duplicate("L1 ", 64) <> "N\n")
    assert Tfv.valid?("tfv 1\nr R1 Kx " <> String.duplicate("M1 I1 ", 64) <> "N\n")

    rejects = [
      "",
      "\n",
      <<0xEF, 0xBB, 0xBF>> <> "tfv 1\n",
      "tfv 1\r\n",
      "tfv 1\nr R0\r\n",
      "tfv 1\n\r\n",
      "tfv 1\nr R1 Kx I1\t\n",
      "tfv 1\nr R1 Kx" <> <<0xC2, 0xA0>> <> "I1\n",
      "tfv 1\nr R1 Kx Sc080\n",
      "tfv 1\nr R1 Kx Seda080\n",
      "tfv 1\nr R1 Kx Sf4908080\n",
      "tfv 1\nr R1 Kx Sc2\n",
      "tfv 1\nr R1 Kx S80\n",
      "tfv 1\nr R1 Kx I#{long_1001}\n",
      "tfv 1\nr R1 Kx I-#{long_1001}\n",
      "tfv 1\nr R1 Kx I" <> <<0xD9, 0xA1>> <> "\n",
      "tfv 1\nr R1 Kx " <> String.duplicate("M1 I1 ", 65) <> "N\n",
      "tfv 1\nr R1 Km M2 D7ff8000000000000 T D7ff0000000000001 F\n",
      "tfv 1\nr R1 Kx T1\n",
      "tfv 1\nr R1 Kx F1\n",
      "tfv 1\nr R01\n",
      "tfv 1\nr R-1\n",
      "tfv 1\nr R+1\n",
      "tfv 1\nr R9999999999\n",
      "tfv 1\nr R1 Kx I1\n# comment\nr R1 Kx I2\n"
    ]

    for bad <- rejects do
      refute Tfv.valid?(bad), "expected rejection for #{inspect(bad)}"
      assert_raise InvalidTfvError, fn -> Tfv.parse_file(bad) end
    end

    assert_raise InvalidTfvError, fn -> Tfv.parse_file(123) end
    assert_raise InvalidTfvError, fn -> Tfv.validate(String.duplicate(" ", (1 <<< 20) + 1)) end
  end

  test "IEEE-754 float64 bit helpers and NaN canonicalization" do
    pos_zero = Tfv.float_to_f64_bits(0.0)
    neg_zero = Tfv.float_to_f64_bits(-0.0)
    assert pos_zero == 0x0000_0000_0000_0000
    assert neg_zero == 0x8000_0000_0000_0000
    refute pos_zero == neg_zero

    assert {:ok, 1.5} = Tfv.f64_bits_to_float(Tfv.float_to_f64_bits(1.5))
    assert {:error, :non_finite} = Tfv.f64_bits_to_float(0x7FF0_0000_0000_0000)
    assert {:error, :non_finite} = Tfv.f64_bits_to_float(0xFFF0_0000_0000_0000)
    assert {:error, :non_finite} = Tfv.f64_bits_to_float(0x7FF8_0000_0000_0001)

    assert Tfv.canonical_f64_bits(0x7FF0_0000_0000_0001) == 0x7FF8_0000_0000_0000
    assert Tfv.canonical_f64_bits(0xFFFF_FFFF_FFFF_FFFF) == 0x7FF8_0000_0000_0000
    assert Tfv.canonical_f64_bits(neg_zero) == neg_zero
    assert Tfv.canonical_f64_bits(0x7FF0_0000_0000_0000) == 0x7FF0_0000_0000_0000
  end

  test "values_equal? handles all TFV kinds, map order, and equivalence properties" do
    universe = [
      :null,
      {:bool, true},
      {:bool, false},
      {:int, 0},
      {:int, 1},
      {:int, -1},
      {:f64, 0},
      {:f64, 0x8000_0000_0000_0000},
      {:f64, 0x3FF0_0000_0000_0000},
      {:f64, 0x7FF8_0000_0000_0000},
      {:bytes, ""},
      {:bytes, "a"},
      {:text, ""},
      {:text, "a"},
      {:list, []},
      {:list, [{:int, 1}, :null]},
      {:map, []},
      {:map, [{{:text, "a"}, {:int, 1}}, {{:text, "b"}, {:int, 2}}]}
    ]

    for a <- universe do
      assert Tfv.values_equal?(a, a)
    end

    assert Tfv.values_equal?({:f64, 0x7FF0_0000_0000_0001}, {:f64, 0xFFF8_1234_5678_9ABC})
    refute Tfv.values_equal?({:f64, 0}, {:f64, 0x8000_0000_0000_0000})
    refute Tfv.values_equal?({:int, 1}, {:f64, 0x3FF0_0000_0000_0000})
    refute Tfv.values_equal?({:bytes, "a"}, {:text, "a"})

    m1 = {:map, [{{:f64, 0x7FF0_0000_0000_0001}, {:int, 1}}, {{:text, "k"}, {:list, [:null]}}]}
    m2 = {:map, [{{:text, "k"}, {:list, [:null]}}, {{:f64, 0x7FF8_0000_0000_0000}, {:int, 1}}]}
    assert Tfv.values_equal?(m1, m2)
    refute Tfv.values_equal?(m1, {:map, []})
    refute Tfv.values_equal?(m1, {:map, [{{:text, "k"}, {:list, [:null]}}, {{:text, "other"}, {:int, 1}}]})
    refute Tfv.values_equal?({:list, [:null]}, {:list, [:null, :null]})

    # Nested map inside a map triggers canonical_key({:map, ...}) during parsing
    nested_map_doc = "tfv 1\nr R1 Km M1 M1 S61 I1 T\n"

    assert [%Record{fields: [{"m", {:map, [{{:map, [{{:text, "a"}, {:int, 1}}]}, {:bool, true}}]}}]}] =
             Tfv.parse_file(nested_map_doc)
  end

  test "to_value and encoder validation" do
    ast = Tfv.to_value(%{1 => "one", 1.0 => [nil, true, {:bytes, <<1, 2>>}]})
    encoded = Tfv.encode_value(ast)
    parsed = Tfv.parse_file("tfv 1\nr R1 Kv #{encoded}\n")
    assert [%Record{fields: [{"v", roundtrip}]}] = parsed
    assert Tfv.values_equal?(roundtrip, ast)

    assert Tfv.to_value(:null) == :null
    assert Tfv.to_value({:null}) == :null
    assert Tfv.to_value({:bool, true}) == {:bool, true}
    assert Tfv.to_value({:int, 42}) == {:int, 42}
    assert Tfv.to_value({:f64, 0}) == {:f64, 0}
    assert Tfv.to_value({:text, "hi"}) == {:text, "hi"}
    assert Tfv.to_value({:list, [1, 2]}) == {:list, [{:int, 1}, {:int, 2}]}
    assert Tfv.to_value({:map, [{"a", 1}]}) == {:map, [{{:text, "a"}, {:int, 1}}]}
    assert Tfv.to_value(:hello) == {:text, "hello"}

    assert_raise ArgumentError, fn -> Tfv.to_value(%Record{id: "r", fields: []}) end
    assert_raise ArgumentError, fn -> Tfv.to_value(<<0xFF>>) end
    assert_raise ArgumentError, fn -> Tfv.to_value({:text, <<0xFF>>}) end
    assert_raise ArgumentError, fn -> Tfv.to_value(self()) end
    assert_raise ArgumentError, fn -> Tfv.to_value({:map, [{-0.0, 1}, {-0.0, 2}]}) end
    assert_raise ArgumentError, fn -> Tfv.to_value(%{1 => 1, {:int, 1} => 2}) end

    deep = Enum.reduce(1..65, :null, fn _, acc -> [acc] end)
    assert_raise ArgumentError, fn -> Tfv.to_value(deep) end

    deep_map = Enum.reduce(1..65, :null, fn _, acc -> %{"k" => acc} end)
    assert_raise ArgumentError, fn -> Tfv.to_value(deep_map) end
    assert_raise ArgumentError, fn -> Tfv.to_value({:map, Enum.reduce(1..64, [], fn _, acc -> [{"k", acc}] end)}) end

    assert_raise InvalidTfvError, fn -> Tfv.parse_file(<<"tfv 1\n", 0xFF>>) end
    assert_raise InvalidTfvError, fn -> Tfv.to_value(String.duplicate("9", 1001) |> String.to_integer()) end
    assert_raise InvalidTfvError, fn -> Tfv.encode_value({:int, String.duplicate("9", 1001) |> String.to_integer()}) end
    assert_raise InvalidTfvError, fn -> Tfv.encode_value({:bad, 1}) end
    assert_raise InvalidTfvError, fn -> Tfv.encode_value({:text, <<0xFF>>}) end
    assert_raise InvalidTfvError, fn -> Tfv.encode_record(%Record{id: "bad id", fields: []}) end
    assert_raise InvalidTfvError, fn -> Tfv.encode_record(%Record{id: "ok", fields: [{"Bad", :null}]}) end
    assert_raise InvalidTfvError, fn -> Tfv.encode_record(%Record{id: "ok", fields: [{"a", :null}, {"a", :null}]}) end
    assert_raise InvalidTfvError, fn -> Tfv.encode_file([%Record{id: "a"}, %Record{id: "a"}]) end
  end
end
