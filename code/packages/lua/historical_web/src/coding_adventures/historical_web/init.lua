-- Historical Web profiles from HWEB00, expressed as byte-explicit Lua APIs.
-- The archived parser's recovery rules are deliberately small and deterministic.
--
-- The HTTP section never asks Lua to encode a string. A Lua string is already
-- a sequence of bytes, so the wire rules are exact byte predicates and copies.
--
-- HTML has a separate boundary: validate scalar UTF-8 once, then scan syntax
-- with byte cursors because every delimiter in this profile is ASCII. This
-- lets copied Unicode text retain its original UTF-8 representation while
-- keeping cursor advancement and error offsets unambiguous.
--
-- Tree construction uses integer links into local arrays. An explicit stack
-- tracks open containers; per-tag position lists answer nearest-scope queries
-- without rescanning every element. Only a weak-keyed private map can reach
-- the arenas, and all public record reads copy their fields.

local M = {}
local floor = math.floor

local Error = {}
Error.__index = Error
function Error:__tostring()
  return self.message
end

local function fail(kind, offset, message)
  error(setmetatable({ kind = kind, offset = offset, message = message }, Error), 0)
end

local function is_printable_ascii(byte)
  return byte >= 0x21 and byte <= 0x7e
end

function M.encode_http09_request(address)
  if type(address) ~= "string" then
    fail("invalid_address", nil, "HTTP/0.9 address must be a string")
  end
  if #address == 0 then
    fail("invalid_address", nil, "HTTP/0.9 address must not be empty")
  end
  for i = 1, #address do
    if not is_printable_ascii(string.byte(address, i)) then
      fail("invalid_address", i - 1, "HTTP/0.9 address must contain printable ASCII bytes")
    end
  end
  return "GET " .. address .. "\r\n"
end

