local UIManager = require("ui/uimanager")
local Screen = require("device").screen
local Trapper = require("ui/trapper")
local logger = require("logger")
local Icons = require("Icons")
local ButtonDialog = require("ui/widget/buttondialog")
local ConfirmBox = require("ui/widget/confirmbox")
local InfoMessage = require("ui/widget/infomessage")
local TextViewer = require("ui/widget/textviewer")
local T = require("ffi/util").template

local Backend = require("Backend")
local ErrorDialog = require("ErrorDialog")
local LoadingDialog = require("LoadingDialog")
local ListMarking = require("widgets/ListMarking")
local ListMenuItem = require("widgets/ListMenuItem")
local MenuCustom = require("patch/MenuCustom")
local SourceRow = require("widgets/SourceRow")
local ListSearch = require("widgets/ListSearch")
local SourceSearch = require("widgets/SourceSearch")
local NetworkMgr = require("ui/network/manager")
local _ = require("gettext+")
local Testing = require("testing")
local CheckboxDialog = require("CheckboxDialog")
local DuplicateRule = require("DuplicateRule")
local LanguageFilterDialog = require("LanguageFilterDialog")
local langNames = require("utils/languageNames")
---@diagnostic disable-next-line: different-requires
local util = require("util")


local version_less = DuplicateRule.versionLess

--- Computes the key of a source list from its URL, mirroring the backend's
--- `source_list_key`. For GitHub URLs the key is `owner/repo`; for any other
--- host it is the domain (with the port stripped).
--- @param url string
--- @return string
local function source_list_key(url)
  local scheme, host, path = url:match("^([%w+.-]+)://([^/]+)(.*)$")
  if not scheme then
    host, path = url:match("^([^/]+)(.*)$")
  end
  if not host then
    host = url
  end
  host = host:gsub(":%d+$", ""):lower()
  if host == "github.com" or host == "raw.githubusercontent.com" then
    local owner, repo = (path or ""):match("^/([^/]+)/([^/]+)")
    if owner and repo then
      return owner .. "/" .. repo
    end
  end
  return host
end

