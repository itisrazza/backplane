-- Fits a handbook chapter to the website. The PDF has its own filter, in
-- docs/handbook/pdf.

local function web_link(link)
  if link.target:match("^%a+:") then
    return nil
  end
  link.target = link.target:gsub("^%w+%-(.-)%.md", "%1.html")
  return link
end

-- A quote opening with a bold "Note:", "Tip:" or "Caution:" is a callout.
local function callout(quote)
  local first = quote.content[1]
  local strong = first and first.t == "Para" and first.content[1]
  local kind = strong
    and strong.t == "Strong"
    and pandoc.utils.stringify(strong):match("^(%a+):$")
  if not kind then
    return nil
  end
  first.content[1] = pandoc.Strong(kind)
  return pandoc.Div(quote.content, { class = "callout " .. kind:lower(), role = "note" })
end

local function scrolling_table(tbl)
  local empty = pandoc.utils.stringify(pandoc.Table(
    { long = {} }, tbl.colspecs, tbl.head, {}, pandoc.TableFoot()
  )) == ""
  if empty then
    tbl.head.rows = {}
  end
  return pandoc.Div(tbl, { class = "scroll" })
end

return { { Link = web_link, BlockQuote = callout, Table = scrolling_table } }
