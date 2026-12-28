-- protocol.lua -- reading the response lines of BVM04h.
--
-- A response is one line of space-separated words:
--
--     ok  <verb> key=value key=value ...
--     err <verb> kind=<kind> [key=value ...] message=<percent-encoded>
--
-- Nothing here talks to a process. These are pure functions from text to
-- tables, and they return `nil, reason` for anything that is not exactly this
-- shape, because a garbled line means the two ends have lost each other.

local protocol = {}

--- The program refuses longer request lines, so there is no point sending one.
protocol.MAX_REQUEST_BYTES = 8192
--- Far above any real response; a longer one is nonsense.
protocol.MAX_RESPONSE_BYTES = 65536

--- Turn `%XX` back into bytes.
function protocol.decode(text)
    return (text:gsub("%%(%x%x)", function(hex)
        return string.char(tonumber(hex, 16))
    end))
end

--- `decode`, for text meant to be shown: a message, a board or capability
--- name. A board is untrusted, and a control character in such text (an
--- escape sequence, a newline) would act on the terminal or forge a log
--- line. Every byte outside printable ASCII becomes `?`, as in the AWK
--- client: in UTF-8, controls also hide in multi-byte forms (U+009B is a
--- one-character CSI to some terminals; U+202E reverses text), and a
--- byte-level filter cannot tell those from harmless letters without a
--- UTF-8 decoder. Returned `string:` values stay as sent.
function protocol.display(text)
    return (protocol.decode(text):gsub("[^\32-\126]", "?"))
end

--- Parse one response line into `{ ok = bool, verb = str, fields = {..} }`.
function protocol.parse(line)
    if #line > protocol.MAX_RESPONSE_BYTES then
        return nil, "response line is too long"
    end
    local status, verb, rest = line:match("^(%l+) ([%l_]+)(.*)$")
    if status ~= "ok" and status ~= "err" then
        return nil, "not an ok or err line"
    end
    if rest ~= "" and rest:sub(1, 1) ~= " " then
        return nil, "malformed verb"
    end
    local fields = {}
    for word in rest:gmatch("[^ ]+") do
        local key, value = word:match("^([%l%d_]+)=(.*)$")
        if not key or fields[key] then
            return nil, "malformed field"
        end
        fields[key] = value
    end
    if status == "err" and not fields.kind then
        return nil, "err line without a kind"
    end
    return { ok = status == "ok", verb = verb, fields = fields }
end

--- Split `a;b;c` or `a,b,c`. An empty string is an empty list.
function protocol.list(text, separator)
    local items = {}
    for item in (text or ""):gmatch("[^" .. separator .. "]+") do
        items[#items + 1] = item
    end
    return items
end

--- A field that must be a non-negative whole number.
function protocol.integer(fields, key)
    local text = fields[key]
    if not text or not text:match("^%d+$") then
        return nil, "field " .. key .. " is not a number"
    end
    return tonumber(text)
end

local NUMERIC = { u8 = true, u16 = true, u32 = true, i16 = true, handle = true }

--- One entry of `returns=` as `{ type = .., value = .. }`.
function protocol.value(word)
    if word == "unit" then
        return { type = "unit" }
    end
    local kind, text = word:match("^([%l%d]+):(.*)$")
    if kind == "bool" and (text == "true" or text == "false") then
        return { type = kind, value = text == "true" }
    elseif NUMERIC[kind] and text:match("^%-?%d+$") then
        return { type = kind, value = tonumber(text) }
    elseif kind == "bytes" and #text % 2 == 0 and not text:find("%X") then
        local bytes = text:gsub("%x%x", function(hex)
            return string.char(tonumber(hex, 16))
        end)
        return { type = kind, value = bytes }
    elseif kind == "string" then
        return { type = kind, value = protocol.decode(text) }
    end
    return nil, "unknown return value " .. word
end

return protocol
