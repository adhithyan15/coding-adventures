--- TFV v1 typed AST, strict parser, canonical encoder, and deep equality
-- (TF01 sections 2 and 3.1).
--
-- Corpora are written as JSON (`cases.json`) for people to read and compiled
-- into TFV v1 (`cases.tfv`), a line format any language can parse in pure
-- standard library code with no JSON library:
--
--   tfv 1
--   # comment
--   <id> R<n> K<field> <value> K<field> <value> ...
--
-- Values are written in prefix notation:
--
--   N                      null
--   T / F                  true / false
--   I<int>                 canonical decimal integer, up to 1,000 digits, no `-0`
--   D<16 lowercase hex>    IEEE-754 float64 bit pattern (exact `-0` and NaN)
--   X<even lowercase hex>  raw bytes
--   S<even lowercase hex>  UTF-8 text
--   L<n> v1 ... vn         ordered list of n values
--   M<n> k1 v1 ... kn vn   map of n entries; no two keys deep-equal
--
-- Preserves `Tfv.validate` and `Tfv.valid` from VER05o for full backward
-- compatibility while adding `Tfv.Value`, `Tfv.parse_file`, `Tfv.encode`,
-- `Tfv.canonical_f64`, and `Tfv.values_equal` for TF01 Level 0 conformance.

-- Standard functions are captured at load so that a property that patches the
-- string metatable or a library table cannot make the engine raise (VER05o 4).
local m_type = math.type
local s_byte, s_char, s_find = string.byte, string.char, string.find
local s_format, s_gsub, s_pack = string.format, string.gsub, string.pack
local s_sub, s_unpack = string.sub, string.unpack
local t_concat = table.concat
local u_len = utf8.len
local type, pcall, error = type, pcall, error
local rawget, setmetatable, ipairs, tonumber = rawget, setmetatable, ipairs, tonumber

local Canon = require("coding_adventures.test_bootstrap.canon")
local Int = require("coding_adventures.test_bootstrap.int")

local Tfv = {}

Tfv.HEADER = "tfv 1"
Tfv.MAX_DEPTH = 64
Tfv.MAX_INT_DIGITS = 1000
Tfv.MAX_INPUT = 1 << 20
Tfv.MAX_PARSE_INPUT = 16 << 20
Tfv.CANONICAL_NAN = 0x7FF8000000000000

local FAIL = {}

local TfvError = {}
TfvError.__index = TfvError

function TfvError:__tostring()
  return "line " .. self.line .. ": " .. self.message
end

local function make_error(line, message)
  return setmetatable({ line = line, message = message }, TfvError)
end

local function q(text)
  local shown = #text > 64 and (s_sub(text, 1, 64) .. "...") or text
  return '"' .. Canon.escape(shown, true) .. '"'
end

local function fail(message)
  error({ [FAIL] = true, message = message }, 0)
end

