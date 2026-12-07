local UIManager = require("ui/uimanager")
local ConfirmBox = require("ui/widget/confirmbox")
local Screen = require("device").screen
local Trapper = require("ui/trapper")
local logger = require("logger")
local T = require("ffi/util").template
local _ = require("gettext+")

local AvailableSourcesListing = require("AvailableSourcesListing")
local Backend = require("Backend")
local Icons = require("Icons")
local ListMarking = require("widgets/ListMarking")
local ListMenuItem = require("widgets/ListMenuItem")
local ListSearch = require("widgets/ListSearch")
local SourceSearch = require("widgets/SourceSearch")
local MenuCustom = require("patch/MenuCustom")
local ErrorDialog = require("ErrorDialog")
local SortChoice = require("widgets/SortChoice")
local SourceRow = require("widgets/SourceRow")
local SourceSettings = require("SourceSettings")
local Testing = require("testing")
local language_label = require("utils/languageLabel")
local langNames = require("utils/languageNames")

--- @class InstalledSourcesListing: { [any]: any }
--- @field installed_sources SourceInformation[]
--- @field on_return_callback fun(): nil
local InstalledSourcesListing = MenuCustom:extend {
  name = "installed_sources_listing",
  is_enable_shortcut = false,
  is_popout = false,
  title = _("Installed sources"),

  installed_sources = nil,
  -- the backend's language table, for the names of the languages
  -- (`LanguageInformation[]`)
  language_table = nil,
  -- the text filter of the list, see `ListSearch`
  search_query = "",
  -- callback to be called when pressing the back button
  on_return_callback = nil,
}

function InstalledSourcesListing:init()
  self.installed_sources = self.installed_sources or {}
  self.marked = {}

  self.width = Screen:getWidth()
  self.height = Screen:getHeight()
  local page = self.page
  MenuCustom.init(self)
  self.page = page

  -- see `ChapterListing` for an explanation on this
  -- FIXME we could refactor this into a single class
  self.paths = { 0 }
end

function InstalledSourcesListing:onClose()
  UIManager:close(self)
  if self.on_return_callback then
    self.on_return_callback()
  end
end

