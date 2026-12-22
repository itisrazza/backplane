-- Turns the handbook's chapters into one printed book.
--
-- Pandoc runs with --file-scope, which prefixes every heading's id with its
-- file's name, less its dot: "07-environmentsmd__backing-up".

local LINE_CHARS = 72 -- characters that fit across a table
local GUTTER = 2 -- characters of space between columns
local WORD_SLACK = 1.15 -- room for a word in bold, or with wide letters
local CODE_WIDTH = 1.1 -- the width of a character of code, in characters of text

local chapters = {} -- file stem -> the id of its chapter heading
local in_appendices = false

local function latex(text)
  return pandoc.RawInline("latex", text)
end

local function latex_block(text)
  return pandoc.RawBlock("latex", text)
end

-- LaTeX labels do not take the underscores in Pandoc's prefix.
local function label(stem, anchor)
  return stem .. "--" .. anchor
end

local function name_heading(heading)
  local stem, anchor = heading.identifier:match("^(.-)md__(.*)$")
  if not stem then
    error("heading without a file prefix: " .. heading.identifier)
  end
  heading.identifier = label(stem, anchor)
  if heading.level > 1 then
    return heading
  end
  chapters[stem] = heading.identifier
  if stem:match("^%l%-") and not in_appendices then
    in_appendices = true
    return { latex_block("\\appendix"), heading }
  end
  return heading
end

-- Pandoc has already turned links between files into "#<file>md__<id>", or
-- "#<file>md" for a whole chapter.
local function resolve(target)
  local stem, anchor = target:match("^#(.-)md__(.+)$")
  if stem then
    return label(stem, anchor)
  end
  stem = target:match("^#(.+)md$")
  return chapters[stem] or error("link to something outside the handbook: " .. target)
end

-- On paper a link needs a page number, or its address in a footnote.
local function print_link(link)
  if link.target:match("^https?://") then
    if pandoc.utils.stringify(link) == link.target then
      return latex("\\url{" .. link.target .. "}")
    end
    return { link, latex("\\footnote{\\url{" .. link.target:gsub("([#%%])", "\\%1") .. "}}") }
  end
  local id = resolve(link.target)
  link.target = "#" .. id
  return { link, latex("~(page~\\pageref{" .. id .. "})") }
end

-- A quote opening with a bold "Note:", "Tip:" or "Caution:" is a callout.
local function print_callout(quote)
  local first = quote.content[1]
  local strong = first and first.t == "Para" and first.content[1]
  local kind = strong
    and strong.t == "Strong"
    and pandoc.utils.stringify(strong):match("^(%a+):$")
  if not kind then
    return nil
  end
  first.content:remove(1)
  if first.content[1] and first.content[1].t == "Space" then
    first.content:remove(1)
  end
  local blocks = pandoc.Blocks({ latex_block("\\begin{callout}{" .. kind .. "}") })
  blocks:extend(quote.content)
  blocks:insert(latex_block("\\end{callout}"))
  return blocks
end

local function print_picture(para)
  local image = para.content[1]
  if #para.content ~= 1 or image.t ~= "Image" then
    return nil
  end
  local blocks = pandoc.Inlines({ latex("\\handbookpicture{" .. image.src .. "}{") })
  blocks:extend(image.caption)
  blocks:insert(latex("}"))
  return pandoc.Plain(blocks)
end

local function print_code(block)
  return latex_block("\\begin{Verbatim}\n" .. block.text .. "\n\\end{Verbatim}")
end

-- A cell's width on one line, and that of the longest piece that should not
-- break: a word, or a whole run of code.
local function measure(cell)
  local width, longest = 0, 1
  local function add(text, scale)
    local size = utf8.len(text) * scale
    width = width + size
    longest = math.max(longest, size * WORD_SLACK)
  end
  cell.contents:walk({
    Str = function(str)
      add(str.text, 1)
    end,
    Code = function(code)
      add(code.text, CODE_WIDTH)
    end,
    Space = function()
      width = width + 1
    end,
  })
  return width, longest
end

local function each_cell(tbl, visit)
  local function rows(list)
    for _, row in ipairs(list) do
      for column, cell in ipairs(row.cells) do
        visit(column, measure(cell))
      end
    end
  end
  rows(tbl.head.rows)
  for _, body in ipairs(tbl.bodies) do
    rows(body.body)
  end
end

-- Markdown tables carry no column widths. Columns that fit keep the width
-- they need, and the rest share what is left by how much text they hold.
local function size_columns(tbl)
  local count = #tbl.colspecs
  local widest, longest_word = {}, {}
  for column = 1, count do
    widest[column], longest_word[column] = 1, 1
  end
  each_cell(tbl, function(column, cell_width, cell_longest)
    widest[column] = math.max(widest[column], cell_width, cell_longest)
    longest_word[column] = math.max(longest_word[column], cell_longest)
  end)

  local left = LINE_CHARS - GUTTER * (count - 1)
  local total = 0
  for column = 1, count do
    total = total + widest[column]
  end
  if total <= left then
    return nil
  end

  local width, open = {}, count
  local settled = true
  while settled and open > 0 do
    settled = false
    local share = left / open
    for column = 1, count do
      if not width[column] and widest[column] <= share then
        width[column] = widest[column]
        left, open, settled = left - widest[column], open - 1, true
      end
    end
  end
  local text = 0
  for column = 1, count do
    if not width[column] then
      left = left - longest_word[column]
      text = text + widest[column]
    end
  end
  for column = 1, count do
    if not width[column] then
      width[column] = longest_word[column] + math.max(left, 0) * widest[column] / text
    end
  end

  local sum = GUTTER * (count - 1)
  for column = 1, count do
    sum = sum + width[column]
  end
  for column = 1, count do
    tbl.colspecs[column] = { tbl.colspecs[column][1], (width[column] + 1) / (sum + 1) }
  end
  return tbl
end

-- Markdown tables always have a header row, even when it is empty.
local function tidy_head(tbl)
  local empty = true
  for _, row in ipairs(tbl.head.rows) do
    for _, cell in ipairs(row.cells) do
      empty = empty and #cell.contents == 0
    end
  end
  if empty then
    tbl.head.rows = {}
    return tbl
  end
  for _, row in ipairs(tbl.head.rows) do
    for _, cell in ipairs(row.cells) do
      cell.contents = cell.contents:walk({
        Plain = function(plain)
          return pandoc.Plain({ pandoc.Strong(plain.content) })
        end,
      })
    end
  end
  return tbl
end

return {
  { Header = name_heading },
  {
    Table = function(tbl)
      return tidy_head(size_columns(tbl) or tbl)
    end,
  },
  {
    Link = print_link,
    BlockQuote = print_callout,
    Para = print_picture,
    CodeBlock = print_code,
  },
}
