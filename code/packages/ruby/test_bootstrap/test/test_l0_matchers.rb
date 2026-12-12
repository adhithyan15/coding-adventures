# frozen_string_literal: true

require_relative "test_helper"

class TestL0Matchers < HookedTest
  include Matchers

  def test_identity_and_canonical_deep_equality
    obj = +"hello"
    expect(obj).to_be(obj)
    expect(obj).not.to_be(+"hello")
    assert_raises(Matchers::ExpectationError) { expect(obj).to_be(+"hello") }
    assert_raises(Matchers::ExpectationError) { expect(obj).not.to_be(obj) }

    expect([1, {a: "x"}.transform_keys(&:to_s)]).to_equal([1, {"a" => "x"}])
    expect(Float::NAN).to_equal(-Float::NAN)
    expect(-0.0).not.to_equal(0.0)
    expect(1).not.to_equal(1.0)
    expect("a".b).not.to_equal("a")
    assert_raises(Matchers::ExpectationError) { expect(-0.0).to_equal(0.0) }
    assert_raises(Matchers::ExpectationError) { expect(1).to_equal(1.0) }

    # Non-TFV fallback via `==`
    s1 = Struct.new(:x).new(7)
    s2 = Struct.new(:x).new(7)
    expect(s1).not.to_equal(s2)
    expect(s1).to_equal(s1)
  end

  def test_truthiness_nil_nan_and_type_matchers
    expect(true).to_be_truthy
    expect(false).to_be_falsy
    expect(nil).to_be_nil
    expect(1).not.to_be_nil
    expect(Float::NAN).to_be_nan
    expect(1.0).not.to_be_nan
    expect("abc").to_be_a(String)
    expect(42).to_be_instance_of(Integer)
    expect(42).not.to_be_instance_of(Numeric)

    assert_raises(Matchers::ExpectationError) { expect(false).to_be_truthy }
    assert_raises(Matchers::ExpectationError) { expect(true).to_be_falsy }
    assert_raises(Matchers::ExpectationError) { expect(0).to_be_nil }
    assert_raises(Matchers::ExpectationError) { expect(0.0).to_be_nan }
    assert_raises(TypeError) { expect(1).to_be_a("Integer") }
    assert_raises(TypeError) { expect(1).to_be_instance_of(Enumerable) }
  end

  def test_ordering_and_close_to
    expect(10).to_be_greater_than(5)
    expect(10).to_be_greater_than_or_equal(10)
    expect(3).to_be_less_than(4)
    expect(3).to_be_less_than_or_equal(3)
    expect(3.14159).to_be_close_to(3.14, 2)
    expect(Float::NAN).not.to_be_close_to(0.0)

    assert_raises(Matchers::ExpectationError) { expect(1).to_be_greater_than(2) }
    assert_raises(Matchers::ExpectationError) { expect(1).to_be_greater_than_or_equal(2) }
    assert_raises(Matchers::ExpectationError) { expect(2).to_be_less_than(1) }
    assert_raises(Matchers::ExpectationError) { expect(2).to_be_less_than_or_equal(1) }
    assert_raises(Matchers::ExpectationError) { expect(1.5).to_be_close_to(1.0, 2) }
  end

  def test_contain_length_match_and_raise
    expect("hello world").to_contain("world")
    expect("a".b).not.to_contain("a")
    expect([1, -0.0, Float::NAN]).to_contain(Float::NAN)
    expect([1, -0.0]).not.to_contain(0.0)
    expect({"k" => 1}).to_contain("k")
    expect(42).not.to_contain(4)

    expect([1, 2, 3]).to_have_length(3)
    expect(42).not.to_have_length(1)
    expect("abc-123").to_match(/\A[a-z]+-\d+\z/)
    expect(42).not.to_match(/42/)

    expect(-> { raise ArgumentError, "bad arg" }).to_raise(ArgumentError, message: "bad")
    expect(-> { raise ArgumentError, "bad arg" }).to_raise(ArgumentError, message: /arg\z/)
    expect(-> { raise "oops" }).to_raise
    expect(-> { 1 + 1 }).not.to_raise

    assert_raises(Matchers::ExpectationError) { expect(123).to_raise }
    assert_raises(Matchers::ExpectationError) { expect(-> {}).to_raise(RuntimeError) }
    assert_raises(Matchers::ExpectationError) { expect(-> { raise ArgumentError, "x" }).to_raise(TypeError) }
    assert_raises(Matchers::ExpectationError) { expect(-> { raise ArgumentError, "x" }).to_raise(ArgumentError, message: "y") }
    assert_raises(SystemExit) { expect(-> { raise SystemExit, 1 }).to_raise }
  end

  def test_verify_bridge_returns_verdict
    v_ok = Matchers.verify { expect(1 + 1).to_equal(2) }
    assert_equal Verdict.pass, v_ok

    v_fail = Matchers.verify { expect(1 + 1).to_equal(3) }
    assert v_fail.fail?
    assert_equal "not-deep-equal", v_fail.failure_id

    assert_raises(ArgumentError) { Matchers.verify }
  end
end
