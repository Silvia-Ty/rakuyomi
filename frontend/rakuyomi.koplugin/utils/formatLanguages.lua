--- Formats a list of language codes for display. BCP-47 regional variants
--- are normalised to their base ISO 639-1 code before display (e.g.
--- `["en", "zh-Hans", "pt-BR"]` becomes `"en, pt, zh"`). Returns `nil`
--- for an empty list so callers can skip the language suffix entirely.
--- With `max_listed`, more languages than that show only their number
--- ("106 languages").
--- @param languages string[]|nil
--- @param max_listed integer|nil
--- @return string|nil
local T = require("ffi/util").template
local _ = require("gettext+")
local langNames = require("utils/languageNames")
return function(languages, max_listed)
  if not languages or #languages == 0 then
    return nil
  end
  local normalized = {}
  local seen = {}
  for __, lang in ipairs(languages) do
    local key = langNames.normalize(lang)
    if not seen[key] then
      seen[key] = true
      normalized[#normalized + 1] = key
    end
  end
  if max_listed and #normalized > max_listed then
    return T(_("%1 languages"), #normalized)
  end
  table.sort(normalized)
  return table.concat(normalized, ", ")
end
