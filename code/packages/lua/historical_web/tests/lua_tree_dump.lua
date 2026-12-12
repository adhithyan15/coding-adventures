local source_root = assert(os.getenv("HWEB_LUA_SRC"))
package.path = source_root .. "/?.lua;" .. source_root .. "/?/init.lua;" .. package.path
local web = require("coding_adventures.historical_web")

local function hex(value)
  local out = {}
  for i = 1, #value do out[i] = string.format("%02x", string.byte(value, i)) end
  return table.concat(out)
end
local function node_wire(doc, index)
  local node = assert(doc:node_at(index))
  if node.kind == "text" then return "T" .. hex(node.text) .. ";" end
  local attrs = {}
  for i = node.first_attribute_index, node.first_attribute_index + node.attribute_count - 1 do
    local attr = assert(doc:attribute_at(i))
    attrs[#attrs + 1] = hex(attr.name) .. "=" .. (attr.value == nil and "-" or hex(attr.value))
  end
  table.sort(attrs)
  local children, child = {}, node.first_child_index
  while child ~= -1 do
    children[#children + 1] = node_wire(doc, child)
    child = assert(doc:node_at(child)).next_sibling_index
  end
  return "E" .. hex(node.tag) .. "{" .. table.concat(attrs, ",") .. "}[" .. table.concat(children) .. "]"
end

for encoded in io.lines() do
  local source = encoded:gsub("..", function(pair) return string.char(tonumber(pair, 16)) end)
  local doc = web.parse_html_tags_1992(source)
  local roots, root = {}, doc:first_root()
  while root ~= -1 do
    roots[#roots + 1] = node_wire(doc, root)
    root = assert(doc:node_at(root)).next_sibling_index
  end
  io.write(table.concat(roots, ";"), "\n")
end
