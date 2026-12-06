--- The row and the details of a source, the same in every source list
--- (installed and available sources):
--- first line: status icon · name (version) · languages,
--- second line: the repository (smaller, gray, see `ListMenuItem`),
--- details: everything written out, all languages and the repository.
local _ = require("gettext+")
local T = require("ffi/util").template

local Icons = require("Icons")
local ListStyle = require("widgets/ListStyle")
local format_languages = require("utils/formatLanguages")

local SourceRow = {}

--- The score of a source as shown, e.g. "+1.5", "-0.3", "0".
--- @param score SourceScore|nil
--- @return string
function SourceRow.scoreText(score)
  local value = score and score.score or 0
  if math.abs(value) < 0.05 then
    return "0"
  end
  return string.format("%+.1f", value)
end

--- The parts of the score of a source, one per line, for its details.
--- @param score SourceScore|nil
--- @return string
function SourceRow.scoreDetails(score)
  score = score or { score = 0, empty = 0 }
  local lines = { T(_("Score: %1 (from -3 to +3)"), SourceRow.scoreText(score)) }
  local function part(active, text)
    if active then lines[#lines + 1] = "  " .. text end
  end
  part(score.error, _("Error -1: the last requests failed; off after 3 error-free requests"))
  part(score.timeout, _("Timeout -1: a request ran out of time; off after 3 error-free requests"))
  part((score.empty or 0) < 0, T(_("Finds nothing %1: -0.1 per search without results"),
    string.format("%.1f", score.empty or 0)))
  part(score.library, _("Library +2: a manga of this source is in the library"))
  part(score.details, _("Details +0: details opened within 7 days"))
  part(score.read, _("Read +1: a chapter read within 7 days"))
  if score.skipped then
    lines[#lines + 1] = _("Skipped by the search over all sources.")
  end
  lines[#lines + 1] = _("The search over all sources asks the sources with the highest score first.")
  return table.concat(lines, "\n")
end

--- @param source SourceInformation
--- @param icon string the status icon in front
--- Builds the row of a source.
--- @param score SourceScore|nil shown on the right when given
--- @return table item for a `MenuCustom` list with `ListMenuItem` rows
function SourceRow.item(source, icon, score)
  local first = icon .. "  " .. source.name .. " (" .. _("version") .. " " .. tostring(source.version) .. ")"
  -- Up to `ListStyle.MAX_LISTED_LANGUAGES` listed, above only their number.
  local languages = format_languages(source.languages, ListStyle.MAX_LISTED_LANGUAGES)
  if languages then
    first = first .. " · " .. languages
  end
  return {
    source_information = source,
    text = first,
    second_text = source.source_of_source or _("Unknown"),
    mandatory = score and (SourceRow.scoreText(score) .. "  " .. Icons.INFO) or Icons.INFO,
  }
end

--- The details of a source, for the top of its hold menu.
--- @param source SourceInformation
--- @param status string|nil e.g. "Installable"
--- @param score SourceScore|nil its parts are listed when given
--- @return string
function SourceRow.details(source, status, score)
  local languages = #(source.languages or {}) > 0 and table.concat(source.languages, ", ") or _("Unknown")
  local lines = {
    source.name,
    _("version") .. " " .. tostring(source.version),
    _("Languages") .. ": " .. languages,
    _("Repository") .. ": " .. (source.source_of_source or _("Unknown")),
  }
  if status then
    lines[#lines + 1] = status
  end
  if score then
    lines[#lines + 1] = ""
    lines[#lines + 1] = SourceRow.scoreDetails(score)
  end
  return table.concat(lines, "\n")
end

--- Counts the library entries of the given source ids, for the
--- confirmation before sources are replaced or removed.
--- @param source_ids string[]
--- @return integer|nil count nil when the library could not be read
function SourceRow.libraryEntries(source_ids)
  local Backend = require("Backend")
  local response = Backend.getMangasInLibrary()
  if response.type ~= 'SUCCESS' then
    return nil
  end
  local wanted = {}
  for __, id in ipairs(source_ids) do wanted[id] = true end
  local count = 0
  for __, manga in ipairs(response.body) do
    if manga.source and wanted[manga.source.id] then
      count = count + 1
    end
  end
  return count
end

return SourceRow