--- The fixed title, or how many sources match while the list is filtered.
function InstalledSourcesListing:titleText()
  if self.search_query ~= "" then
    return _("Search results") .. ": " .. T(_("%1 of %2 sources"), self.shown_count or 0, #self.installed_sources)
  end
  return self.title
end

--- @private
function InstalledSourcesListing:showSearch()
  ListSearch.ask(self, _("Search installed sources"), _("Name, version, language or repository"))
end

function InstalledSourcesListing:titleButtons()
  local right = ListMarking.buttons(self)
  return {
    left = {
      { icon = "appbar.search", callback = function() self:showSearch() end },
      { icon = "plus",         callback = function() self:openAvailableSourcesListing() end },
      { icon = "align.center", callback = function() self:showSortChoice() end },
    },
    right = right,
  }
end

function InstalledSourcesListing:markKey(item)
  return item.source_information and item.source_information.id or nil
end

function InstalledSourcesListing:markAction()
  return { glyph = Icons.FA_TRASH, callback = function() self:removeMarkedSources() end }
end

function InstalledSourcesListing:markGroups()
  local by_code = {}
  for __, language in ipairs(self.language_table or {}) do
    by_code[language.code] = language
  end
  return {
    {
      text = _("Mark by language"),
      values = function(item)
        local names = {}
        for __, code in ipairs(item.source_information.languages or {}) do
          names[#names + 1] = language_label(by_code[code], code)
        end
        if #names == 0 then
          names[1] = _("Unknown language")
        end
        return names
      end,
    },
    {
      text = _("Mark by repository"),
      values = function(item)
        return { item.source_information.source_of_source or _("Unknown") }
      end,
    },
    {
      text = _("Mark with success rate up to … %"),
      hint = _("0 to 100, e.g. 50"),
      -- Sources without recorded requests have no rate and are not marked.
      number = function(item)
        return SourceRow.successPercent(self:scoreOf(item.source_information))
      end,
    },
  }
end

function InstalledSourcesListing:holdMenu(item)
  --- @type SourceInformation
  local source = item.source_information
  if not source then return nil end
  return {
    title = SourceRow.details(source, nil, self:scoreOf(source)),
    rows = {
      { { text = _("Settings"), callback = function() self:openSourceSettings(source) end } },
      { { text = _("Search this source"), callback = function()
        SourceSearch.ask(source.name or source.id, { source.id })
      end } },
      { { text = _("Explore source"), callback = function()
        SourceSearch.run(source.name or source.id, { source.id }, "")
      end } },
      { { text = _("Remove"), callback = function() self:removeSources({ source }) end } },
    },
  }
end

--- Where the chosen order of the installed sources is kept.
local SORTING_SETTING = "rakuyomi_installed_sources_sorting"

--- The orders the installed sources can be listed in, each in both
--- directions; the first one is the default.
local SORTING_ORDERS = {
  { label = _("Name (A–Z)"),                   value = "name" },
  { label = _("Name (Z–A)"),                   value = "name_desc" },
  { label = _("Success rate (lowest first)"),  value = "success" },
  { label = _("Success rate (highest first)"), value = "success_desc" },
  { label = _("Language (A–Z)"),               value = "language" },
  { label = _("Language (Z–A)"),               value = "language_desc" },
}

--- The chosen order; a stored one that no longer exists gives the default.
--- @return string
local function chosenOrder()
  local stored = G_reader_settings:readSetting(SORTING_SETTING)
  for __, option in ipairs(SORTING_ORDERS) do
    if option.value == stored then
      return stored
    end
  end
  return SORTING_ORDERS[1].value
end

--- @private
function InstalledSourcesListing:showSortChoice()
  SortChoice.show {
    title = _("Sort installed sources"),
    options = SORTING_ORDERS,
    current = chosenOrder(),
    on_choose = function(value)
      G_reader_settings:saveSetting(SORTING_SETTING, value)
      self:updateItems()
    end,
  }
end

--- The language a source is sorted by: the first one its row shows.
--- @param source SourceInformation
--- @return string|nil
local function sortLanguage(source)
  local first
  for __, code in ipairs(source.languages or {}) do
    local key = langNames.normalize(code)
    if first == nil or key < first then
      first = key
    end
  end
  return first
end

--- The installed sources in the chosen order. Sources the order knows
--- nothing about (no recorded request, no language) come last in both
--- directions; sources with the same success rate come with more recorded
--- requests first, as their rate is surer. Sources that are still equal
--- are ordered by name, then as the backend listed them.
--- @private
--- @return SourceInformation[]
function InstalledSourcesListing:sortedSources()
  local order = chosenOrder()
  local descending = order:match("_desc$") ~= nil
  local kind = order:gsub("_desc$", "")
  local sources, position, key, requests = {}, {}, {}, {}
  for i, source in ipairs(self.installed_sources) do
    sources[i] = source
    position[source] = i
    if kind == "success" then
      key[source] = SourceRow.successPercent(self:scoreOf(source))
      requests[source] = self:scoreOf(source).requests or 0
    elseif kind == "language" then
      key[source] = sortLanguage(source)
    end
  end

  --- Whether `x` comes before `y` in the chosen direction.
  local function before(x, y)
    if descending then return x > y end
    return x < y
  end

  table.sort(sources, function(a, b)
    if kind ~= "name" then
      local key_a, key_b = key[a], key[b]
      if key_a ~= key_b then
        if key_a == nil or key_b == nil then
          return key_b == nil
        end
        return before(key_a, key_b)
      end
      if requests[a] ~= requests[b] then
        return requests[a] > requests[b]
      end
    end

    local name_a, name_b = a.name:lower(), b.name:lower()
    if name_a ~= name_b then
      if kind == "name" then
        return before(name_a, name_b)
      end
      return name_a < name_b
    end
    return position[a] < position[b]
  end)
  return sources
end

--- The score of a source; one nothing is known about has 0.
--- @return SourceScore
function InstalledSourcesListing:scoreOf(source)
  return (self.scores or {})[source.id] or { requests = 0, failures = 0 }
end

--- Updates the menu item contents with the sources information
--- @private
function InstalledSourcesListing:updateItems(select_number, no_recalculate_dimen)
  if #self.installed_sources > 0 then
    self.item_table = {}
    for __, source in ipairs(self:sortedSources()) do
      local fields = {
        source.name,
        tostring(source.version),
        source.source_of_source or _("Unknown"),
        table.concat(source.languages or {}, ", "),
      }
      if ListSearch.matches(self.search_query, fields) then
        table.insert(self.item_table, SourceRow.item(source, Icons.FA_CHECK, self:scoreOf(source)))
      end
    end
    self.shown_count = #self.item_table
    if #self.item_table == 0 then
      self.item_table = { { text = _("No matching sources found."), dim = true, select_enabled = false } }
    end
  else
    self.item_table = {
      {
        text = _("No installed sources found") .. ". " .. _("Try installing some by tapping") ..
            _("the top-left button to list the available sources."),
        dim = true,
        select_enabled = false,
      }
    }
  end

  MenuCustom.updateItems(self, ListMenuItem, select_number, no_recalculate_dimen)
end

--- @private
function InstalledSourcesListing:openSourceSettings(source)
  SourceSettings:fetchAndShow(source.id, function()
    self:fetchAndShow(self.on_return_callback)
  end)
  UIManager:close(self)
end

--- @private
function InstalledSourcesListing:removeMarkedSources()
  local sources = {}
  for __, source in ipairs(self.installed_sources) do
    if self.marked[source.id] then
      sources[#sources + 1] = source
    end
  end
  self:removeSources(sources)
end

--- Removes sources after a confirmation that names how many library
--- entries come from them.
--- @private
--- @param sources SourceInformation[]
function InstalledSourcesListing:removeSources(sources)
  if #sources == 0 then return end
  local ids = {}
  for __, source in ipairs(sources) do ids[#ids + 1] = source.id end

  local text
  if #sources == 1 then
    text = _("Do you want to remove the") .. " \"" .. sources[1].name .. "\" " .. _("source?")
  else
    text = T(_("Do you want to remove %1 sources?"), #sources)
  end
  local entries = SourceRow.libraryEntries(ids)
  if entries then
    text = text .. "\n\n" .. T(_("Your library has %1 entries from these sources."), entries)
  end

  UIManager:show(ConfirmBox:new {
    text = text,
    ok_text = _("Remove"),
    ok_callback = function()
      local failed = {}
      for __, source in ipairs(sources) do
        local response = Backend.uninstallSource(source.id)
        if response.type == 'ERROR' then
          logger.warn("rakuyomi: removing source failed", source.id, response.message)
          failed[#failed + 1] = source.name .. ": " .. response.message
        end
      end
      ListMarking.unmark(self, ids)

      local response_s = Backend.listInstalledSources()
      if response_s.type == 'SUCCESS' then
        self.installed_sources = response_s.body
      end
      self:refreshTitleBar()
      self:updateItems()

      if #failed > 0 then
        ErrorDialog:show(table.concat(failed, "\n"))
      end
    end
  })
end

--- @private
function InstalledSourcesListing:onReturn()
  table.remove(self.paths)

  self:onClose()
end

--- @private
function InstalledSourcesListing:openAvailableSourcesListing()
  Trapper:wrap(function()
    local onReturnCallback = function()
      self:fetchAndShow(self.on_return_callback)
    end

    AvailableSourcesListing:fetchAndShow(onReturnCallback)

    UIManager:close(self)
  end)
end

--- Fetches and shows the installed sources.
--- @param onReturnCallback fun(): nil
function InstalledSourcesListing:fetchAndShow(onReturnCallback)
  local response = Backend.listInstalledSources()
  if response.type == 'ERROR' then
    ErrorDialog:show(response.message)

    return
  end

  local installed_sources = response.body
  -- Without scores the list still works, every source then shows 0.
  local scores_response = Backend.getSourceScores()
  local scores = scores_response.type == 'SUCCESS' and scores_response.body or {}
  -- Without the language table, languages are shown by their codes.
  local languages_response = Backend.listLanguages()
  local language_table = languages_response.type == 'SUCCESS' and languages_response.body or {}

  local ui = InstalledSourcesListing:new {
    installed_sources = installed_sources,
    scores = scores,
    language_table = language_table,
    on_return_callback = onReturnCallback,
    covers_fullscreen = true, -- hint for UIManager:_repaint()
    page = self.page
  }
  ui.on_return_callback = onReturnCallback
  UIManager:show(ui)

  Testing:emitEvent("installed_sources_listing_shown")
end

return InstalledSourcesListing