function M.parse_http09_request(wire)
  if type(wire) ~= "string" then
    fail("invalid_request", nil, "Malformed HTTP/0.9 request")
  end
  local prefix = "GET "
  local checked = math.min(#wire, #prefix)
  for i = 1, checked do
    if string.byte(wire, i) ~= string.byte(prefix, i) then
      fail("invalid_request", i - 1, "Malformed HTTP/0.9 request")
    end
  end
  if #wire < #prefix then
    fail("invalid_request", #wire, "Malformed HTTP/0.9 request")
  end
  if string.byte(wire, #wire) ~= 10 then
    fail("invalid_request", #wire, "Malformed HTTP/0.9 request")
  end
  local last = #wire - 1
  if last >= 1 and string.byte(wire, last) == 13 then
    last = last - 1
  end
  local start = #prefix + 1
  if last < start then
    fail("invalid_request", #prefix, "HTTP/0.9 address must not be empty")
  end
  for i = start, last do
    if not is_printable_ascii(string.byte(wire, i)) then
      fail("invalid_request", i - 1, "HTTP/0.9 address must contain printable ASCII bytes")
    end
  end
  return string.sub(wire, start, last)
end

function M.decode_http09_response(body)
  if type(body) ~= "string" then
    fail("invalid_response", nil, "HTTP/0.9 response must be a string")
  end
  for i = 1, #body do
    if string.byte(body, i) > 0x7f then
      fail("invalid_response", i - 1, "HTTP/0.9 response must contain ASCII bytes")
    end
  end
  return body
end

-- Reject overlong encodings, UTF-16 surrogates, and values above U+10FFFF.
-- On an ill-formed sequence, report its lead byte, not an interior continuation.
local function validate_utf8(source)
  local i, length = 1, #source
  while i <= length do
    local first = string.byte(source, i)
    if first <= 0x7f then
      i = i + 1
    elseif first >= 0xc2 and first <= 0xdf then
      local second = string.byte(source, i + 1)
      if not second or second < 0x80 or second > 0xbf then
        fail("invalid_unicode", i - 1, "HTML input is not valid scalar UTF-8")
      end
      i = i + 2
    elseif first >= 0xe0 and first <= 0xef then
      local second, third = string.byte(source, i + 1, i + 2)
      local second_min, second_max = 0x80, 0xbf
      if first == 0xe0 then second_min = 0xa0 end
      if first == 0xed then second_max = 0x9f end
      if not second or second < second_min or second > second_max
        or not third or third < 0x80 or third > 0xbf then
        fail("invalid_unicode", i - 1, "HTML input is not valid scalar UTF-8")
      end
      i = i + 3
    elseif first >= 0xf0 and first <= 0xf4 then
      local second, third, fourth = string.byte(source, i + 1, i + 3)
      local second_min, second_max = 0x80, 0xbf
      if first == 0xf0 then second_min = 0x90 end
      if first == 0xf4 then second_max = 0x8f end
      if not second or second < second_min or second > second_max
        or not third or third < 0x80 or third > 0xbf
        or not fourth or fourth < 0x80 or fourth > 0xbf then
        fail("invalid_unicode", i - 1, "HTML input is not valid scalar UTF-8")
      end
      i = i + 4
    else
      fail("invalid_unicode", i - 1, "HTML input is not valid scalar UTF-8")
    end
  end
end

local function ascii_lower(value)
  return (string.gsub(value, "[A-Z]", function(c)
    return string.char(string.byte(c) + 32)
  end))
end

local function is_space(byte)
  return byte == 32 or byte == 9 or byte == 10 or byte == 13 or byte == 12
end
local function is_name_start(byte)
  return (byte >= 65 and byte <= 90) or (byte >= 97 and byte <= 122)
end
local function is_name_byte(byte)
  return is_name_start(byte) or (byte >= 48 and byte <= 57) or byte == 45
end

-- Parse only the archived tag grammar. A quote protects `>` but not `<`,
-- matching the historical rules and leaving malformed candidates as text.
local function tag_at(source, start)
  local length = #source
  local cursor = start + 1
  local closing = false
  if string.byte(source, cursor) == 47 then
    closing = true
    cursor = cursor + 1
  end
  if cursor > length or not is_name_start(string.byte(source, cursor)) then return nil end
  local name_start = cursor
  cursor = cursor + 1
  while cursor <= length and is_name_byte(string.byte(source, cursor)) do cursor = cursor + 1 end
  local name = string.sub(source, name_start, cursor - 1)
  local byte = string.byte(source, cursor)
  if not byte or byte == 60 then return nil end
  if byte == 62 then return closing, name, "", cursor + 1 end
  if not is_space(byte) then return nil end
  local attributes_start = cursor
  while cursor <= length do
    byte = string.byte(source, cursor)
    if byte == 62 then
      return closing, name, string.sub(source, attributes_start, cursor - 1), cursor + 1
    end
    if byte == 60 then return nil end
    if byte == 34 or byte == 39 then
      local quote = byte
      cursor = cursor + 1
      while cursor <= length do
        byte = string.byte(source, cursor)
        if byte == quote or byte == 60 then break end
        cursor = cursor + 1
      end
      if cursor > length or string.byte(source, cursor) ~= quote then return nil end
    end
    cursor = cursor + 1
  end
  return nil
end

local function raw_end(source, cursor, name)
  local needle = "</" .. name .. ">"
  local lower_needle = ascii_lower(needle)
  while true do
    local start = string.find(source, "</", cursor, true)
    if not start then return nil end
    local candidate = string.sub(source, start, start + #needle - 1)
    if #candidate == #needle and ascii_lower(candidate) == lower_needle then
      return start, start + #needle
    end
    cursor = start + 2
  end
end

local entities = { ["&lt;"] = "<", ["&gt;"] = ">", ["&amp;"] = "&" }
local function decode_entities(source)
  local out, cursor = {}, 1
  while cursor <= #source do
    local start = string.find(source, "&", cursor, true)
    if not start then
      out[#out + 1] = string.sub(source, cursor)
      break
    end
    out[#out + 1] = string.sub(source, cursor, start - 1)
    local matched = false
    for entity, replacement in pairs(entities) do
      if string.sub(source, start, start + #entity - 1) == entity then
        out[#out + 1] = replacement
        cursor = start + #entity
        matched = true
        break
      end
    end
    if not matched then
      out[#out + 1] = "&"
      cursor = start + 1
    end
  end
  return table.concat(out)
end

local function attribute_at(source, cursor)
  local length = #source
  local first = cursor
  while cursor <= length and is_space(string.byte(source, cursor)) do cursor = cursor + 1 end
  if cursor == first or cursor > length or not is_name_start(string.byte(source, cursor)) then return nil end
  local name_start = cursor
  cursor = cursor + 1
  while cursor <= length and is_name_byte(string.byte(source, cursor)) do cursor = cursor + 1 end
  local name = string.sub(source, name_start, cursor - 1)
  local value_start = cursor
  while cursor <= length and is_space(string.byte(source, cursor)) do cursor = cursor + 1 end
  if cursor > length or string.byte(source, cursor) ~= 61 then return name, nil, value_start end
  cursor = cursor + 1
  while cursor <= length and is_space(string.byte(source, cursor)) do cursor = cursor + 1 end
  if cursor > length then return name, nil, value_start end
  local byte = string.byte(source, cursor)
  if byte == 34 or byte == 39 then
    local quote = byte
    cursor = cursor + 1
    value_start = cursor
    while cursor <= length and string.byte(source, cursor) ~= quote do cursor = cursor + 1 end
    if cursor > length then return name, nil, value_start end
    return name, string.sub(source, value_start, cursor - 1), cursor + 1
  end
  value_start = cursor
  while cursor <= length do
    byte = string.byte(source, cursor)
    if is_space(byte) or byte == 34 or byte == 39 or byte == 61 or byte == 60 or byte == 62 then break end
    cursor = cursor + 1
  end
  if cursor == value_start then return name, nil, value_start end
  return name, string.sub(source, value_start, cursor - 1), cursor
end


local HEADINGS = { h1 = true, h2 = true, h3 = true, h4 = true, h5 = true, h6 = true }
local LISTS = { ul = true, menu = true, dir = true }
local TERMS = { dt = true, dd = true }
local EMPTY = { p = true, isindex = true }
local LITERAL = { xmp = true, listing = true }
local KNOWN = { title = true, address = true, a = true, dl = true, li = true,
  xmp = true, listing = true, plaintext = true, p = true, isindex = true }
for name in pairs(HEADINGS) do KNOWN[name] = true end
for name in pairs(LISTS) do KNOWN[name] = true end
for name in pairs(TERMS) do KNOWN[name] = true end

-- The proxy object itself stores nothing. Arena arrays live only in this
-- module-owned weak map, never on a caller-visible table.
local document_data = setmetatable({}, { __mode = "k" })
local Document = {}
local function clone_node(node)
  local copy = {}
  for key, value in pairs(node) do copy[key] = value end
  return copy
end
local function clone_attribute(attribute)
  return { name = attribute.name, value = attribute.value }
end
function Document:node_count() return #document_data[self].nodes end
function Document:attribute_count() return #document_data[self].attributes end
function Document:root_count() return document_data[self].root_count end
function Document:first_root() return document_data[self].first_root end
function Document:node_at(index)
  local data = document_data[self]
  if type(index) ~= "number" or index ~= floor(index) or index < 0 or index >= #data.nodes then return nil end
  return clone_node(data.nodes[index + 1])
end
function Document:attribute_at(index)
  local data = document_data[self]
  if type(index) ~= "number" or index ~= floor(index) or index < 0 or index >= #data.attributes then return nil end
  return clone_attribute(data.attributes[index + 1])
end
function Document:nodes()
  local result, data = {}, document_data[self]
  for i, node in ipairs(data.nodes) do result[i] = clone_node(node) end
  return result
end
function Document:attributes()
  local result, data = {}, document_data[self]
  for i, attribute in ipairs(data.attributes) do result[i] = clone_attribute(attribute) end
  return result
end
Document.__index = Document
Document.__newindex = function() error("HTML document is immutable", 2) end
Document.__metatable = "HistoricalWeb.HtmlDocument"

local function parse_attributes(source)
  local attrs, present, cursor = {}, {}, 1
  while true do
    local name, value, next_cursor = attribute_at(source, cursor)
    if not name then break end
    name = ascii_lower(name)
    if (name == "href" or name == "name" or name == "type") and not present[name] then
      local decoded = nil
      if value ~= nil then decoded = decode_entities(value) end
      attrs[#attrs + 1] = { name = name, value = decoded, present = value ~= nil }
      present[name] = true
    end
    cursor = next_cursor
  end
  return attrs
end

function M.parse_html_tags_1992(source)
  if type(source) ~= "string" then fail("invalid_unicode", nil, "HTML input must be a UTF-8 string") end
  validate_utf8(source)
  source = string.gsub(source, "\r\n", "\n")

  local nodes, attributes = {}, {}
  local last_child, stack, positions = {}, {}, {}
  local root_count, first_root, last_root = 0, -1, -1
  local pending_text, pending_parent = {}, nil
  local function parent_index()
    return stack[#stack] and stack[#stack].node or -1
  end
  local function append_node(node)
    local index = #nodes
    nodes[#nodes + 1] = node
    local parent = parent_index()
    if parent < 0 then
      root_count = root_count + 1
      if first_root < 0 then first_root = index
      else nodes[last_root + 1].next_sibling_index = index end
      last_root = index
    else
      local p = nodes[parent + 1]
      if p.first_child_index < 0 then p.first_child_index = index
      else nodes[last_child[parent] + 1].next_sibling_index = index end
      last_child[parent] = index
    end
    return index
  end
  local function flush_text()
    if #pending_text == 0 then return end
    local value = table.concat(pending_text)
    pending_text = {}
    local expected_parent = pending_parent
    pending_parent = nil
    if parent_index() ~= expected_parent then
      error("internal text buffer crossed a tree scope", 0)
    end
    append_node({ kind = "text", parent_index = expected_parent, first_child_index = -1,
      next_sibling_index = -1, tag = nil, text = value,
      first_attribute_index = -1, attribute_count = 0 })
  end
  local function append_text(value)
    if value == "" then return end
    local parent = parent_index()
    if pending_parent ~= nil and pending_parent ~= parent then flush_text() end
    if pending_parent == nil then pending_parent = parent end
    pending_text[#pending_text + 1] = value
  end
  local function latest(names)
    local best = -1
    for name in pairs(names) do
      local positions_for_name = positions[name]
      if positions_for_name and positions_for_name[#positions_for_name] and positions_for_name[#positions_for_name] > best then
        best = positions_for_name[#positions_for_name]
      end
    end
    return best >= 0 and best or nil
  end
  local function close_at(slot)
    while #stack >= slot do
      local popped = table.remove(stack)
      local positions_for_name = positions[popped.tag]
      positions_for_name[#positions_for_name] = nil
      if #positions_for_name == 0 then positions[popped.tag] = nil end
    end
  end
  local function latest_scoped(names, boundaries)
    local match, boundary = latest(names), latest(boundaries)
    if match and (not boundary or match > boundary) then return match end
    return nil
  end

  local cursor, length = 1, #source
  while cursor <= length do
    local start = string.find(source, "<", cursor, true)
    if not start then append_text(decode_entities(string.sub(source, cursor))); break end
    if start > cursor then append_text(decode_entities(string.sub(source, cursor, start - 1))) end
    if string.sub(source, start, start + 3) == "<!--" then
      local comment_end = string.find(source, "-->", start + 4, true)
      if not comment_end then break end
      cursor = comment_end + 3
    else
      local closing, name, raw_attributes, after = tag_at(source, start)
      if not name then
        append_text("<")
        cursor = start + 1
      else
        name = ascii_lower(name)
        cursor = after
        if not (closing and EMPTY[name]) and KNOWN[name] then
          local slot
          if closing then slot = latest({ [name] = true })
          elseif name == "li" then slot = latest_scoped({ li = true }, LISTS)
          elseif TERMS[name] then slot = latest_scoped(TERMS, { dl = true })
          elseif HEADINGS[name] then slot = latest(HEADINGS) end
          if not closing or slot ~= nil then flush_text() end
          if slot ~= nil then close_at(slot) end
          if not closing then
            local attr_list = name == "a" and parse_attributes(raw_attributes or "") or {}
            local first_attr = -1
            for _, attr in ipairs(attr_list) do
              if first_attr < 0 then first_attr = #attributes end
              attributes[#attributes + 1] = { name = attr.name, value = attr.value }
            end
            local node_index = append_node({ kind = "element", parent_index = parent_index(),
              first_child_index = -1, next_sibling_index = -1, tag = name, text = nil,
              first_attribute_index = first_attr, attribute_count = #attr_list })
            if not EMPTY[name] then
              stack[#stack + 1] = { tag = name, node = node_index }
              positions[name] = positions[name] or {}
              positions[name][#positions[name] + 1] = #stack
            end
            if name == "plaintext" then
              append_text(string.sub(source, cursor))
              flush_text()
              cursor = length + 1
            elseif LITERAL[name] then
              local raw_start, raw_after = raw_end(source, cursor, name)
              if raw_start then
                append_text(string.sub(source, cursor, raw_start - 1))
                flush_text()
                close_at(#stack)
                cursor = raw_after
              else
                append_text(string.sub(source, cursor))
                flush_text()
                cursor = length + 1
              end
            end
          end
        end
      end
    end
  end
  flush_text()
  local proxy = setmetatable({}, Document)
  document_data[proxy] = { nodes = nodes, attributes = attributes,
    root_count = root_count, first_root = first_root }
  return proxy
end

return M