--- Drops entries from a persisted filter selection that no longer exist in
--- the current options (e.g. a source list was removed since the selection
--- was made). Keeping them would count them in the filter badge while being
--- impossible to uncheck in the dialog.
--- @param current string[]
--- @param options { id: string }[]
--- @param transform fun(id: string): string
--- @return string[]
local function sanitize_selection(current, options, transform)
  local valid = {}
  for __, option in ipairs(options) do
    valid[option.id] = true
  end

  local cleaned = {}
  local seen = {}
  for __, id in ipairs(current or {}) do
    local key = transform(id)
    if valid[key] and not seen[key] then
      seen[key] = true
      cleaned[#cleaned + 1] = key
    end
  end
  return cleaned
end

--- Key of a source: the same id may come from several repositories.
--- @param source SourceInformation
--- @return string
local function source_key(source)
  return source.id .. "@" .. (source.source_of_source or "")
end

--- @class AvailableSourcesListing: { [any]: any }
--- @field installed_sources SourceInformation[]
--- @field available_sources SourceInformation[]
--- @field on_return_callback fun(): nil
local AvailableSourcesListing = MenuCustom:extend {
  name = "available_sources_listing",
  is_enable_shortcut = false,
  is_popout = false,
  title = _("Available sources"),

  available_sources = nil,
  installed_sources = nil,
  -- the application settings, used to persist the language filter
  settings = nil,
  -- the backend's language table (`Backend.listLanguages`), for names
  language_table = nil,
  -- selectable languages, built from `available_sources`
  langs = {},
  -- languages selected by the user; empty means no language filter
  langs_selected = {},
  -- selectable repositories, built from `settings.source_lists`
  repos = {},
  -- repositories selected by the user; empty means no repository filter
  repos_selected = {},
  -- selectable content types, built from `available_sources`
  types = {},
  -- content types selected by the user; empty means no type filter
  types_selected = {},
  -- hides the sources the catalog marks as certainly NSFW
  sfw_mode = false,
  -- hides the sources that are already installed
  hide_installed = false,
  search_query = "",
  -- callback to be called when pressing the back button
  on_return_callback = nil,
}

function AvailableSourcesListing:init()
  self.available_sources = self.available_sources or {}
  self.installed_sources = self.installed_sources or {}
  -- Sources marked for installing, by id@repository; kept across filter changes.
  self.marked = {}

  self:extractAvailableLangs()
  self:extractAvailableRepos()
  self:extractAvailableTypes()
  self.langs_selected = sanitize_selection(self.langs_selected, self.langs, function(id) return id end)
  self.repos_selected = sanitize_selection(self.repos_selected, self.repos, function(id) return id end)
  self.types_selected = sanitize_selection(self.types_selected, self.types, function(id) return id end)

  self.width = Screen:getWidth()
  self.height = Screen:getHeight()
  MenuCustom.init(self)
end

function AvailableSourcesListing:onClose()
  if self.preview then
    self.preview = nil
    Backend.discardPreview()
  end
  UIManager:close(self)
  if self.on_return_callback then
    self.on_return_callback()
  end
end

--- Updates the menu item contents with the sources information.
--- @private
function AvailableSourcesListing:updateItems(select_number, no_recalculate_dimen)
  -- Menu:init resets the path stack. Keep the footer's back arrow enabled.
  if #self.paths == 0 then
    self.paths = { 0 }
  end
  if not no_recalculate_dimen or self.item_table ~= self.source_items then
    local available_sources = self:filterAvailableSources()
    local count_changed = self.shown_count ~= #available_sources
    self.shown_count = #available_sources
    if #available_sources > 0 then
      self.item_table = self:generateItemTableFromInstalledAndAvailableSources(self.installed_sources, available_sources)
    else
      self.item_table = self:generateEmptyViewItemTable()
    end
    self.source_items = self.item_table
    no_recalculate_dimen = false
    if count_changed and self.title_bar then
      self:refreshTitleBar()
    end
  end

  MenuCustom.updateItems(self, ListMenuItem, select_number, no_recalculate_dimen)
end

function AvailableSourcesListing:titleButtons()
  local left = { { icon = "appbar.search", callback = function() self:showSearch() end } }
  if self.search_query == "" then
    left[2] = { glyph = Icons.FA_FILTER, count = self:activeFilterCount(), callback = function() self:showFilterMenu() end }
  end
  return { left = left, right = ListMarking.buttons(self) }
end

--- Sources that can be installed or updated can be marked; the same id
--- may come from several repositories, so the key holds both.
function AvailableSourcesListing:markKey(item)
  if not item.callback or not item.source_information then return nil end
  return source_key(item.source_information)
end

function AvailableSourcesListing:markAction()
  return { glyph = Icons.FA_DOWNLOAD, callback = function() self:showMassInstall() end }
end

--- The details of a source with its install or update action; a source that
--- is not installed can also be looked at first.
function AvailableSourcesListing:holdMenu(item)
  local source = item.source_information
  if not source then return nil end
  local rows = {}
  if item.callback then
    rows[#rows + 1] = { { text = item.action_text, callback = item.callback } }
  end
  if not item.installed and not self:installedFromOtherRepo(source) then
    rows[#rows + 1] = { { text = _("Preview"), callback = function() self:previewSource(source, nil) end } }
  end
  return { title = SourceRow.details(source, item.status), rows = rows }
end

local MULTIPLE_CATEGORY = "__multiple"
local UNKNOWN_CATEGORY = "__unknown"

--- Returns the filter categories the backend sorted a source into.
--- @param source SourceInformation
--- @return LanguageCategories
local function categories_of(source)
  return source.language_categories or { languages = {}, multiple = false, unknown = true }
end

--- Returns the name of a language of the backend's language table in the
--- interface language (German or English), followed by its own name when
--- that differs, e.g. "Japanisch · 日本語".
--- @param language LanguageInformation|nil
--- @param code string
--- @return string
local function language_label(language, code)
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

--- Builds the selectable language categories from the categories the
--- backend sorted the available sources into: "Multiple languages" and
--- "Unknown language" first, then every language found, sorted by its
--- displayed name. Script and region variants (`zh-Hant`, `es-419`) are
--- listed indented under their base language when the catalog has it.
--- Every entry shows how many sources it holds.
--- @private
function AvailableSourcesListing:extractAvailableLangs()
  local by_code = {}
  for __, language in ipairs(self.language_table or {}) do
    by_code[language.code] = language
  end

  local counts = {}
  local multiple, unknown = 0, 0
  for __, source in ipairs(self.available_sources) do
    local categories = categories_of(source)
    for __, code in ipairs(categories.languages) do
      counts[code] = (counts[code] or 0) + 1
    end
    if categories.multiple then
      multiple = multiple + 1
    end
    if categories.unknown then
      unknown = unknown + 1
    end
  end

  local names = {}
  local bases = {}
  local variants = {}
  for code in pairs(counts) do
    names[code] = language_label(by_code[code], code)
    local base = by_code[code] and by_code[code].base
    if base and counts[base] then
      variants[base] = variants[base] or {}
      table.insert(variants[base], code)
    else
      table.insert(bases, code)
    end
  end
  local function by_name(a, b)
    if names[a] == names[b] then
      return a < b
    end
    return names[a] < names[b]
  end
  table.sort(bases, by_name)

  self.langs = {}
  if multiple > 0 then
    table.insert(self.langs, { id = MULTIPLE_CATEGORY, name = _("Multiple languages") .. " (" .. multiple .. ")" })
  end
  if unknown > 0 then
    table.insert(self.langs, { id = UNKNOWN_CATEGORY, name = _("Unknown language") .. " (" .. unknown .. ")" })
  end
  for __, code in ipairs(bases) do
    local children = variants[code] or {}
    table.sort(children, by_name)
    table.insert(self.langs, {
      id = code,
      name = names[code] .. " (" .. counts[code] .. ")",
      children = children,
    })
    for __, child in ipairs(children) do
      table.insert(self.langs, { id = child, name = names[child] .. " (" .. counts[child] .. ")", indent = true })
    end
  end
  self.language_names = names
end

--- Builds the list of selectable repositories (source list keys) from the
--- configured source lists in the settings.
--- @private
function AvailableSourcesListing:extractAvailableRepos()
  local repos_list = {}
  for __, list in ipairs(self.settings.source_lists or {}) do
    local repo = source_list_key(list.url)
    if repo ~= "" then
      table.insert(repos_list, repo)
    end
  end

  table.sort(repos_list)

  self.repos = {}
  for __, repo in ipairs(repos_list) do
    table.insert(self.repos, { id = repo, name = repo })
  end
end

local TYPE_NAMES = {
  manga = _("Manga"),
  novel = _("Novel"),
  unknown = _("Unknown type"),
}
local TYPE_ORDER = { "manga", "novel", "unknown" }

--- Returns the content type the backend gave a source.
--- @param source SourceInformation
--- @return string
local function type_of(source)
  return source.content_type or "unknown"
end

--- Builds the list of selectable content types, with the number of sources
--- of each type.
--- @private
function AvailableSourcesListing:extractAvailableTypes()
  local counts = {}
  for __, source in ipairs(self.available_sources) do
    local content_type = type_of(source)
    counts[content_type] = (counts[content_type] or 0) + 1
  end

  self.types = {}
  for __, id in ipairs(TYPE_ORDER) do
    if counts[id] then
      table.insert(self.types, { id = id, name = TYPE_NAMES[id] .. " (" .. counts[id] .. ")" })
    end
  end
end

--- Returns the keys (`id@repository`) of the installed sources.
--- @private
--- @return table<string, boolean>
function AvailableSourcesListing:installedKeys()
  local keys = {}
  for __, src in ipairs(self.installed_sources) do
    keys[src.id .. "@" .. (src.source_of_source or "")] = true
  end
  return keys
end

--- Returns how many filters are active, for the filter button's badge.
--- @private
--- @return integer
function AvailableSourcesListing:activeFilterCount()
  local count = 0
  for __, selected in ipairs({ self.langs_selected, self.repos_selected, self.types_selected }) do
    if #selected > 0 then
      count = count + 1
    end
  end
  if self.sfw_mode then
    count = count + 1
  end
  if self.hide_installed then
    count = count + 1
  end
  return count
end

--- Searches the full catalog while a query is active. Otherwise, filters by
--- the selected languages, repositories and types, the SFW mode and
--- "hide installed".
--- When no language is selected, all sources are shown; otherwise a source
--- is shown when one of its language categories is selected. Repositories
--- and types work the same way: an empty selection keeps every source.
--- @private
--- @return SourceInformation[]
function AvailableSourcesListing:filterAvailableSources()
  if self.search_query ~= "" then
    local results = {}
    for __, source in ipairs(self.available_sources) do
      local fields = {
        source.name,
        tostring(source.version),
        source.source_of_source or _("Unknown"),
        table.concat(source.languages, ", "),
      }
      for __, code in ipairs(categories_of(source).languages) do
        fields[#fields + 1] = self.language_names[code] or code
      end
      if ListSearch.matches(self.search_query, fields) then
        results[#results + 1] = source
      end
    end
    return results
  end

  local langs_set = {}
  for __, lang in ipairs(self.langs_selected) do
    langs_set[lang] = true
  end
  local repos_set = {}
  for __, repo in ipairs(self.repos_selected) do
    repos_set[repo] = true
  end
  local types_set = {}
  for __, content_type in ipairs(self.types_selected) do
    types_set[content_type] = true
  end
  local installed = self.hide_installed and self:installedKeys() or {}

  local filtered = {}
  for __, source_information in ipairs(self.available_sources) do
    -- A source is shown as soon as one of its categories is selected.
    local categories = categories_of(source_information)
    local lang_matches = #self.langs_selected == 0
      or (categories.multiple and langs_set[MULTIPLE_CATEGORY])
      or (categories.unknown and langs_set[UNKNOWN_CATEGORY])
      or false
    for __, code in ipairs(categories.languages) do
      if lang_matches then
        break
      end
      lang_matches = langs_set[code] == true
    end
    local repo = source_information.source_of_source or _("Unknown")
    local repo_matches = #self.repos_selected == 0 or repos_set[repo]
    local type_matches = #self.types_selected == 0 or types_set[type_of(source_information)]
    local sfw_matches = not (self.sfw_mode and source_information.nsfw)
    local installed_matches = not installed[source_information.id .. "@" .. (source_information.source_of_source or "")]
    if lang_matches and repo_matches and type_matches and sfw_matches and installed_matches then
      table.insert(filtered, source_information)
    end
  end

  return filtered
end

--- Opens the language selection dialog and applies the filter. The
--- selection is persisted in the reader settings under the
--- `rakuyomi_langs_selected` key.
--- @private
function AvailableSourcesListing:showSelectLanguage()
  ---@diagnostic disable-next-line: redundant-parameter
  local dialog = LanguageFilterDialog:new {
    title = _("Languages"),
    current = self.langs_selected,
    all_options = self.langs,
    update_callback = function(value)
      self.langs_selected = value
      G_reader_settings:saveSetting("rakuyomi_langs_selected", value)
      self:refreshTitleBar()
      self:updateItems()
    end,
  }

  UIManager:show(dialog)
end

--- Opens the repository selection dialog and applies the filter. The
--- selection is persisted in the reader settings under the
--- `rakuyomi_repos_selected` key.
--- @private
function AvailableSourcesListing:showSelectRepos()
  ---@diagnostic disable-next-line: redundant-parameter
  local dialog = CheckboxDialog:new {
    title = _("Repositories"),
    current = self.repos_selected,
    options = self.repos,
    update_callback = function(value)
      self.repos_selected = value
      G_reader_settings:saveSetting("rakuyomi_repos_selected", value)
      self:refreshTitleBar()
      self:updateItems()
    end,
  }

  UIManager:show(dialog)
end

--- Opens the content type selection dialog and applies the filter. The
--- selection is persisted in the reader settings under the
--- `rakuyomi_types_selected` key.
--- @private
function AvailableSourcesListing:showSelectTypes()
  ---@diagnostic disable-next-line: redundant-parameter
  local dialog = CheckboxDialog:new {
    title = _("Types"),
    current = self.types_selected,
    options = self.types,
    update_callback = function(value)
      self.types_selected = value
      G_reader_settings:saveSetting("rakuyomi_types_selected", value)
      self:refreshTitleBar()
      self:updateItems()
    end,
  }

  UIManager:show(dialog)
end

--- Applies a filter change made in the filter menu and persists it.
--- @private
--- @param key string the field of this listing
--- @param setting string the reader setting
--- @param value any
function AvailableSourcesListing:setFilter(key, setting, value)
  self[key] = value
  G_reader_settings:saveSetting(setting, value)
  self.page = 1
  self:refreshTitleBar()
  self:updateItems()
end

--- Sets every filter back to "show everything".
--- @private
function AvailableSourcesListing:resetFilters()
  self:setFilter("langs_selected", "rakuyomi_langs_selected", {})
  self:setFilter("repos_selected", "rakuyomi_repos_selected", {})
  self:setFilter("types_selected", "rakuyomi_types_selected", {})
  self:setFilter("sfw_mode", "rakuyomi_sfw_mode", false)
  self:setFilter("hide_installed", "rakuyomi_hide_installed", false)
end

--- Opens the filter menu: languages, repositories, types, SFW mode, hide
--- installed and reset.
--- @private
function AvailableSourcesListing:showFilterMenu()
  local menu
  local function count_text(text, selected)
    return #selected > 0 and text .. " (" .. #selected .. ")" or text
  end
  local function check_text(text, on)
    return (on and "\u{2611} " or "\u{2610} ") .. text
  end
  -- Sub-dialogs open after the menu is closed, so they are not covered.
  local function open(action)
    return function()
      UIManager:close(menu)
      action()
    end
  end
  local function toggle(key, setting)
    return function()
      UIManager:close(menu)
      self:setFilter(key, setting, not self[key])
      self:showFilterMenu()
    end
  end

  local buttons = {}
  if #self.langs > 0 then
    table.insert(buttons, { {
      text = count_text(_("Languages"), self.langs_selected),
      callback = open(function() self:showSelectLanguage() end),
    } })
  end
  if #self.repos > 0 then
    table.insert(buttons, { {
      text = count_text(_("Repositories"), self.repos_selected),
      callback = open(function() self:showSelectRepos() end),
    } })
  end
  if #self.types > 0 then
    table.insert(buttons, { {
      text = count_text(_("Types"), self.types_selected),
      callback = open(function() self:showSelectTypes() end),
    } })
  end
  table.insert(buttons, { {
    text = check_text(_("SFW mode"), self.sfw_mode),
    callback = toggle("sfw_mode", "rakuyomi_sfw_mode"),
  } })
  table.insert(buttons, { {
    text = check_text(_("Hide installed"), self.hide_installed),
    callback = toggle("hide_installed", "rakuyomi_hide_installed"),
  } })
  table.insert(buttons, { {
    text = _("Reset filters"),
    enabled = self:activeFilterCount() > 0,
    callback = function()
      UIManager:close(menu)
      self:resetFilters()
      self:showFilterMenu()
    end,
  } })

  menu = ButtonDialog:new {
    title = _("Filters"),
    title_align = "center",
    buttons = buttons,
  }
  UIManager:show(menu)
end

function AvailableSourcesListing:showSearch()
  ListSearch.ask(self, _("Search available sources"), _("Name, version, language or repository"))
end

--- The title: how many sources are shown of the whole catalog, e.g.
--- "412 of 6336 sources".
--- @private
--- @return string
function AvailableSourcesListing:titleText()
  local count = T(_("%1 of %2 sources"), self.shown_count or #self.available_sources, #self.available_sources)
  if self.search_query ~= "" then
    return _("Search results") .. ": " .. count
  end
  return count
end

---@private
---@param source_information SourceInformation
---@param installed_info SourceInformation
function AvailableSourcesListing:makeItem(source_information, installed_info)
  local icon, status, action_text, callback

  if installed_info then
    if version_less(installed_info.version, source_information.version) then
      icon = Icons.FA_ARROW_UP
      status = _("Update available!")
      action_text = _("Update")
    else
      icon = Icons.FA_CHECK
      status = _("Latest version installed")
    end
  else
    icon = Icons.FA_DOWNLOAD
    status = _("Installable")
    action_text = _("Install")
  end
  if action_text then
    callback = function() self:installSource(source_information) end
  end

  local item = SourceRow.item(source_information, icon)
  item.status = status
  item.action_text = action_text
  item.callback = callback
  item.installed = installed_info ~= nil
  return item
end

--- Generates the item table for displaying the search results.
--- @private
--- @param installed_sources SourceInformation[]
--- @param available_sources SourceInformation[]
--- @return table
function AvailableSourcesListing:generateItemTableFromInstalledAndAvailableSources(installed_sources, available_sources)
  --- Map installed by unique key (id@source)
  local installed_sources_by_key = {}
  for __, src in ipairs(installed_sources) do
    local key = src.id .. "@" .. (src.source_of_source or "")
    installed_sources_by_key[key] = src
  end

  local items_installed = {}
  local items_available = {}

  --- Generate two lists: installed-first & available-after
  for __, source_information in ipairs(available_sources) do
    local key = source_information.id .. "@" .. (source_information.source_of_source or "")
    local installed_info = installed_sources_by_key[key]

    local item = self:makeItem(source_information, installed_info)

    if installed_info then
      table.insert(items_installed, item)
    else
      table.insert(items_available, item)
    end
  end

  --- Merge: installed first, available later
  local final = {}
  for __, v in ipairs(items_installed) do table.insert(final, v) end
  for __, v in ipairs(items_available) do table.insert(final, v) end

  return final
end

--- @private
function AvailableSourcesListing:generateEmptyViewItemTable()
  return {
    {
      text = self.search_query ~= "" and _("No matching sources found.")
        or _("No available sources found.") .. " " .. _("Try adding some source lists by looking at our README!"),
      dim = true,
      select_enabled = false,
    }
  }
end

--- @private
function AvailableSourcesListing:onReturn()
  table.remove(self.paths, 1)
  self:onClose()
end

--- Returns the installed source with the same id from another repository,
--- which installing `source_information` would replace.
--- @private
--- @param source_information SourceInformation
--- @return SourceInformation|nil
function AvailableSourcesListing:installedFromOtherRepo(source_information)
  for __, src in ipairs(self.installed_sources) do
    if src.id == source_information.id
      and (src.source_of_source or "") ~= (source_information.source_of_source or "") then
      return src
    end
  end
  return nil
end

--- Installs a source. When the same source id is installed from another
--- repository, installing replaces it: that is confirmed first, with the
--- number of library entries of the source.
--- @private
--- @param source_information SourceInformation
function AvailableSourcesListing:installSource(source_information)
  local replaced = self:installedFromOtherRepo(source_information)
  if not replaced then
    self:installSourceWithLanguages(source_information, nil)
    return
  end

  Trapper:wrap(function()
    local library_response = LoadingDialog:showAndRun(_("Checking library..."), function()
      return Backend.getMangasInLibrary()
    end)
    local entries_text
    if library_response.type == 'SUCCESS' then
      local count = 0
      for __, manga in ipairs(library_response.body) do
        if manga.source and manga.source.id == source_information.id then
          count = count + 1
        end
      end
      entries_text = T(_("Your library has %1 entries from this source. Whether they keep working with the new version depends on the repository."), count)
    else
      entries_text = _("The number of library entries from this source could not be determined.")
    end

    UIManager:show(ConfirmBox:new {
      text = T(_("Replaces \"%1\" from %2 (version %3)."), replaced.name,
        replaced.source_of_source or _("Unknown"), tostring(replaced.version)) .. "\n\n" .. entries_text,
      ok_text = _("Replace"),
      ok_callback = function()
        self:installSourceWithLanguages(source_information, nil)
      end,
    })
  end)
end

--- @private
--- @param source_information SourceInformation
--- @param languages string[]|nil
function AvailableSourcesListing:installSourceWithLanguages(source_information, languages)
  Trapper:wrap(function()
    local response = LoadingDialog:showAndRun(
      _("Installing source..."),
      function() return Backend.installSource(source_information.id, source_information.source_of_source, languages) end
    )

    if response.type == 'ERROR' then
      ErrorDialog:show(response.message)

      return
    end

    if response.body.type == 'selection_required' then
      self:showLanguageSelection(source_information, response.body, function(selected)
        self:installSourceWithLanguages(source_information, selected)
      end)

      return
    end

    self:refreshAfterInstall(source_information)
  end)
end

--- Loads a source that is not installed to look at it: its mangas can be
--- searched, opened and read like those of an installed source. A
--- multi-source keiyoushi APK asks for the languages first.
--- @private
--- @param source_information SourceInformation
--- @param languages string[]|nil
function AvailableSourcesListing:previewSource(source_information, languages)
  Trapper:wrap(function()
    local response = LoadingDialog:showAndRun(
      _("Loading source..."),
      function() return Backend.previewSource(source_information.id, source_information.source_of_source, languages) end
    )

    if response.type == 'ERROR' then
      ErrorDialog:show(response.message)

      return
    end

    if response.body.type == 'selection_required' then
      self:showLanguageSelection(source_information, response.body, function(selected)
        self:previewSource(source_information, selected)
      end)

      return
    end

    self.preview = { source = source_information, source_ids = response.body.source_ids }
    self:showPreviewMenu()
  end)
end

--- What can be done with the source being looked at. The menu comes back
--- after each search until the source is installed or closed.
--- @private
function AvailableSourcesListing:showPreviewMenu()
  local preview = self.preview
  if not preview then return end
  local name = preview.source.name or preview.source.id
  local menu
  local function back()
    self:afterPreviewSearch()
  end
  local function choose(action)
    return function()
      UIManager:close(menu)
      action()
    end
  end
  menu = ButtonDialog:new {
    title = name .. "\n\n" .. _("Not installed. Adding a manga to the library or downloading chapters installs the source."),
    title_align = "center",
    dismissable = false,
    buttons = {
      { { text = _("Search this source"), callback = choose(function()
        SourceSearch.ask(name, preview.source_ids, back)
      end) } },
      { { text = _("Explore source"), callback = choose(function()
        SourceSearch.run(name, preview.source_ids, "", back)
      end) } },
      { { text = _("Install"), callback = choose(function()
        self.preview = nil
        self:installSourceWithLanguages(preview.source, nil)
      end) } },
      { { text = _("Close"), callback = choose(function()
        self.preview = nil
        Backend.discardPreview()
      end) } },
    },
  }
  UIManager:show(menu)
end

--- Back from a search in the source being looked at: when adding to the
--- library or downloading installed it meanwhile, the preview is over.
--- @private
function AvailableSourcesListing:afterPreviewSearch()
  local preview = self.preview
  if not preview then return end
  Trapper:wrap(function()
    local response = Backend.listInstalledSources()
    if response.type == 'SUCCESS' then
      for __, source in ipairs(response.body) do
        if source.id == preview.source_ids[1] then
          self.preview = nil
          self:refreshAfterInstall(preview.source)
          UIManager:show(InfoMessage:new { text = _("The source was installed.") })

          return
        end
      end
    end
    self:showPreviewMenu()
  end)
end

--- Asks which languages of a multi-source keiyoushi APK to load, then
--- hands the selection to `on_selected` (install or preview).
---
--- `outcome.languages` carries the raw identifiers the keiyoushi probe
--- bundled (see `install_source.rs` `bundled_languages` and the
--- `bundled.contains(lang.as_str())` validation). Those exact strings are
--- what the backend expects when we call `Backend.installSource`, so we
--- must keep `id = lang` unchanged — normalising here would have the
--- backend reject e.g. `"en-US"` as not bundled.
---
--- The dialog label, however, is `langNames.nameFor(lang)` which strips
--- BCP-47 subtags. When an APK bundles variants like `en` and `en-US`,
--- both rows would display as `"English"` and become indistinguishable.
--- When two or more raw IDs share a displayed name, we append the raw
--- code in parentheses to disambiguate; unique labels stay clean.
--- @private
--- @param source_information SourceInformation
--- @param outcome InstallOutcomeSelectionRequired
--- @param on_selected fun(languages: string[]) what to do with the chosen languages
function AvailableSourcesListing:showLanguageSelection(source_information, outcome, on_selected)
  -- Names come from the backend's language table, like the language
  -- filter; a code it lacks falls back to its base language, then to the
  -- old name list.
  local by_code = {}
  for __, language in ipairs(self.language_table or {}) do
    by_code[language.code] = language
  end
  local function name_of(lang)
    local language = by_code[lang] or by_code[(lang:match("^([^-_]+)") or lang):lower()]
    if language then
      return language_label(language, lang)
    end
    return langNames.nameFor(lang)
  end

  local name_counts = {}
  for __, lang in ipairs(outcome.languages) do
    local display = name_of(lang)
    name_counts[display] = (name_counts[display] or 0) + 1
  end

  local options = {}
  for __, lang in ipairs(outcome.languages) do
    local display = name_of(lang)
    if name_counts[display] > 1 then
      display = display .. " (" .. lang .. ")"
    end
    table.insert(options, {
      id = lang,
      name = display,
    })
  end
  table.sort(options, function(a, b)
    if a.name == b.name then
      return a.id < b.id
    end
    return a.name < b.name
  end)

  -- Pre-check the language of the tapped entry; fall back to checking
  -- every language when the entry carries none.
  -- Build a normalized lookup of outcome languages so that equivalent
  -- codes from the source metadata (e.g. "en") match raw outcome IDs
  -- with subtags (e.g. "en-US"). We store the raw outcome IDs (not the
  -- source metadata IDs) in `current` because the backend validates
  -- languages by exact string against `bundled.contains()`.
  local outcome_ids = {}
  for __, lang in ipairs(outcome.languages) do
    local key = langNames.normalize(lang)
    outcome_ids[key] = outcome_ids[key] or {}
    table.insert(outcome_ids[key], lang)
  end

  local current = {}
  local current_set = {}
  if source_information.languages then
    for __, lang in ipairs(source_information.languages) do
      for __, outcome_lang in ipairs(outcome_ids[langNames.normalize(lang)] or {}) do
        if not current_set[outcome_lang] then
          current_set[outcome_lang] = true
          table.insert(current, outcome_lang)
        end
      end
    end
  end
  if #current == 0 then
    current = util.tableDeepCopy(outcome.languages)
  end

  local selected = current
  ---@diagnostic disable-next-line: redundant-parameter
  local dialog = CheckboxDialog:new {
    title = _("Select languages to install") .. ": " .. outcome.name,
    current = current,
    options = options,
    update_callback = function(value)
      selected = value
    end,
    dismiss_callback = function()
      if #selected == 0 then
        self:showLanguageSelection(source_information, outcome, on_selected)

        return
      end
      on_selected(selected)
    end,
  }

  UIManager:show(dialog)
end

--- Works out what installing the marked sources does:
--- - a marked update (same id and repository installed, older) is updated;
--- - a source whose id is installed from another repository is skipped;
--- - the same id marked from several repositories: the highest repository
---   in the user's order is installed, the others are skipped;
--- - keiyoushi rows of one package (`<pkg>:<lang>`) become one install,
---   whose languages the server picks with the language filter.
--- @private
--- @return table plan { jobs, skipped_installed, skipped_duplicate, multi_language }
function AvailableSourcesListing:planMassInstall()
  local installed_by_key = {}
  for __, src in ipairs(self.installed_sources) do
    installed_by_key[source_key(src)] = src
  end

  local updates = {}
  local new_sources = {}
  for __, source in ipairs(self.available_sources) do
    local key = source_key(source)
    if self.marked[key] then
      if installed_by_key[key] then
        updates[#updates + 1] = source
      else
        new_sources[#new_sources + 1] = source
      end
    end
  end

  local repo_order = {}
  for __, list in ipairs(self.settings.source_lists or {}) do
    repo_order[#repo_order + 1] = source_list_key(list.url)
  end

  local plan = { jobs = {}, skipped_installed = {}, skipped_duplicate = {}, multi_language = 0 }
  local winners = {}
  for __, source in ipairs(updates) do
    winners[#winners + 1] = { source = source, update = true }
  end
  for __, group in ipairs(DuplicateRule.resolve(new_sources, self.installed_sources, repo_order)) do
    for __, candidate in ipairs(group.candidates) do
      if group.installed then
        plan.skipped_installed[#plan.skipped_installed + 1] = candidate
      elseif candidate == group.winner then
        winners[#winners + 1] = { source = candidate, update = false }
      else
        plan.skipped_duplicate[#plan.skipped_duplicate + 1] = candidate
      end
    end
  end

  -- One install per keiyoushi package and repository.
  local by_package = {}
  for __, winner in ipairs(winners) do
    local source = winner.source
    local pkg = source.id:match("^(.-):[^:]+$")
    local package_key = pkg and (pkg .. "@" .. (source.source_of_source or ""))
    local job = package_key and by_package[package_key]
    if job then
      job.keys[#job.keys + 1] = source_key(source)
    else
      job = {
        source = source,
        name = source.name,
        update = winner.update,
        multi_language = pkg ~= nil,
        keys = { source_key(source) },
      }
      if package_key then
        by_package[package_key] = job
        plan.multi_language = plan.multi_language + 1
      end
      plan.jobs[#plan.jobs + 1] = job
    end
  end
  return plan
end

--- Shows what installing the marked sources will do and asks to start.
--- @private
function AvailableSourcesListing:showMassInstall()
  local plan = self:planMassInstall()
  local updates = 0
  for __, job in ipairs(plan.jobs) do
    if job.update then
      updates = updates + 1
    end
  end
  local anime_response = Backend.getHiddenAnimeCount()
  local anime = anime_response.type == 'SUCCESS' and anime_response.body or 0
  logger.dbg("rakuyomi: mass install plan", #plan.jobs, "jobs,", updates, "updates,",
    #plan.skipped_installed, "installed elsewhere,", #plan.skipped_duplicate, "duplicates,",
    plan.multi_language, "multi-language,", anime, "anime hidden")

  local lines = {
    T(_("%1 sources will be installed, %2 of them updates."), #plan.jobs, updates),
  }
  if #plan.skipped_installed > 0 then
    lines[#lines + 1] = T(_("Skipped: %1 (already installed from another repository)."), #plan.skipped_installed)
  end
  if #plan.skipped_duplicate > 0 then
    lines[#lines + 1] = T(_("Skipped: %1 (the same source from a higher repository is installed)."),
      #plan.skipped_duplicate)
  end
  if plan.multi_language > 0 then
    if #self.langs_selected > 0 then
      lines[#lines + 1] = T(_("%1 packages with several languages: only the languages of the language filter are installed."),
        plan.multi_language)
    else
      lines[#lines + 1] = T(_("%1 packages with several languages: all their languages are installed (no language filter)."),
        plan.multi_language)
    end
  end
  if anime > 0 then
    lines[#lines + 1] = T(_("Hidden anime sources (not supported): %1."), anime)
  end

  if #plan.jobs == 0 then
    UIManager:show(InfoMessage:new { text = table.concat(lines, "\n\n") })
    return
  end

  UIManager:show(ConfirmBox:new {
    text = table.concat(lines, "\n\n"),
    ok_text = _("Install"),
    ok_callback = function()
      self:runMassInstall(plan)
    end,
  })
end

--- Installs the planned sources one after another, without per-source
--- dialogs. A tap on the progress message cancels after the current source.
--- Ends with a report.
--- @private
function AvailableSourcesListing:runMassInstall(plan)
  Trapper:wrap(function()
    local installed, failed = {}, {}
    local skipped_language = {}
    local cancelled = false
    for index, job in ipairs(plan.jobs) do
      local go_on = Trapper:info(T(_("Installing %1 of %2: %3"), index, #plan.jobs, job.name)
        .. "\n\n" .. _("Tap to cancel."))
      if not go_on then
        cancelled = true
        logger.dbg("rakuyomi: mass install cancelled before", index, "of", #plan.jobs)
        break
      end
      local response = Backend.installSource(job.source.id, job.source.source_of_source, nil,
        self.langs_selected or {})
      if response.type == 'ERROR' then
        logger.warn("rakuyomi: mass install failed", job.source.id, job.source.source_of_source, response.message)
        failed[#failed + 1] = job.name .. ": " .. tostring(response.message)
      elseif response.body.type == 'skipped' then
        logger.dbg("rakuyomi: mass install skipped", job.source.id, response.body.reason)
        skipped_language[#skipped_language + 1] = job.name
        for __, key in ipairs(job.keys) do self.marked[key] = nil end
      elseif response.body.type == 'selection_required' then
        -- Not expected with a language filter; reported instead of asking.
        failed[#failed + 1] = job.name .. ": " .. _("language selection required")
      else
        local text = job.name
        if response.body.type == 'installed_languages' then
          text = T(_("%1 (%2 languages)"), job.name, #response.body.languages)
        end
        installed[#installed + 1] = text
        for __, key in ipairs(job.keys) do self.marked[key] = nil end
      end
    end
    Trapper:clear()

    local report = {}
    if cancelled then
      report[#report + 1] = _("Cancelled.") .. "\n"
    end
    local function section(title, entries)
      if #entries > 0 then
        report[#report + 1] = title .. " (" .. #entries .. ")"
        for __, entry in ipairs(entries) do
          report[#report + 1] = "  " .. entry
        end
        report[#report + 1] = ""
      end
    end
    local function names(sources)
      local result = {}
      for __, source in ipairs(sources) do
        result[#result + 1] = source.name .. " (" .. (source.source_of_source or _("Unknown")) .. ")"
      end
      return result
    end
    section(_("Installed"), installed)
    section(_("Failed"), failed)
    section(_("Skipped: no matching language"), skipped_language)
    section(_("Skipped: already installed from another repository"), names(plan.skipped_installed))
    section(_("Skipped: same source from a higher repository"), names(plan.skipped_duplicate))
    -- Skipped sources were looked at: unmark them too.
    for __, source in ipairs(plan.skipped_installed) do self.marked[source_key(source)] = nil end
    for __, source in ipairs(plan.skipped_duplicate) do self.marked[source_key(source)] = nil end

    local installed_sources_response = Backend.listInstalledSources()
    if installed_sources_response.type == 'SUCCESS' then
      self.installed_sources = installed_sources_response.body
    end
    self:refreshTitleBar()
    self:updateItems()

    UIManager:show(TextViewer:new {
      title = _("Install report"),
      text = table.concat(report, "\n"),
    })
  end)
end

--- @private
--- @param source_information SourceInformation
function AvailableSourcesListing:refreshAfterInstall(source_information)
  local installed_sources_response = Backend.listInstalledSources()
  if installed_sources_response.type == 'ERROR' then
    ErrorDialog:show(installed_sources_response.message)

    return
  end

  self.installed_sources = installed_sources_response.body

  Testing:emitEvent("source_installed", {
    source = source_information
  })

  self:updateItems()
end

--- Fetches and shows the available sources. Must be called from a function wrapped with `Trapper:wrap()`.
---
--- When the fetch fails while the device is offline, the WiFi-reconnect
--- dance from `ChapterListing:downloadChapter` (issue #277) is replayed:
--- `NetworkMgr:beforeWifiAction` (which honors the "action when Wi-Fi is
--- off" setting) brings the device back online and the fetch is retried
--- once; the error is only shown when reconnecting fails or the device is
--- already online.
--- @param onReturnCallback any
--- @param retried boolean? whether this call is a retry after a WiFi reconnect
--- @return nil
function AvailableSourcesListing:fetchAndShow(onReturnCallback, retried)
  -- Establish our own Trapper context (mirroring `ChapterListing:downloadChapter`)
  -- so the retry callback from `NetworkMgr:beforeWifiAction` /
  -- `scheduleConnectivityCheck` can re-enter this function asynchronously:
  -- `LoadingDialog:showAndRun` requires a `Trapper:wrap()` context.
  Trapper:wrap(function()
    local installed_sources_response = Backend.listInstalledSources()
    if installed_sources_response.type == 'ERROR' then
      ErrorDialog:show(installed_sources_response.message)

      return
    end

    local installed_sources = installed_sources_response.body

    local available_sources_response = LoadingDialog:showAndRun("Fetching available sources...", function()
      return Backend.listAvailableSources()
    end)

    if available_sources_response.type == 'ERROR' then
      if not NetworkMgr:isConnected() then
        if retried then
          -- The reconnect retry also failed while offline: stop here.
          ErrorDialog:show(available_sources_response.message)

          return
        end

        -- The fetch failed because we're offline. Try to get back online
        -- (honoring the "action when Wi-Fi is off" setting), then retry once.
        local connection_pending = NetworkMgr.pending_connection
        local wifi_enable = NetworkMgr:beforeWifiAction(function()
          self:fetchAndShow(onReturnCallback, true)
        end)

        if wifi_enable == false then
          ErrorDialog:show(available_sources_response.message)
        elseif wifi_enable == nil and connection_pending then
          -- beforeWifiAction dropped our retry callback (EBUSY) because a
          -- previous connection attempt is still ongoing. Queue the retry for
          -- when it finishes instead of silently giving up.
          NetworkMgr:scheduleConnectivityCheck(function()
            self:fetchAndShow(onReturnCallback, true)
          end)
        end

        return
      end

      ErrorDialog:show(available_sources_response.message)

      return
    end

    -- A repository may list the same source twice; show it once.
    local available_sources, merged = DuplicateRule.mergeSameRepo(available_sources_response.body)
    if merged > 0 then
      logger.dbg("rakuyomi: merged", merged, "entries listed twice by their repository")
    end

    local settings_response = Backend.getSettings()
    if settings_response.type == 'ERROR' then
      ErrorDialog:show(settings_response.message)

      return
    end
    local settings = settings_response.body

    -- Names for the language filter; the listing still works without them
    -- (it then shows the language codes).
    local languages_response = Backend.listLanguages()
    local language_table = languages_response.type == 'SUCCESS' and languages_response.body or {}

    local ui = AvailableSourcesListing:new {
      language_table = language_table,
      installed_sources = installed_sources,
      available_sources = available_sources,
      settings = settings,
      langs_selected = G_reader_settings:readSetting("rakuyomi_langs_selected", {}),
      repos_selected = G_reader_settings:readSetting("rakuyomi_repos_selected", {}),
      types_selected = G_reader_settings:readSetting("rakuyomi_types_selected", {}),
      sfw_mode = G_reader_settings:isTrue("rakuyomi_sfw_mode"),
      hide_installed = G_reader_settings:isTrue("rakuyomi_hide_installed"),
      on_return_callback = onReturnCallback,
      covers_fullscreen = true, -- hint for UIManager:_repaint()
    }
    ui.on_return_callback = onReturnCallback
    UIManager:show(ui)

    Testing:emitEvent("available_sources_listing_shown")
  end)
end

return AvailableSourcesListing
