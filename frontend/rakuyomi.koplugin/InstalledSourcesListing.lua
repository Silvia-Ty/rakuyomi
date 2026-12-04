local UIManager = require("ui/uimanager")
local ButtonDialog = require("ui/widget/buttondialog")
local ConfirmBox = require("ui/widget/confirmbox")
local InputDialog = require("ui/widget/inputdialog")
local Screen = require("device").screen
local Trapper = require("ui/trapper")
local _ = require("gettext+")

local AvailableSourcesListing = require("AvailableSourcesListing")
local Backend = require("Backend")
local Menu = require("widgets/Menu")
local MangaSearchResults = require("MangaSearchResults")
local ErrorDialog = require("ErrorDialog")
local SourceSettings = require("SourceSettings")
local Testing = require("testing")
local format_languages = require("utils/formatLanguages")

--- @class InstalledSourcesListing: { [any]: any }
--- @field installed_sources SourceInformation[]
--- @field on_return_callback fun(): nil
local InstalledSourcesListing = Menu:extend {
  name = "installed_sources_listing",
  is_enable_shortcut = false,
  is_popout = false,
  title = _("Installed sources"),
  with_context_menu = true,

  installed_sources = nil,
  -- callback to be called when pressing the back button
  on_return_callback = nil,
}

function InstalledSourcesListing:init()
  self.installed_sources = self.installed_sources or {}
  self.title_bar_left_icon = "plus"
  self.onLeftButtonTap = function()
    self:openAvailableSourcesListing()
  end

  self.width = Screen:getWidth()
  self.height = Screen:getHeight()
  local page = self.page
  Menu.init(self)
  self.page = page

  -- see `ChapterListing` for an explanation on this
  -- FIXME we could refactor this into a single class
  self.paths = { 0 }

  -- self:updateItems()
end

function InstalledSourcesListing:onClose()
  UIManager:close(self)
  if self.on_return_callback then
    self.on_return_callback()
  end
end

--- Updates the menu item contents with the sources information
--- @private
function InstalledSourcesListing:updateItems()
  if #self.installed_sources > 0 then
    self.item_table = self:generateItemTableFromInstalledSources(self.installed_sources)
    self.multilines_show_more_text = false
    self.items_per_page = nil
    self.single_line = true
  else
    self.item_table = self:generateEmptyViewItemTable()
    self.multilines_show_more_text = true
    self.items_per_page = 1
    self.single_line = false
  end

  Menu.updateItems(self)
end

--- Generates the item table for displaying the search results.
--- @private
--- @param installed_sources SourceInformation[]
--- @return table
function InstalledSourcesListing:generateItemTableFromInstalledSources(installed_sources)
  local item_table = {}
  for __,source_information in ipairs(installed_sources) do
    local languages_text = format_languages(source_information.languages)
    local post_text = source_information.source_of_source and string.sub(source_information.source_of_source, 0, 6) .. "..." or
        _("Unknown")
    if languages_text then
      post_text = languages_text .. " · " .. post_text
    end

    table.insert(item_table, {
      source_information = source_information,
      text = source_information.name .. " (" .. _("version") .. " " .. tostring(source_information.version) .. ")",
      post_text = post_text,
    })
  end

  return item_table
end

--- @private
function InstalledSourcesListing:generateEmptyViewItemTable()
  return {
    {
      text =
          _("No installed sources found") .. ". " .. _("Try installing some by tapping") ..
          _("the top-left button to list the available sources."),
      dim = true,
      select_enabled = false,
    }
  }
end

--- @private
function InstalledSourcesListing:onPrimaryMenuChoice(item)
  --- @type SourceInformation
  local source_information = item.source_information

  local on_return_callback = function()
    self:fetchAndShow(self.on_return_callback)
  end

  SourceSettings:fetchAndShow(source_information.id, on_return_callback)

  UIManager:close(self)
end

--- @private
function InstalledSourcesListing:onContextMenuChoice(item)
  --- @type SourceInformation
  local source_information = item.source_information
  if not source_information then return end

  local dialog
  dialog = ButtonDialog:new {
    title = source_information.name,
    buttons = {
      {
        {
          text = _("Search this source"),
          callback = function()
            UIManager:close(dialog)
            self:showSourceSearch(source_information)
          end,
        },
      },
      {
        {
          text = _("Explore source"),
          callback = function()
            UIManager:close(dialog)
            self:searchSource(source_information, "")
          end,
        },
      },
      {
        {
          text = _("Remove"),
          callback = function()
            UIManager:close(dialog)
            self:confirmRemoveSource(source_information)
          end,
        },
      },
    },
  }
  UIManager:show(dialog)
end

function InstalledSourcesListing:showSourceSearch(source)
  local dialog
  dialog = InputDialog:new {
    title = source.name,
    input_hint = _("Manga title"),
    buttons = {
      {
        {
          text = _("Cancel"),
          id = "close",
          callback = function() UIManager:close(dialog) end,
        },
        {
          text = _("Search"),
          is_enter_default = true,
          callback = function()
            local query = dialog:getInputText():match("^%s*(.-)%s*$")
            UIManager:close(dialog)
            self:searchSource(source, query)
          end,
        },
      },
    },
  }
  UIManager:show(dialog)
  dialog:onShowKeyboard()
end

function InstalledSourcesListing:searchSource(source, query)
  local exclude = {}
  for __, installed_source in ipairs(self.installed_sources) do
    if installed_source.id ~= source.id then
      exclude[#exclude + 1] = installed_source.id
    end
  end

  Trapper:wrap(function()
    MangaSearchResults:searchAndShow(query, exclude, nil, source.name or source.id)
  end)
end

function InstalledSourcesListing:confirmRemoveSource(source_information)
  UIManager:show(ConfirmBox:new {
    text = _("Do you want to remove the") .. " \"" .. source_information.name .. "\" " .. _("source?"),
    ok_text = _("Remove"),
    ok_callback = function()
      local response = Backend.uninstallSource(source_information.id)

      if response.type == 'ERROR' then
        ErrorDialog:show(response.message)

        return
      end

      local response_s = Backend.listInstalledSources()

      if response_s.type == 'ERROR' then
        ErrorDialog:show(response_s.message)

        return
      end

      self.installed_sources = response_s.body

      self:updateItems()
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

  local ui = InstalledSourcesListing:new {
    installed_sources = installed_sources,
    on_return_callback = onReturnCallback,
    covers_fullscreen = true, -- hint for UIManager:_repaint()
    page = self.page
  }
  ui.on_return_callback = onReturnCallback
  UIManager:show(ui)

  Testing:emitEvent("installed_sources_listing_shown")
end

return InstalledSourcesListing
