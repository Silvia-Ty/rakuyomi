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

--- @class InstalledSourcesListing: { [any]: any }
--- @field installed_sources SourceInformation[]
--- @field on_return_callback fun(): nil
local InstalledSourcesListing = MenuCustom:extend {
  name = "installed_sources_listing",
  is_enable_shortcut = false,
  is_popout = false,
  title = _("Installed sources"),

  installed_sources = nil,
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

--- The orders the installed sources can be listed in; the first one is the
--- default.
local SORTING_ORDERS = {
  { label = _("Name"),                value = "name" },
  { label = _("Points (best first)"), value = "score" },
  { label = _("Language"),            value = "language" },
}

--- @private
function InstalledSourcesListing:showSortChoice()
  SortChoice.show {
    title = _("Sort installed sources"),
    options = SORTING_ORDERS,
    current = G_reader_settings:readSetting(SORTING_SETTING, SORTING_ORDERS[1].value),
    on_choose = function(value)
      G_reader_settings:saveSetting(SORTING_SETTING, value)
      self:updateItems()
    end,
  }
end

--- The installed sources in the chosen order. Sources that are equal in
--- it are ordered by name, then as the backend listed them.
--- @private
--- @return SourceInformation[]
function InstalledSourcesListing:sortedSources()
  local order = G_reader_settings:readSetting(SORTING_SETTING, SORTING_ORDERS[1].value)
  local sources, position = {}, {}
  for i, source in ipairs(self.installed_sources) do
    sources[i] = source
    position[source] = i
  end

  table.sort(sources, function(a, b)
    if order == "score" then
      local score_a, score_b = self:scoreOf(a).score, self:scoreOf(b).score
      if score_a ~= score_b then
        return score_a > score_b
      end
    elseif order == "language" then
      -- Sources without a language come last.
      local lang_a, lang_b = (a.languages or {})[1], (b.languages or {})[1]
      if lang_a ~= lang_b then
        if lang_a == nil or lang_b == nil then
          return lang_b == nil
        end
        return lang_a < lang_b
      end
    end

    local name_a, name_b = a.name:lower(), b.name:lower()
    if name_a ~= name_b then
      return name_a < name_b
    end
    return position[a] < position[b]
  end)
  return sources
end

--- The score of a source; one nothing is known about has 0.
--- @return SourceScore
function InstalledSourcesListing:scoreOf(source)
  return (self.scores or {})[source.id] or { score = 0, empty = 0 }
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

  local ui = InstalledSourcesListing:new {
    installed_sources = installed_sources,
    scores = scores,
    on_return_callback = onReturnCallback,
    covers_fullscreen = true, -- hint for UIManager:_repaint()
    page = self.page
  }
  ui.on_return_callback = onReturnCallback
  UIManager:show(ui)

  Testing:emitEvent("installed_sources_listing_shown")
end

return InstalledSourcesListing
