# frozen_string_literal: true

require_relative "test_helper"

class TestTfvL0 < HookedTest
  T = Tfv

  def self_corpus_path
    File.join(Fx.repo_root, "code/specs/fixtures/test-bootstrap-v1/cases.tfv")
  end

  def test_value_constructors_and_predicates
    assert T.null.null?
    refute T.null.bool?
    assert T.bool(true).bool?
    assert T.bool(false).bool?
    assert T.int(42).int?
    assert T.f64(0x3ff0_0000_0000_0000).f64?
    assert T.f64_from_float(1.0).f64?
    assert T.bytes("\x00\xff".b).bytes?
    assert T.text("hello").text?
    assert T.list([T.int(1)]).list?
    assert T.map([[T.text("k"), T.int(1)]]).map?

    assert_equal T.f64(0x3ff0_0000_0000_0000), T.f64_from_float(1.0)
    assert_equal "I42", T.int(42).to_s
    assert_equal "#<Tfv::Value I42>", T.int(42).inspect

    assert_raises(TypeError) { T.bool(1) }
    assert_raises(TypeError) { T.int(1.5) }
    assert_raises(T::InvalidTfvError) { T.int(10**1000) }
    assert_raises(TypeError) { T.f64("0") }
    assert_raises(RangeError) { T.f64(-1) }
    assert_raises(RangeError) { T.f64(1 << 64) }
    assert_raises(TypeError) { T.f64_from_float(1) }
    assert_raises(TypeError) { T.bytes(123) }
    assert_raises(TypeError) { T.text(123) }
    assert_raises(TypeError) { T.list("nope") }
    assert_raises(TypeError) { T.list([1]) }
    assert_raises(TypeError) { T.map("nope") }
    assert_raises(TypeError) { T.map([[T.int(1)]]) }
    assert_raises(TypeError) { T.map([[1, T.int(1)]]) }
    assert_raises(TypeError) { T.map([[T.int(1), 1]]) }
    assert_raises(T::InvalidTfvError) { T.map([[T.int(1), T.null], [T.int(1), T.bool(true)]]) }
  end

  def test_ieee754_float64_bit_equality_and_hash_invariants
    pos_zero = T.f64_from_float(0.0)
    neg_zero = T.f64_from_float(-0.0)
    refute T.values_equal?(neg_zero, pos_zero)
    assert_equal 0x8000_0000_0000_0000, neg_zero.value
    assert_equal 0x0000_0000_0000_0000, pos_zero.value
    refute T.float_equal?(-0.0, 0.0)

    nan1 = T.f64(0x7ff8_0000_0000_0000)
    nan2 = T.f64(0x7ff0_0000_0000_0001)
    assert T.values_equal?(nan1, nan2)
    assert_equal nan1, nan2
    assert nan1.eql?(nan2)
    assert_equal nan1.hash, nan2.hash
    assert T.float_equal?(Float::NAN, -Float::NAN)
    assert_equal 1.0, T.bits_to_float(T.float_to_bits(1.0))

    assert_raises(TypeError) { T.bits_to_float("bad") }
    assert_raises(RangeError) { T.bits_to_float(-1) }
    assert_raises(RangeError) { T.bits_to_float(1 << 64) }
    assert_raises(TypeError) { T.values_equal?(T.null, nil) }
  end

  def test_values_equal_across_all_kinds
    assert T.values_equal?(T.null, T.null)
    refute T.values_equal?(T.null, T.bool(false))
    refute T.values_equal?(T.int(1), T.f64_from_float(1.0))
    refute T.values_equal?(T.bytes("a"), T.text("a"))
    refute T.values_equal?(T.list([T.int(1)]), T.list([T.int(1), T.int(2)]))
    refute T.values_equal?(T.map([[T.text("a"), T.int(1)]]), T.map([]))

    m1 = T.map([[T.text("a"), T.int(1)], [T.text("b"), T.int(2)]])
    m2 = T.map([[T.text("b"), T.int(2)], [T.text("a"), T.int(1)]])
    assert T.values_equal?(m1, m2)
    assert m1.eql?(m2)
    assert_equal m1.hash, m2.hash
  end

  def test_record_and_file_encode_round_trip
    raw = File.binread(self_corpus_path)
    records = T.parse_file(raw)
    assert_equal 85, records.size

    first = records.first
    assert_equal "deep_equal/int-equal", first.id
    assert first.field?("op")
    refute first.field?("nonexistent")
    assert_equal %w[op actual expected verdict], first.field_names
    assert_equal T.text("deep_equal"), first["op"]
    assert_nil first["nonexistent"]
    assert_equal first.fields.to_h, first.to_h
    assert_equal first, T::Record.new(first.id, first.fields)
    assert_match(/Tfv::Record/, first.inspect)

    # Every line in cases.tfv must round-trip byte for byte.
    expected_lines = raw.split("\n", -1)
    expected_lines.pop if expected_lines.last == ""
    reencoded = T.encode_file(records)
    reencoded_lines = reencoded.split("\n", -1)
    reencoded_lines.pop if reencoded_lines.last == ""
    assert_equal expected_lines, reencoded_lines

    assert_equal "r R1 Ka I1", T.encode_record("r", [["a", T.int(1)]])
    assert_raises(TypeError) { T.encode("bad") }
    assert_raises(T::InvalidTfvError) { T.encode_record("bad id", []) }
    assert_raises(TypeError) { T.encode_record("r", "bad") }
    assert_raises(T::InvalidTfvError) { T.encode_record("r", [["Bad", T.null]]) }
    assert_raises(T::InvalidTfvError) { T.encode_record("r", [["a", T.null], ["a", T.null]]) }
    assert_raises(TypeError) { T.encode_file("bad") }
    assert_raises(TypeError) { T.encode_file([123]) }
    assert_raises(T::InvalidTfvError) { T.encode_file([T::Record.new("r", []), T::Record.new("r", [])]) }
  end

  def test_from_ruby_and_to_ruby_conversions
    ruby_obj = {
      "n" => nil,
      "b" => true,
      "i" => 123_456_789_012_345_678_901,
      "f" => -0.0,
      "x" => "\x00\xff".b,
      "s" => "héllo",
      "l" => [1, "two", false]
    }
    val = T.from_ruby(ruby_obj)
    assert_equal val, T.from_ruby(val)
    round_trip = T.to_ruby(val)
    assert_equal ruby_obj, round_trip
    assert_equal Encoding::BINARY, round_trip["x"].encoding
    assert_equal Encoding::UTF_8, round_trip["s"].encoding

    deep64 = nil
    64.times { deep64 = [deep64] }
    assert T.from_ruby(deep64).list?

    deep65 = [deep64]
    assert_raises(T::InvalidTfvError) { T.from_ruby(deep65) }

    deep_hash65 = {}
    cur = deep_hash65
    64.times do
      nxt = {}
      cur["a"] = nxt
      cur = nxt
    end
    assert_raises(T::InvalidTfvError) { T.from_ruby(deep_hash65) }

    assert_raises(TypeError) { T.from_ruby(:symbol) }
    assert_raises(TypeError) { T.to_ruby("not a Value") }
  end
end
