defmodule ExpectTest do
  use ExUnit.Case, async: true

  import CodingAdventures.TestBootstrap.Expect
  alias CodingAdventures.TestBootstrap.Expect.AssertionError

  defmodule Box do
    defstruct [:v]
  end

  test "to_be and to_strict_equal respect float64 bits, types, and negation" do
    assert :ok == expect(3) |> to_be(3)
    assert :ok == expect(1) |> not_() |> to_be(1.0)
    assert :ok == expect(-0.0) |> negate() |> to_be(0.0)
    assert :ok == expect({:f64, 0x7FF8_0000_0000_0000}) |> to_be({:f64, 0x7FF0_0000_0000_0001})

    assert :ok == expect(%Box{v: 1}) |> to_strict_equal(%Box{v: 1})
    assert :ok == expect(%Box{v: 1}) |> not_() |> to_strict_equal(%{v: 1})
    assert :ok == expect([%{a: 1.0}]) |> to_strict_equal([%{a: 1.0}])
    assert :ok == expect({:ok, -0.0}) |> not_() |> to_strict_equal({:ok, 0.0})

    assert_raise AssertionError, fn -> expect(1) |> to_be(2) end
    assert_raise AssertionError, fn -> expect(1) |> not_() |> to_be(1) end
    assert_raise AssertionError, fn -> expect(%{a: 1}) |> to_strict_equal(%{a: 2}) end
  end

  test "to_equal delegates to TF01 deep equality" do
    assert :ok == expect(%{a: 1, b: [true, nil]}) |> to_equal(%{b: [true, nil], a: 1})
    assert :ok == expect({:bytes, "a"}) |> not_() |> to_equal("a")
    assert :ok == expect(-0.0) |> not_() |> to_equal(0.0)
    assert_raise AssertionError, fn -> expect(1) |> to_equal(1.0) end
  end

  test "truthiness, nil, and NaN matchers" do
    assert :ok == expect(true) |> to_be_truthy()
    assert :ok == expect(0) |> to_be_truthy()
    assert :ok == expect(false) |> to_be_falsy()
    assert :ok == expect(nil) |> to_be_falsy()
    assert :ok == expect(nil) |> to_be_nil()
    assert :ok == expect(1) |> not_() |> to_be_nil()
    assert :ok == expect({:f64, 0x7FF8_0000_0000_0000}) |> to_be_nan()
    assert :ok == expect(:nan) |> to_be_nan()
    assert :ok == expect(1.0) |> not_() |> to_be_nan()

    assert_raise AssertionError, fn -> expect(false) |> to_be_truthy() end
    assert_raise AssertionError, fn -> expect(1) |> to_be_falsy() end
    assert_raise AssertionError, fn -> expect(1) |> to_be_nil() end
    assert_raise AssertionError, fn -> expect(1.0) |> to_be_nan() end
  end

  test "numeric comparison and closeness matchers" do
    assert :ok == expect(5) |> to_be_greater_than(3)
    assert :ok == expect(5) |> to_be_greater_than_or_equal(5)
    assert :ok == expect(3) |> to_be_less_than(5)
    assert :ok == expect(3) |> to_be_less_than_or_equal(3)
    assert :ok == expect(0.1 + 0.2) |> to_be_close_to(0.3)
    assert :ok == expect(1.001) |> to_be_close_to(1.0, 2)
    assert :ok == expect(1.1) |> not_() |> to_be_close_to(1.0, 2)

    assert_raise AssertionError, fn -> expect("5") |> to_be_greater_than(3) end
    assert_raise AssertionError, fn -> expect(4) |> to_be_greater_than_or_equal(5) end
    assert_raise AssertionError, fn -> expect(6) |> to_be_less_than(5) end
    assert_raise AssertionError, fn -> expect(6) |> to_be_less_than_or_equal(5) end
    assert_raise AssertionError, fn -> expect(1.5) |> to_be_close_to(1.0) end
  end

  test "to_contain and to_have_length" do
    assert :ok == expect("hello world") |> to_contain("world")
    assert :ok == expect([1, 2, {:f64, 0x7FF8_0000_0000_0000}]) |> to_contain({:f64, 0x7FF0_0000_0000_0001})
    assert :ok == expect(MapSet.new([:a, :b])) |> to_contain(:b)
    assert :ok == expect(%{k: 1}) |> to_contain(:k)
    assert :ok == expect(123) |> not_() |> to_contain(1)

    assert :ok == expect("hé") |> to_have_length(2)
    assert :ok == expect({:bytes, "hé"}) |> to_have_length(3)
    assert :ok == expect([1, 2, 3]) |> to_have_length(3)
    assert :ok == expect(%{a: 1, b: 2}) |> to_have_length(2)
    assert :ok == expect(MapSet.new([1])) |> to_have_length(1)
    assert :ok == expect({1, 2}) |> to_have_length(2)

    assert_raise AssertionError, fn -> expect("abc") |> to_contain("z") end
    assert_raise AssertionError, fn -> expect(123) |> to_have_length(1) end
  end

  test "to_throw catches exceptions, throws, and exits" do
    assert :ok == expect(fn -> raise ArgumentError, "bad arg" end) |> to_throw()
    assert :ok == expect(fn -> raise ArgumentError, "bad arg" end) |> to_throw(ArgumentError)
    assert :ok == expect(fn -> raise ArgumentError, "bad arg" end) |> to_throw(~r/bad/)
    assert :ok == expect(fn -> raise ArgumentError, "bad arg" end) |> to_throw("bad arg")
    assert :ok == expect(fn -> throw(:oops) end) |> to_throw(:oops)
    assert :ok == expect(fn -> throw(:oops) end) |> to_throw("oops")
    assert :ok == expect(fn -> exit(:boom) end) |> to_throw(~r/boom/)
    assert :ok == expect(fn -> :ok end) |> not_() |> to_throw()

    assert_raise AssertionError, fn -> expect(fn -> :ok end) |> to_throw() end
    assert_raise AssertionError, fn -> expect(fn -> raise "x" end) |> not_() |> to_throw() end
    assert_raise AssertionError, fn -> expect(fn -> raise ArgumentError, "x" end) |> to_throw(RuntimeError) end
  end
end
