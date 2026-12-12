--- The closed failure vocabularies (TF01 section 5.3, VER05 section 5.1, VER06 section 6).
--
-- `FailureIds.ALL` and `FailureIds.is_failure_id` remain the 4 PBT IDs for full
-- VER05o / `pbt-v1` backward compatibility (`property-timeout` is registered but
-- never produced by the PBT runner).
--
-- `FailureIds.L0_FAILURE_IDS`, `FailureIds.REGISTERED_FAILURE_IDS`, and
-- `FailureIds.is_registered_failure_id` expose the closed 15-ID protocol
-- vocabulary across L0 (6), PBT (4), and Fuzz (5).

-- Standard functions are captured at load so that a property that patches the
-- string metatable or a library table cannot make the engine raise (VER05o 4).
local type, ipairs = type, ipairs

local FuzzFailureIds = require("coding_adventures.test_bootstrap.fuzz.failure_ids")

local FailureIds = {
  COUNTEREXAMPLE = "property-counterexample",
  EXHAUSTED = "property-exhausted",
  TIMEOUT = "property-timeout",
  PANIC = "property-panic",
}
FailureIds.ALL = {
  FailureIds.COUNTEREXAMPLE,
  FailureIds.EXHAUSTED,
  FailureIds.TIMEOUT,
  FailureIds.PANIC,
}

FailureIds.L0_FAILURE_IDS = {
  "not-deep-equal",
  "no-error",
  "wrong-error",
  "panic",
  "corpus-mismatch",
  "corpus-malformed",
}

local REGISTERED = {}
local REGISTERED_SET = {}
for _, group in ipairs({ FailureIds.L0_FAILURE_IDS, FailureIds.ALL, FuzzFailureIds.ALL }) do
  for _, id in ipairs(group) do
    REGISTERED[#REGISTERED + 1] = id
    REGISTERED_SET[id] = true
  end
end
FailureIds.REGISTERED_FAILURE_IDS = REGISTERED

--- True only for a string equal to one of the four registered PBT ids.
function FailureIds.is_failure_id(candidate)
  if type(candidate) ~= "string" then
    return false
  end
  for _, id in ipairs(FailureIds.ALL) do
    if candidate == id then
      return true
    end
  end
  return false
end

--- True only for a string equal to one of the 15 registered TF01/VER05/VER06 ids.
function FailureIds.is_registered_failure_id(candidate)
  return type(candidate) == "string" and REGISTERED_SET[candidate] == true
end

return FailureIds
