--- Moves local settings whose key or meaning changed to their new key, so the
--- user's choices survive an update.
---
--- The four "recommended reader settings" used to apply the recommendation while
--- the box was *unchecked*. They now apply it while the box is checked, so their
--- stored values are inverted on the way.
local function migrateSettings()
  local renamed = {
    -- old key, new key, invert
    { "rakuyomi_page_margin",     "rakuyomi_rec_no_margin",     true },
    { "rakuyomi_trim_page",       "rakuyomi_rec_trim_page",     true },
    { "rakuyomi_zoom_mode_type",  "rakuyomi_rec_zoom_full",     true },
    { "rakuyomi_zoom_mode_genus", "rakuyomi_rec_zoom_content",  true },
    { "rakuyomi_hide_btn_prev",   "rakuyomi_show_btn_prev",     false },
  }

  for __, entry in ipairs(renamed) do
    local old_key, new_key, invert = entry[1], entry[2], entry[3]
    if G_reader_settings:has(old_key) then
      if not G_reader_settings:has(new_key) then
        local value = G_reader_settings:isTrue(old_key)
        if invert then
          value = not value
        end
        G_reader_settings:saveSetting(new_key, value)
      end
      G_reader_settings:delSetting(old_key)
    end
  end

  -- Opening Rakuyomi on start used to need the separate startrakuyomi plugin,
  -- which sets KOReader's "Start with" to "startrakuyomi". Rakuyomi does it
  -- itself now; "Start with" goes back to the file manager so the old plugin
  -- stays idle until it is removed.
  if G_reader_settings:readSetting("start_with") == "startrakuyomi" then
    G_reader_settings:saveSetting("rakuyomi_open_on_startup", true)
    G_reader_settings:saveSetting("start_with", "filemanager")
  end
end

return migrateSettings
