local starts = {
  ["system-design"] = true,
  ["behavior-across-deployment-modes"] = true,
  ["execution-costs-on-esp32"] = true,
  ["interpreter-profiling-and-optimization"] = true,
  ["related-work"] = true
}

function Header(heading)
  if starts[heading.identifier] then
    return {pandoc.RawBlock("latex", string.char(92) .. "clearpage"), heading}
  end
end
