--- Level 1 ergonomic assertion helpers (`expect(actual).to_equal(...)`, etc.)
-- built directly on TFV's deep equality and IEEE-754 bit equality (TF01p §6).
--
-- Because `not` is a reserved keyword in Lua, negation uses `.is_not` (or its
-- alias `.never`):
--
--   expect(1 + 1).to_be(2)
--   expect(-0.0).is_not.to_be(0.0)
--   expect({ a = 1, b = 2 }).to_equal({ b = 2, a = 1 })
--   expect(function() error("boom") end).to_throw("boom")

local m_abs, m_type = math.abs, math.type
local s_find, s_format = string.find, string.format
local t_sort = table.sort
local u_len = utf8.len
local error, next, pcall, rawequal, rawget, rawlen, setmetatable, tostring, type =
  error, next, pcall, rawequal, rawget, rawlen, setmetatable, tostring, type

local Canon = require("coding_adventures.test_bootstrap.canon")
local Int = require("coding_adventures.test_bootstrap.int")
local Tfv = require("coding_adventures.test_bootstrap.tfv")

local Expect = {}

local AssertionError = {}
AssertionError.__index = AssertionError
function AssertionError:__tostring()
  return self.message
end
Expect.AssertionError = AssertionError

local function make_error(message, actual, expected)
  return setmetatable({
    name = "AssertionError",
    message = message,
    actual = actual,
    expected = expected,
  }, AssertionError)
end

local function is_sequence(t)
  local n = rawlen(t)
  local count = 0
  for k in next, t do
    if m_type(k) ~= "integer" or k < 1 or k > n then
      return false
    end
    count = count + 1
  end
  return count == n
end

