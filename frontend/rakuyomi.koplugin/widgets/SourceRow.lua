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

--- The success rate of a source in percent; nil while no request of it is
--- recorded.
--- @param score SourceScore|nil
--- @return number|nil
function SourceRow.successPercent(score)
  if not score or (score.requests or 0) == 0 then
    return nil
  end
  return math.floor((score.requests - score.failures) * 100 / score.requests + 0.5)
end

--- The success rate of a source as shown in its row, e.g. "85 % works";
--- nil while no request of it is recorded.
--- @param score SourceScore|nil
--- @return string|nil
function SourceRow.recordText(score)
  local percent = SourceRow.successPercent(score)
  return percent and T(_("%1 % works"), percent) or nil
end

--- The record of a source, one fact per line, for its details.
--- @param score SourceScore|nil
--- @return string
function SourceRow.recordDetails(score)
  score = score or { requests = 0, failures = 0 }
  local lines = {}
  if (score.requests or 0) == 0 then
    lines[#lines + 1] = _("No requests recorded yet.")
  else
    lines[#lines + 1] = T(_("Works: %1 of the last %2 requests (%3 %)"),
      score.requests - score.failures, score.requests, SourceRow.successPercent(score))
    if score.last_success_at then
      lines[#lines + 1] = T(_("Last success: %1"), os.date("%Y-%m-%d %H:%M", score.last_success_at))
    else
      lines[#lines + 1] = _("Not successful once since the record started.")
    end
  end
  if score.last_error and score.failures > 0 then
    local reason = score.last_error
    if #reason > 200 then reason = reason:sub(1, 200) .. "…" end
    lines[#lines + 1] = T(_("Last error: %1"), reason)
  end
  if score.library then
    lines[#lines + 1] = _("A manga of this source is in the library.")
  end
  if score.read then
    lines[#lines + 1] = _("A chapter of this source was read within 7 days.")
  end
  if score.skipped then
    lines[#lines + 1] = _("Skipped by the search over all sources: its last 5 requests failed.")
  end
  lines[#lines + 1] = _("Only real failures count: errors, timeouts and mangas without chapters. A search without results counts as a success.")
  lines[#lines + 1] = _("The search over all sources asks the sources of your library and recently read ones first, then the ones that work more often.")
  return table.concat(lines, "\n")
end

--- @param source SourceInformation
--- @param icon string the status icon in front
--- Builds the row of a source.
--- @param score SourceScore|nil its failure rate is shown on the right when given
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
    mandatory = SourceRow.recordText(score) and (SourceRow.recordText(score) .. "  " .. Icons.INFO) or Icons.INFO,
  }
end

--- The details of a source, for the top of its hold menu.
--- @param source SourceInformation
--- @param status string|nil e.g. "Installable"
--- @param score SourceScore|nil its record is listed when given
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
    lines[#lines + 1] = SourceRow.recordDetails(score)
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
