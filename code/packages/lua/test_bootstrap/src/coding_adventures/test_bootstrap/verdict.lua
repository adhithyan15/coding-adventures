--- The L0 verdict core and closed 15-ID failure vocabulary (TF01 sections 3 and 5.3).
--
-- Two pure functions decide whether a check passed (`deep_equal` and `error_is`).
-- They never throw, never print, and never read configuration, so the same inputs
-- always produce the same verdict, and the self-corpus can pin every case.

local s_format = string.format
local type, rawget, tostring = type, rawget, tostring

local Canon = require("coding_adventures.test_bootstrap.canon")
local FailureIds = require("coding_adventures.test_bootstrap.failure_ids")
local Tfv = require("coding_adventures.test_bootstrap.tfv")

local Verdict = {
  L0_FAILURE_IDS = FailureIds.L0_FAILURE_IDS,
  REGISTERED_FAILURE_IDS = FailureIds.REGISTERED_FAILURE_IDS,
  is_registered_failure_id = FailureIds.is_registered_failure_id,
}

--- Constructs a passing verdict.
function Verdict.pass()
  return { status = "pass" }
end

--- Constructs a failing verdict with a failure ID and detail message.
-- Validation of `failure_id` happens at the TAP serialization boundary in
-- `Harness.Suite` so callbacks cannot bypass the closed vocabulary even by
-- constructing a fail table directly (TF01 section 5.3).
function Verdict.fail(failure_id, message)
  return {
    status = "fail",
    failure_id = failure_id,
    message = message,
  }
end

--- True if `v` is a well-shaped Verdict table (`pass` or `fail`).
function Verdict.is_verdict(v)
  if type(v) ~= "table" then
    return false
  end
  local status = rawget(v, "status")
  if status == "pass" then
    return true
  end
  if status == "fail" then
    return type(rawget(v, "failure_id")) == "string" and type(rawget(v, "message")) == "string"
  end
  return false
end

function Verdict.is_pass(v)
  return Verdict.is_verdict(v) and rawget(v, "status") == "pass"
end

function Verdict.is_fail(v)
  return Verdict.is_verdict(v) and rawget(v, "status") == "fail"
end

--- Pass when `actual` and `expected` are deep-equal TFV Values (TF01 section 3.1),
-- else `Fail("not-deep-equal", "expected <expected>, got <actual>")`.
function Verdict.deep_equal(actual, expected)
  if Tfv.values_equal(actual, expected) then
    return Verdict.pass()
  end
  return Verdict.fail(
    "not-deep-equal",
    s_format("expected %s, got %s", Tfv.encode(expected), Tfv.encode(actual))
  )
end

--- Evaluates whether an expected error ID was raised (TF01 section 3.2):
--
--   raised == nil           -> Fail("no-error")
--   raised == expected_id   -> Pass
--   raised ~= expected_id   -> Fail("wrong-error")
function Verdict.error_is(raised, expected_id)
  if type(expected_id) ~= "string" then
    error("error_is expected_id must be a string", 2)
  end
  if raised == nil then
    return Verdict.fail("no-error", s_format('expected error "%s", none raised', Canon.escape(expected_id, true)))
  end
  if raised == expected_id then
    return Verdict.pass()
  end
  return Verdict.fail(
    "wrong-error",
    s_format('expected error "%s", got "%s"', Canon.escape(expected_id, true), Canon.escape(tostring(raised), true))
  )
end

return Verdict