local function split(s, sep)
  local out, pos = {}, 1
  while true do
    local i = s_find(s, sep, pos, true)
    if not i then
      out[#out + 1] = s_sub(s, pos)
      return out
    end
    out[#out + 1] = s_sub(s, pos, i - 1)
    pos = i + #sep
  end
end

local function lower_hex_bytes(text)
  if #text % 2 ~= 0 or not s_find(text, "^[0-9a-f]*$") then
    return nil
  end
  return (s_gsub(text, "..", function(h)
    return s_char(tonumber(h, 16))
  end))
end

local function bytes_to_hex(raw)
  return (s_gsub(raw, ".", function(c)
    return s_format("%02x", s_byte(c))
  end))
end

local function is_canonical_nat(text)
  return text == "0" or s_find(text, "^[1-9]%d*$") ~= nil
end

local function canonical_nat(text)
  if text == "" then
    fail("empty count")
  end
  if not s_find(text, "^%d+$") then
    fail("non-digit in count " .. q(text))
  end
  if #text > 1 and s_sub(text, 1, 1) == "0" then
    fail("leading zero in count " .. q(text))
  end
  if #text > 9 then
    fail("count " .. q(text) .. " too large")
  end
  return tonumber(text)
end

local function valid_int_body(body)
  local neg = s_sub(body, 1, 1) == "-"
  local digits = neg and s_sub(body, 2) or body
  if digits == "" then
    fail("empty integer")
  end
  if not s_find(digits, "^%d+$") then
    fail("non-digit in integer " .. q(body))
  end
  if s_sub(digits, 1, 1) == "0" and (#digits > 1 or neg) then
    fail("non-canonical integer " .. q(body))
  end
  if #digits > Tfv.MAX_INT_DIGITS then
    fail("integer of " .. #digits .. " digits exceeds " .. Tfv.MAX_INT_DIGITS)
  end
end

-- ---------------------------------------------------------------------------
-- Canonical IEEE-754 float64 bit helpers and deep equality (TF01 section 3.1)
-- ---------------------------------------------------------------------------

--- Packs a Lua float/number into its exact IEEE-754 64-bit big-endian pattern.
-- Uses `string.pack(">d", x)` / `string.unpack(">I8", ...)` so -0.0 (0x8000...)
-- and +0.0 (0x0000...) are distinguished and NaN payloads are preserved.
function Tfv.float_to_bits(x)
  if type(x) ~= "number" then
    error("float_to_bits expects a number, not " .. type(x), 2)
  end
  return (s_unpack(">I8", s_pack(">d", x)))
end

--- Unpacks a 64-bit IEEE-754 bit pattern into a Lua float64.
function Tfv.bits_to_float(bits)
  if m_type(bits) ~= "integer" then
    error("bits_to_float expects an integer bit pattern", 2)
  end
  return (s_unpack(">d", s_pack(">I8", bits)))
end

--- Normalizes every NaN payload to the single canonical quiet NaN
-- (0x7ff8000000000000). Leaves -0.0, +0.0, +inf, -inf, and normal floats exact.
function Tfv.canonical_f64(bits)
  local exponent = (bits >> 52) & 0x7FF
  local mantissa = bits & ((1 << 52) - 1)
  if exponent == 0x7FF and mantissa ~= 0 then
    return Tfv.CANONICAL_NAN
  end
  return bits
end

--- Pure deep equality over TFV Values (TF01 section 3.1):
--
--   null, bool   same value
--   int          same mathematical integer (canonical decimal text ==)
--   f64          same bits after canonicalizing NaN (-0.0 != +0.0)
--   bytes, text  same sequence; bytes never equal text
--   list         same length, pairwise values_equal
--   map          same size, order-independent key/value matching via values_equal
--   other kinds  false (`I1` never equals `D3ff0000000000000`)
function Tfv.values_equal(a, b)
  if type(a) ~= "table" or type(b) ~= "table" then
    return false
  end
  local ka = rawget(a, "kind")
  if ka ~= rawget(b, "kind") then
    return false
  end
  if ka == "null" then
    return true
  elseif ka == "bool" then
    return rawget(a, "value") == rawget(b, "value")
  elseif ka == "int" then
    return rawget(a, "text") == rawget(b, "text")
  elseif ka == "f64" then
    return Tfv.canonical_f64(rawget(a, "bits")) == Tfv.canonical_f64(rawget(b, "bits"))
  elseif ka == "bytes" or ka == "text" then
    return rawget(a, "value") == rawget(b, "value")
  elseif ka == "list" then
    local xs, ys = rawget(a, "items"), rawget(b, "items")
    if #xs ~= #ys then
      return false
    end
    for i = 1, #xs do
      if not Tfv.values_equal(xs[i], ys[i]) then
        return false
      end
    end
    return true
  elseif ka == "map" then
    local xs, ys = rawget(a, "entries"), rawget(b, "entries")
    if #xs ~= #ys then
      return false
    end
    local matched = {}
    for i = 1, #xs do
      local ak, av = xs[i][1], xs[i][2]
      local found = false
      for j = 1, #ys do
        if not matched[j] and Tfv.values_equal(ak, ys[j][1]) then
          if not Tfv.values_equal(av, ys[j][2]) then
            return false
          end
          matched[j] = true
          found = true
          break
        end
      end
      if not found then
        return false
      end
    end
    return true
  end
  return false
end

-- ---------------------------------------------------------------------------
-- Typed Value AST constructors and accessors
-- ---------------------------------------------------------------------------

local Value = {}
Tfv.Value = Value

function Value.null()
  return { kind = "null" }
end

function Value.bool(b)
  if type(b) ~= "boolean" then
    error("TFV bool expects a boolean", 2)
  end
  return { kind = "bool", value = b }
end

function Value.int(v)
  local text
  if type(v) == "string" then
    text = v
  elseif Int.is(v) then
    text = Int.tostring(v)
  else
    error("TFV int expects a canonical decimal string or Int", 2)
  end
  local neg = s_sub(text, 1, 1) == "-"
  local digits = neg and s_sub(text, 2) or text
  if text == "-0" or not is_canonical_nat(digits) or #digits > Tfv.MAX_INT_DIGITS then
    error("TFV int is not canonical or exceeds " .. Tfv.MAX_INT_DIGITS .. " digits", 2)
  end
  return { kind = "int", text = text }
end

function Value.f64(bits)
  if m_type(bits) ~= "integer" then
    error("TFV f64 expects a 64-bit integer bit pattern", 2)
  end
  return { kind = "f64", bits = bits }
end

function Value.from_float(x)
  return Value.f64(Tfv.float_to_bits(x))
end

function Value.bytes(raw)
  if type(raw) ~= "string" then
    error("TFV bytes expects a string", 2)
  end
  return { kind = "bytes", value = raw }
end

function Value.text(s)
  if type(s) ~= "string" or not u_len(s) then
    error("TFV text expects a valid UTF-8 string", 2)
  end
  return { kind = "text", value = s }
end

function Value.list(items)
  if type(items) ~= "table" then
    error("TFV list expects an array table", 2)
  end
  local out = {}
  for i = 1, #items do
    out[i] = items[i]
  end
  return { kind = "list", items = out }
end

function Value.map(entries)
  if type(entries) ~= "table" then
    error("TFV map expects a list of { key, value } pairs", 2)
  end
  local out = {}
  for i = 1, #entries do
    local pair = entries[i]
    local k, v = pair[1], pair[2]
    for j = 1, #out do
      if Tfv.values_equal(out[j][1], k) then
        error("TFV map has duplicate deep-equal key", 2)
      end
    end
    out[#out + 1] = { k, v }
  end
  return { kind = "map", entries = out }
end

--- Looks up a field value on a parsed Record by name, or returns nil.
function Tfv.record_field(record, name)
  if type(record) ~= "table" then
    return nil
  end
  local fmap = rawget(record, "field_map")
  if fmap then
    return fmap[name]
  end
  local fields = rawget(record, "fields")
  if fields then
    for i = 1, #fields do
      if fields[i][1] == name then
        return fields[i][2]
      end
    end
  end
  return nil
end

--- Returns an Int (0..2^64-1) if `val` is a non-negative integer fitting u64,
-- or nil otherwise.
function Tfv.as_u64(val)
  if type(val) ~= "table" or rawget(val, "kind") ~= "int" then
    return nil
  end
  local text = rawget(val, "text")
  if s_sub(text, 1, 1) == "-" or #text > 20 then
    return nil
  end
  if #text == 20 and Canon.byte_less("18446744073709551615", text) then
    return nil
  end
  return Int.parse(text, 20)
end

function Tfv.as_text(val)
  if type(val) == "table" and rawget(val, "kind") == "text" then
    return rawget(val, "value")
  end
  return nil
end

function Tfv.as_bytes(val)
  if type(val) == "table" and rawget(val, "kind") == "bytes" then
    return rawget(val, "value")
  end
  return nil
end

function Tfv.as_list(val)
  if type(val) == "table" and rawget(val, "kind") == "list" then
    return rawget(val, "items")
  end
  return nil
end

-- ---------------------------------------------------------------------------
-- Canonical encoder (TF01 section 2.2, 8.1)
-- ---------------------------------------------------------------------------

local function encode_into(val, out)
  local kind = rawget(val, "kind")
  if kind == "null" then
    out[#out + 1] = "N"
  elseif kind == "bool" then
    out[#out + 1] = rawget(val, "value") and "T" or "F"
  elseif kind == "int" then
    out[#out + 1] = "I" .. rawget(val, "text")
  elseif kind == "f64" then
    out[#out + 1] = s_format("D%016x", rawget(val, "bits"))
  elseif kind == "bytes" then
    out[#out + 1] = "X" .. bytes_to_hex(rawget(val, "value"))
  elseif kind == "text" then
    out[#out + 1] = "S" .. bytes_to_hex(rawget(val, "value"))
  elseif kind == "list" then
    local items = rawget(val, "items")
    out[#out + 1] = "L" .. #items
    for i = 1, #items do
      encode_into(items[i], out)
    end
  elseif kind == "map" then
    local entries = rawget(val, "entries")
    out[#out + 1] = "M" .. #entries
    for i = 1, #entries do
      encode_into(entries[i][1], out)
      encode_into(entries[i][2], out)
    end
  else
    error("unknown TFV value kind: " .. tostring(kind), 2)
  end
end

--- Encodes a Value in canonical single-space-delimited TFV v1 notation.
function Tfv.encode(value)
  local out = {}
  encode_into(value, out)
  return t_concat(out, " ")
end

local function is_valid_id(id)
  return type(id) == "string" and #id > 0 and s_find(id, "^[A-Za-z0-9._/%-]+$") ~= nil
end

local function is_valid_field(name)
  return type(name) == "string" and s_find(name, "^[a-z][a-z0-9_]*$") ~= nil
end

--- Encodes one record line: `<id> R<n> K<field> <value> ...`.
function Tfv.encode_record(record_id, fields)
  if not is_valid_id(record_id) then
    error("bad record id: " .. tostring(record_id), 2)
  end
  local tokens = { record_id, "R" .. #fields }
  local seen = {}
  for i = 1, #fields do
    local name, val = fields[i][1], fields[i][2]
    if not is_valid_field(name) then
      error("bad field name: " .. tostring(name), 2)
    end
    if seen[name] then
      error("duplicate field name: " .. name, 2)
    end
    seen[name] = true
    tokens[#tokens + 1] = "K" .. name
    encode_into(val, tokens)
  end
  return t_concat(tokens, " ")
end

--- Encodes a complete TFV v1 file with trailing newline.
function Tfv.encode_file(records)
  local lines = { Tfv.HEADER }
  local seen = {}
  for i = 1, #records do
    local rec = records[i]
    local id = rawget(rec, "id")
    if seen[id] then
      error("duplicate record id: " .. tostring(id), 2)
    end
    seen[id] = true
    lines[#lines + 1] = Tfv.encode_record(id, rawget(rec, "fields"))
  end
  return t_concat(lines, "\n") .. "\n"
end

-- ---------------------------------------------------------------------------
-- Strict parser (TF01 section 2, 8.1)
-- ---------------------------------------------------------------------------

local Reader = {}
Reader.__index = Reader

function Reader:done()
  return self.pos > #self.tokens
end

function Reader:next_token()
  if self.pos > #self.tokens then
    fail("record ends early")
  end
  local tok = self.tokens[self.pos]
  self.pos = self.pos + 1
  return tok
end

function Reader:container(tag, body, depth)
  if depth + 1 > Tfv.MAX_DEPTH then
    fail("nesting deeper than " .. Tfv.MAX_DEPTH)
  end
  local count = canonical_nat(body)
  -- Never reserve memory or loop beyond remaining tokens (CWE-400).
  local remaining = #self.tokens - self.pos + 1
  if count > remaining then
    fail("record ends early")
  end
  if tag == "L" then
    local items = {}
    for i = 1, count do
      items[i] = self:value(depth + 1)
    end
    return { kind = "list", items = items }
  end
  if count * 2 > remaining then
    fail("record ends early")
  end
  local entries = {}
  for i = 1, count do
    local k = self:value(depth + 1)
    local v = self:value(depth + 1)
    for j = 1, i - 1 do
      if Tfv.values_equal(entries[j][1], k) then
        fail("duplicate map key")
      end
    end
    entries[i] = { k, v }
  end
  return { kind = "map", entries = entries }
end

function Reader:value(depth)
  local tok = self:next_token()
  local tag, body = s_sub(tok, 1, 1), s_sub(tok, 2)
  if tag == "N" then
    if body ~= "" then
      fail("unexpected body in " .. q(tok))
    end
    return { kind = "null" }
  elseif tag == "T" or tag == "F" then
    if body ~= "" then
      fail("unexpected body in " .. q(tok))
    end
    return { kind = "bool", value = (tag == "T") }
  elseif tag == "I" then
    valid_int_body(body)
    return { kind = "int", text = body }
  elseif tag == "D" then
    if #body ~= 16 or not s_find(body, "^[0-9a-f]+$") then
      fail("float needs exactly 16 lowercase hex digits: " .. q(tok))
    end
    return { kind = "f64", bits = tonumber(body, 16) }
  elseif tag == "X" then
    local raw = lower_hex_bytes(body)
    if not raw then
      fail("bytes need even-length lowercase hex: " .. q(tok))
    end
    return { kind = "bytes", value = raw }
  elseif tag == "S" then
    local raw = lower_hex_bytes(body)
    if not raw then
      fail("text needs even-length lowercase hex: " .. q(tok))
    end
    if not u_len(raw) then
      fail("text is not strict UTF-8: " .. q(tok))
    end
    return { kind = "text", value = raw }
  elseif tag == "L" or tag == "M" then
    return self:container(tag, body, depth)
  end
  fail("unknown tag in " .. q(tok))
end

local function parse_record(line)
  if s_find(line, "\r", 1, true) then
    fail("carriage return in a record line")
  end
  local tokens = split(line, " ")
  for _, t in ipairs(tokens) do
    if t == "" then
      fail("leading, trailing or doubled space")
    end
  end
  if #tokens < 2 then
    fail("a record needs an id and R<n>")
  end
  local id = tokens[1]
  if not is_valid_id(id) then
    fail("bad record id " .. q(id))
  end
  if s_sub(tokens[2], 1, 1) ~= "R" then
    fail("expected R<n>, got " .. q(tokens[2]))
  end
  local count = canonical_nat(s_sub(tokens[2], 2))
  if count * 2 > #tokens - 2 then
    fail("record ends early")
  end
  local reader = setmetatable({ tokens = tokens, pos = 3 }, Reader)
  local fields, field_map = {}, {}
  for i = 1, count do
    local key_tok = reader:next_token()
    local name = s_sub(key_tok, 2)
    if s_sub(key_tok, 1, 1) ~= "K" or not is_valid_field(name) then
      fail("bad field key " .. q(key_tok))
    end
    if field_map[name] ~= nil then
      fail("duplicate field " .. q(name))
    end
    local val = reader:value(0)
    fields[i] = { name, val }
    field_map[name] = val
  end
  if not reader:done() then
    fail("trailing tokens after the last field")
  end
  return { id = id, fields = fields, field_map = field_map }
end

local function parse_internal(text, max_input)
  local err_line = 1
  local ok, result = pcall(function()
    if type(text) ~= "string" then
      fail("input must be a string")
    end
    if #text > max_input then
      fail("input of " .. #text .. " bytes exceeds " .. max_input)
    end
    if not u_len(text) then
      fail("document is not valid UTF-8")
    end
    local lines = split(text, "\n")
    if lines[#lines] == "" then
      lines[#lines] = nil -- the final newline is optional
    end
    if #lines == 0 or lines[1] ~= Tfv.HEADER then
      fail("the first line must be exactly " .. q(Tfv.HEADER))
    end
    local records = {}
    local seen_ids = {}
    for n = 2, #lines do
      local line = lines[n]
      if line ~= "" and s_sub(line, 1, 1) ~= "#" then
        err_line = n
        local ok2, rec = pcall(parse_record, line)
        if not ok2 then
          if type(rec) == "table" and rawget(rec, FAIL) then
            fail(rawget(rec, "message"))
          end
          error(rec, 0)
        end
        if seen_ids[rec.id] then
          fail("duplicate record id " .. q(rec.id))
        end
        seen_ids[rec.id] = true
        records[#records + 1] = rec
      end
    end
    return records
  end)
  if ok then
    return result
  end
  if type(result) == "table" and rawget(result, FAIL) then
    return nil, make_error(err_line, rawget(result, "message"))
  end
  error(result, 0)
end

--- Parses a complete TFV v1 document into a list of Records:
-- `{ id = string, fields = { { name, value }, ... }, field_map = { ... } }`.
-- Returns `records` on success, or `nil, TfvError` on rejection.
function Tfv.parse_file(text, opts)
  local max_input = (type(opts) == "table" and rawget(opts, "max_input")) or Tfv.MAX_PARSE_INPUT
  return parse_internal(text, max_input)
end

--- Returns true for a well-formed document, `false, message` otherwise.
-- Preserves VER05o's 1 MiB `Tfv.MAX_INPUT` cap and return signature.
function Tfv.validate(text)
  local records, err = parse_internal(text, Tfv.MAX_INPUT)
  if records ~= nil then
    return true
  end
  return false, "invalid TFV: " .. tostring(err)
end

--- True when `text` is a valid TFV v1 document.
function Tfv.valid(text)
  return (Tfv.validate(text))
end

return Tfv