--- Converts a Lua value into a TFV `Value` AST node for deep structural
-- equality and diagnostics. Guards against cyclic tables.
function Expect.to_value(val, seen)
  local ty = type(val)
  if val == nil then
    return Tfv.Value.null()
  elseif ty == "boolean" then
    return Tfv.Value.bool(val)
  elseif ty == "number" then
    if m_type(val) == "integer" then
      return Tfv.Value.int(val)
    end
    return Tfv.Value.from_float(val)
  elseif ty == "string" then
    if u_len(val) then
      return Tfv.Value.text(val)
    end
    return Tfv.Value.bytes(val)
  elseif ty == "table" then
    if Int.is_big(val) then
      return Tfv.Value.int(val)
    end
    if Canon.is_text(val) then
      local s = Canon.text_value(val)
      if u_len(s) then
        return Tfv.Value.text(s)
      end
      return Tfv.Value.bytes(s)
    end
    seen = seen or {}
    if seen[val] then
      error(make_error("cannot convert cyclic table to TFV Value", val), 0)
    end
    seen[val] = true
    local result
    if is_sequence(val) then
      local items = {}
      local n = rawlen(val)
      for i = 1, n do
        items[i] = Expect.to_value(rawget(val, i), seen)
      end
      result = Tfv.Value.list(items)
    else
      local raw_entries = {}
      for k, v in next, val do
        local tk = Expect.to_value(k, seen)
        local tv = Expect.to_value(v, seen)
        raw_entries[#raw_entries + 1] = { Tfv.encode(tk), tk, tv }
      end
      t_sort(raw_entries, function(a, b)
        return Canon.byte_less(a[1], b[1])
      end)
      local entries = {}
      for i = 1, #raw_entries do
        entries[i] = { raw_entries[i][2], raw_entries[i][3] }
      end
      result = Tfv.Value.map(entries)
    end
    seen[val] = nil
    return result
  end
  return Tfv.Value.text("<" .. ty .. ">")
end

local function exact_same(a, b)
  if type(a) == "number" and type(b) == "number" then
    if m_type(a) ~= m_type(b) then
      return false
    end
    if m_type(a) == "integer" then
      return a == b
    end
    return Tfv.canonical_f64(Tfv.float_to_bits(a)) == Tfv.canonical_f64(Tfv.float_to_bits(b))
  end
  return rawequal(a, b)
end

local function make_expectation(actual, negated)
  local exp = {}

  local function check(pass, message, expected)
    local ok = pass
    if negated then
      ok = not pass
    end
    if not ok then
      local full = negated and ("not " .. message) or message
      error(make_error(full, actual, expected), 3)
    end
  end

  function exp.to_be(expected)
    check(
      exact_same(actual, expected),
      s_format("expected %s to be %s", Canon.render(actual), Canon.render(expected)),
      expected
    )
  end

  function exp.to_equal(expected)
    local av = Expect.to_value(actual)
    local ev = Expect.to_value(expected)
    check(
      Tfv.values_equal(av, ev),
      s_format("expected %s to equal %s", Tfv.encode(av), Tfv.encode(ev)),
      expected
    )
  end

  exp.to_strict_equal = exp.to_equal

  function exp.to_be_truthy()
    check(actual ~= nil and actual ~= false, s_format("expected %s to be truthy", Canon.render(actual)))
  end

  function exp.to_be_falsy()
    check(actual == nil or actual == false, s_format("expected %s to be falsy", Canon.render(actual)))
  end

  function exp.to_be_nil()
    check(actual == nil, s_format("expected %s to be nil", Canon.render(actual)), nil)
  end

  function exp.to_be_defined()
    check(actual ~= nil, "expected value to be defined (non-nil)")
  end

  function exp.to_be_nan()
    check(type(actual) == "number" and actual ~= actual, s_format("expected %s to be NaN", Canon.render(actual)))
  end

  function exp.to_be_greater_than(n)
    check(type(actual) == "number" and actual > n, s_format("expected %s > %s", tostring(actual), tostring(n)), n)
  end

  function exp.to_be_greater_than_or_equal(n)
    check(type(actual) == "number" and actual >= n, s_format("expected %s >= %s", tostring(actual), tostring(n)), n)
  end

  function exp.to_be_less_than(n)
    check(type(actual) == "number" and actual < n, s_format("expected %s < %s", tostring(actual), tostring(n)), n)
  end

  function exp.to_be_less_than_or_equal(n)
    check(type(actual) == "number" and actual <= n, s_format("expected %s <= %s", tostring(actual), tostring(n)), n)
  end

  function exp.to_be_close_to(expected, precision)
    local p = precision or 2
    local tolerance = (10 ^ (-p)) / 2
    local pass = type(actual) == "number" and m_abs(actual - expected) < tolerance
    check(
      pass,
      s_format("expected %s to be close to %s (tolerance %g)", tostring(actual), tostring(expected), tolerance),
      expected
    )
  end

  function exp.to_contain(item)
    local pass = false
    if type(actual) == "string" and type(item) == "string" then
      pass = s_find(actual, item, 1, true) ~= nil
    elseif type(actual) == "table" then
      local iv = Expect.to_value(item)
      for i = 1, rawlen(actual) do
        if Tfv.values_equal(Expect.to_value(rawget(actual, i)), iv) then
          pass = true
          break
        end
      end
    end
    check(pass, s_format("expected %s to contain %s", Canon.render(actual), Canon.render(item)), item)
  end

  function exp.to_have_length(expected_len)
    local len = nil
    if type(actual) == "string" then
      len = #actual
    elseif type(actual) == "table" then
      len = rawlen(actual)
    end
    check(
      len == expected_len,
      s_format("expected length %s, got %s", tostring(expected_len), tostring(len)),
      expected_len
    )
  end

  function exp.to_throw(expected)
    if type(actual) ~= "function" then
      error(make_error("to_throw() requires a function", actual), 2)
    end
    local ok, err = pcall(actual)
    if ok then
      check(false, "expected function to throw, but it returned normally", expected)
      return
    end
    if expected == nil then
      check(true, "function threw an error", expected)
      return
    end
    if type(expected) == "function" then
      check(expected(err) == true, "thrown error failed predicate", expected)
      return
    end
    local msg = tostring(err)
    local pat = tostring(expected)
    check(
      s_find(msg, pat, 1, true) ~= nil,
      s_format('expected error containing "%s", got "%s"', Canon.escape(pat, true), Canon.escape(msg, true)),
      expected
    )
  end

  -- CamelCase aliases sharing the exact implementations above.
  exp.toBe = exp.to_be
  exp.toEqual = exp.to_equal
  exp.toStrictEqual = exp.to_strict_equal
  exp.toBeTruthy = exp.to_be_truthy
  exp.toBeFalsy = exp.to_be_falsy
  exp.toBeNil = exp.to_be_nil
  exp.toBeDefined = exp.to_be_defined
  exp.toBeNaN = exp.to_be_nan
  exp.toBeGreaterThan = exp.to_be_greater_than
  exp.toBeGreaterThanOrEqual = exp.to_be_greater_than_or_equal
  exp.toBeLessThan = exp.to_be_less_than
  exp.toBeLessThanOrEqual = exp.to_be_less_than_or_equal
  exp.toBeCloseTo = exp.to_be_close_to
  exp.toContain = exp.to_contain
  exp.toHaveLength = exp.to_have_length
  exp.toThrow = exp.to_throw

  if not negated then
    local neg = make_expectation(actual, true)
    exp.is_not = neg
    exp.never = neg
  end

  return exp
end

--- Entry point for Level 1 assertions.
function Expect.expect(actual)
  return make_expectation(actual, false)
end

return Expect
