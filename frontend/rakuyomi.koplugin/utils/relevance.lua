--- How well a title fits a search, for ordering results by relevance.
--- Both texts are compared in lower case with punctuation as spaces, so
--- "Re:Zero" and "re zero" are the same; for the first two steps spaces do
--- not count either ("Rezero"). The value falls in steps, best first:
---   4..5  the title is the search
---   3..4  the title has every word of the search, or holds the search
---   2..3  the title has some words of the search (more words, higher)
---   1..2  the title is written similarly (fuzzy, see below)
---   0..1  only the description has the search (every word or the whole
---         search: from 0.5, some words: below 0.5), e.g. a second title
---         listed there; known when the source sends it with its results
---         or the details were opened before
---   0     nothing of the search is in the title or the description
--- Within the first two steps a title closer in length to the search is
--- higher, so "Re:Zero" comes before "Re:Zero Ex". The fuzzy step compares
--- pieces of three characters (trigrams) of both texts, which bears
--- typos and different spacing ("rezero").
local Utf8Proc = require("ffi/utf8proc")
---@diagnostic disable-next-line: different-requires
local util = require("util")

--- How similar a title has to be (share of common trigrams) for the
--- fuzzy step.
local FUZZY_THRESHOLD = 0.3

--- Lower case, every character that is not a letter or a digit as a
--- space, spaces collapsed. Bytes of non-ASCII characters count as letters,
--- so titles in other scripts keep their words.
--- @param text string
--- @return string
local function normalize(text)
  local lowered = Utf8Proc.lowercase(util.fixUtf8(text or "", "?"))
  local spaced = lowered:gsub("[%c%p%s]", " ")
  return util.trim((spaced:gsub(" +", " ")))
end

--- @return table<string, boolean>
local function wordSet(text)
  local set = {}
  for word in text:gmatch("%S+") do set[word] = true end
  return set
end

--- @return table<string, integer> trigram -> count
local function trigrams(text)
  local grams = {}
  local padded = "  " .. text .. " "
  for i = 1, #padded - 2 do
    local gram = padded:sub(i, i + 2)
    grams[gram] = (grams[gram] or 0) + 1
  end
  return grams
end

--- Share of common trigrams of two texts (Dice coefficient), 0 to 1.
local function similarity(a, b)
  local grams_a, grams_b = trigrams(a), trigrams(b)
  local common, total = 0, 0
  for gram, count in pairs(grams_a) do
    total = total + count
    common = common + math.min(count, grams_b[gram] or 0)
  end
  for __, count in pairs(grams_b) do total = total + count end
  if total == 0 then return 0 end
  return 2 * common / total
end

local Relevance = {}

--- Prepares a search for `Relevance.of`, once per search.
--- @param query string
--- @return table
function Relevance.query(query)
  local text = normalize(query)
  local words = {}
  for word in text:gmatch("%S+") do words[#words + 1] = word end
  return { text = text, joined = (text:gsub(" ", "")), words = words }
end

--- The step of a search found only in the description, 0 to below 1.
local function inDescription(query, description)
  local text = normalize(description)
  if text == "" then return 0 end
  local words = wordSet(text)
  local found = 0
  for __, word in ipairs(query.words) do
    if words[word] then found = found + 1 end
  end
  if found == #query.words or text:gsub(" ", ""):find(query.joined, 1, true) then
    return 0.99
  end
  return found / #query.words * 0.49
end

--- @param query table from `Relevance.query`
--- @param title string
--- @param description string|nil
--- @return number from 0 (nothing in common) to 5 (the title is the search)
function Relevance.of(query, title, description)
  if query.text == "" then return 0 end
  local text = normalize(title)
  if text == "" then return inDescription(query, description) end
  -- Closer in length is higher, below the next step.
  local closeness = math.min(#query.text, #text) / math.max(#query.text, #text) * 0.99
  -- Spaces do not count either: "Rezero" is "re zero".
  local joined = text:gsub(" ", "")
  if joined == query.joined then return 4 + closeness end

  local title_words = wordSet(text)
  local found = 0
  for __, word in ipairs(query.words) do
    if title_words[word] then found = found + 1 end
  end
  if found == #query.words or joined:find(query.joined, 1, true) then return 3 + closeness end
  if found > 0 then return 2 + found / #query.words * 0.99 end

  local similar = similarity(query.text, text)
  if similar >= FUZZY_THRESHOLD then return 1 + similar * 0.99 end
  return inDescription(query, description)
end

return Relevance
