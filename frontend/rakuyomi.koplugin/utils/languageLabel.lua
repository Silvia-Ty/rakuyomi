--- The name of a language of the backend's language table, the same in
--- every list: in the interface language (German or English), followed by
--- its own name when that differs, e.g. "Japanisch · 日本語". A code the
--- table does not know is shown as it is.
--- @param language LanguageInformation|nil
--- @param code string
--- @return string
return function(language, code)
  if not language then
    return code
  end
  local ui_language = G_reader_settings:readSetting("language") or "en"
  local name = language.en
  if ui_language:sub(1, 2) == "de" and language.de then
    name = language.de
  end
  if language.native and language.native ~= name then
    return name .. " · " .. language.native
  end
  return name
end
