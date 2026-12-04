local ButtonDialog = require("ui/widget/buttondialog")
local UIManager = require("ui/uimanager")
local Screen = require("device").screen
local InfoMessage = require("ui/widget/infomessage")
local _ = require("gettext+")
local addToPlaylist = require("handlers/addToPlaylist")
local NetworkMgr = require("ui/network/manager")
local T = require("ffi/util").template

local Backend = require("Backend")
local ErrorDialog = require("ErrorDialog")
local Menu = require("widgets/Menu")
local MenuCustom = require("patch/MenuCustom")
local MenuItem = require("MenuItem")
local MenuItemCover = require("patch/MenuItemCover")
local MenuItemGrid = require("patch/MenuItemGrid")
local Size = require("ui/size")
local LoadingDialog = require("LoadingDialog")
local ChapterListing = require("ChapterListing")
local Testing = require("testing")
local Icons = require("Icons")
local MangaInfoWidget = require("MangaInfoWidget")
local calcLastReadText = require("utils/calcLastReadText")
local Trapper = require("ui/trapper")
local format_languages = require("utils/formatLanguages")

--- @class MangaSearchResults: { [any]: any }
--- @field results Manga[]
--- @field on_return_callback fun(): nil
local MangaSearchResults = MenuCustom:extend {
  name = "manga_search_results",
  is_enable_shortcut = false,
  is_popout = false,
  title = _("Search results..."),
  with_context_menu = true,

  -- list of mangas
  results = nil,
  -- callback to be called when pressing the back button
  on_return_callback = nil,
  -- pagination
  search_text = nil,
  exclude = nil,
  result_page = 1,
  has_next_page = false,
}

function MangaSearchResults:init()
  local results = self.results or {}
  self.title = self.source_name or self.title
  local settings_response = Backend.getSettings()
  self.search_view_mode = (settings_response.type ~= 'ERROR' and settings_response.body.search_view_mode) or "base"
  self.pending_cover_pages = self.pending_cover_pages or {
    [1] = self.search_view_mode == "base" and #results > 0 or nil,
  }

  self.title_bar_left_icon = "column.two"
  self.onLeftButtonTap = function()
    self:cycleViewMode()
  end

  self.width = Screen:getWidth()
  self.height = Screen:getHeight()
  local page = self.page
  Menu.init(self)
  self.page = page

  -- see `ChapterListing` for an explanation on this
  -- FIXME we could refactor this into a single class
  self.paths = { 0 }
  self.results = results
  self:updateItems()
end

function MangaSearchResults:cycleViewMode()
  local modes = { "base", "cover", "grid" }
  local next_mode = "base"
  for i, mode in ipairs(modes) do
    if mode == self.search_view_mode then
      next_mode = modes[(i % #modes) + 1]
      break
    end
  end
  local settings_response = Backend.getSettings()
  if settings_response.type == 'ERROR' then
    ErrorDialog:show(settings_response.message)
    return
  end
  settings_response.body.search_view_mode = next_mode
  local response = Backend.setSettings(settings_response.body)
  if response.type == 'ERROR' then
    ErrorDialog:show(response.message)
    return
  end

  self.search_view_mode = next_mode
  self:updateItems()
  Testing:emitEvent("search_view_mode_changed", { mode = next_mode })
  if next_mode ~= "base" and next(self.pending_cover_pages) and self.search_text and NetworkMgr:isConnected() then
    Trapper:wrap(function() self:loadMissingCovers() end)
  end
end

--- The search endpoint does not download covers in list mode. Reuse it in
--- the new mode and merge only cover paths into the current result set.
function MangaSearchResults:loadMissingCovers()
  local covers = {}
  local error_message
  for page = 1, self.result_page do
    if self.pending_cover_pages[page] then
      local cancel_id = Backend.createCancelId()
      local response, cancelled = LoadingDialog:showAndRun(
        _("Loading covers..."),
        function() return Backend.searchMangas(cancel_id, self.search_text, self.exclude, page) end,
        function() Backend.cancel(cancel_id) end
      )
      if cancelled then break end
      if response.type == 'ERROR' then
        error_message = response.message
        break
      end

      for __, manga in ipairs(response.body[1]) do
        if manga.manga_cover and manga.manga_cover:match("^file://") then
          local source_id = manga.source.id
          covers[source_id] = covers[source_id] or {}
          covers[source_id][manga.id] = manga.manga_cover
        end
      end
      if #response.body[2] == 0 then
        self.pending_cover_pages[page] = nil
      end
    end
  end

  if next(covers) then
    for __, manga in ipairs(self.results) do
      local source_covers = covers[manga.source.id]
      manga.manga_cover = source_covers and source_covers[manga.id] or manga.manga_cover
    end
    self:updateItems()
  end
  if error_message then
    ErrorDialog:show(error_message)
  end
end

function MangaSearchResults:_recalculateDimen(flag)
  if self.search_view_mode ~= "base" then
    MenuCustom._recalculateDimen(self, flag)
    self.page = math.min(self.page, self.page_num)
  else
    Menu._recalculateDimen(self, flag)
    -- Use the native menu's leading widget slot and reserve its width before
    -- KOReader lays out the title and the existing source and status text.
    local size = math.max(1, math.min(Screen:scaleBySize(40), self.item_dimen.h - 2 * self.linesize))
    self.state_w = size + Size.span.horizontal_small
    local first = (self.page - 1) * self.perpage + 1
    for i = first, math.min(first + self.perpage - 1, #self.item_table) do
      local item = self.item_table[i]
      if item.info_callback then
        item.state = MenuItem.newActionButton(Icons.INFO, size, self.show_parent, item.info_callback)
      end
    end
  end
end

function MangaSearchResults:onClose()
  UIManager:close(self)
  if self.on_return_callback then
    self.on_return_callback()
  end
end

--- Updates the menu item contents with the manga information
--- @private
function MangaSearchResults:updateItems()
  self.item_table = self:generateItemTableFromSearchResults(self.results)

  if #self.item_table > 0 then
    self.multilines_show_more_text = false
    self.single_line = true
    self.items_per_page = nil
  else
    self.multilines_show_more_text = true
    self.single_line = false
    self.items_per_page = 1
  end

  local mode = self.search_view_mode
  local MenuItemChoice = MenuItemCover
  if mode == "grid" then
    MenuItemChoice = MenuItemGrid
    self.grid_columns = G_reader_settings:readSetting("rakuyomi_grid_columns") or 3
  else
    self.grid_columns = nil
  end

  if mode ~= "base" then
    self.state_w = nil
    MenuCustom.updateItems(self, MenuItemChoice)
  else
    Menu.updateItems(self)
  end
end

--- Generates the item table for displaying the search results.
--- @private
--- @param results Manga[]
--- @return table
function MangaSearchResults:generateItemTableFromSearchResults(results)
  local item_table = {}
  local is_cover = self.search_view_mode == "cover"

  for __, manga in ipairs(results) do
    local mandatory_parts = {}
    if manga.last_read then
      table.insert(mandatory_parts, calcLastReadText(manga.last_read) .. " ")
    end

    if manga.unread_chapters_count ~= nil and manga.unread_chapters_count > 0 then
      table.insert(mandatory_parts, Icons.FA_BELL .. manga.unread_chapters_count)
    end

    if manga.in_library then
      table.insert(mandatory_parts, Icons.COD_LIBRARY)
    end

    local mandatory = table.concat(mandatory_parts)

    local source_text = manga.source.name or manga.source.id
    local languages_text = format_languages(manga.source.languages)
    if languages_text then
      source_text = source_text and source_text .. " (" .. languages_text .. ")" or languages_text
    end

    table.insert(item_table, {
      manga = manga,
      text = manga.title,
      source_text = source_text,
      post_text = is_cover and mandatory or source_text,
      manga_cover = self.search_view_mode ~= "base" and manga.manga_cover or nil,
      mandatory = is_cover and Icons.FA_ELLIPSIS_VERTICAL or mandatory,
      info_callback = function() self:showMangaDetails(manga) end,
    })
  end

  if self.has_next_page then
    table.insert(item_table, {
      text = "(" .. _("Next page") .. " " .. (self.result_page + 1) .. ")",
      manga = {
        callback = function()
          self:loadNextPage()
        end,
      },
      bold = true
    })
  end
  if #item_table == 0 and self.source_name then
    item_table[1] = {
      text = _("No titles found."),
      dim = true,
      select_enabled = false,
    }
  end

  return item_table
end

--- @private
function MangaSearchResults:onReturn()
  table.remove(self.paths)

  self:onClose()
end

--- @param errors SearchError[]
local function formatSearchErrors(errors)
  if not errors or #errors == 0 then
    return _("No errors")
  end

  local max_items = 5
  local lines = {}

  for i = 1, math.min(#errors, max_items) do
    local err = errors[i]
    table.insert(lines, string.format(
      "%s | %s",
      err.source_id,
      err.reason
    ))
  end

  if #errors > max_items then
    table.insert(lines, string.format(_("… and %d more errors"), #errors - max_items))
  end

  return table.concat(lines, "\n")
end

local function searchMessage(search_text, source_name)
  if search_text == "" then
    return source_name and T(_("Exploring %1..."), source_name) or _("Exploring sources...")
  end
  return _("Searching for") .. " \"" .. search_text .. "\""
end

--- Searches for mangas and shows the results.
--- @param search_text string The text to be searched for.
--- @param exclude string[]|nil
--- @param onReturnCallback any
--- @param source_name string|nil
--- @return boolean
function MangaSearchResults:searchAndShow(search_text, exclude, onReturnCallback, source_name)
  local cancel_id = Backend.createCancelId()
  local response, cancelled = LoadingDialog:showAndRun(
    searchMessage(search_text, source_name),
    function() return Backend.searchMangas(cancel_id, search_text, exclude) end,
    function()
      Backend.cancel(cancel_id)
      local cancelledMessage = InfoMessage:new {
        text = _("Search cancelled."),
      }
      UIManager:show(cancelledMessage)
    end
  )

  if cancelled then
    return false
  end

  if response.type == 'ERROR' then
    ErrorDialog:show(response.message)

    return false
  end

  local results = response.body[1]
  local has_next_page = response.body[3] == true

  local ui = MangaSearchResults:new {
    results = results,
    search_text = search_text,
    source_name = source_name,
    exclude = exclude,
    result_page = 1,
    has_next_page = has_next_page,
    on_return_callback = onReturnCallback,
    covers_fullscreen = true, -- hint for UIManager:_repaint()
    page = self.page
  }
  ui.on_return_callback = onReturnCallback
  UIManager:show(ui)
  if #response.body[2] > 0 then
    UIManager:show(InfoMessage:new {
      text = formatSearchErrors(response.body[2])
    })
  end


  Testing:emitEvent("manga_search_results_shown")

  return true
end

--- Loads the next page of search results.
--- @private
function MangaSearchResults:loadNextPage()
  Trapper:wrap(function()
    local search_text = self.search_text
    if not search_text then
      return
    end

    local cancel_id = Backend.createCancelId()
    local next_page = self.result_page + 1
    local response, cancelled = LoadingDialog:showAndRun(
      searchMessage(search_text, self.source_name),
      function() return Backend.searchMangas(cancel_id, search_text, self.exclude, next_page) end,
      function()
        Backend.cancel(cancel_id)

        local cancelledMessage = InfoMessage:new {
          text = _("Search cancelled."),
        }
        UIManager:show(cancelledMessage)
      end
    )

    if cancelled then
      return
    end

    if response.type == 'ERROR' then
      ErrorDialog:show(response.message)
      return
    end

    local results = response.body[1]
    self.has_next_page = response.body[3] == true

    for __, manga in ipairs(results) do
      table.insert(self.results, manga)
    end
    if self.search_view_mode == "base" and #results > 0 then
      self.pending_cover_pages[next_page] = true
    end
    self.result_page = next_page
    self:updateItems()

    if #response.body[2] > 0 then
      UIManager:show(InfoMessage:new {
        text = formatSearchErrors(response.body[2])
      })
    end

    Testing:emitEvent("manga_search_results_shown")
  end)
end

function MangaSearchResults:showMangaDetails(manga)
  Trapper:wrap(function()
    MangaInfoWidget:fetchAndShow(manga, nil, true)
  end)
end

function MangaSearchResults:onMenuSelect(item, pos)
  if self.search_view_mode == "grid" and item.info_callback then
    -- Grid tiles have their own context button. All remaining space opens chapters.
    return self:onPrimaryMenuChoice(item)
  end
  return Menu.onMenuSelect(self, item, pos)
end

--- @private
function MangaSearchResults:onPrimaryMenuChoice(item)
  if item.manga and item.manga.callback then
    item.manga.callback()
    return
  end

  Trapper:wrap(function()
    --- @type Manga
    local manga = item.manga

    local onReturnCallback = function()
      local ui = MangaSearchResults:new {
        results = self.results,
        search_text = self.search_text,
        source_name = self.source_name,
        exclude = self.exclude,
        result_page = self.result_page,
        has_next_page = self.has_next_page,
        pending_cover_pages = self.pending_cover_pages,
        on_return_callback = self.on_return_callback,
        covers_fullscreen = true, -- hint for UIManager:_repaint()
        page = self.page
      }
      ui.on_return_callback = self.on_return_callback
      UIManager:show(ui)
    end

    if ChapterListing:fetchAndShow(manga, onReturnCallback) then
      UIManager:close(self)
    end
  end)
end

--- @private
function MangaSearchResults:onContextMenuChoice(item)
  if not item.manga then return end
  if item.manga.callback then
    item.manga.callback()
    return
  end

  --- @type Manga
  local manga = item.manga

  local dialog
  local buttons = {
    {
      {
        text_func = function()
          if manga.in_library then
            return Icons.FA_BELL .. " " .. _("Remove from Library")
          end

          return Icons.FA_BELL .. " " .. _("Add to Library")
        end,
        callback = function()
          UIManager:close(dialog)

          Trapper:wrap(function()
            --- @type ErrorResponse
            local err
            if manga.in_library then
              err = Backend.removeMangaFromLibrary(manga.source.id, manga.id)
            else
              err = Backend.addMangaToLibrary(manga.source.id, manga.id)
            end

            if err.type == 'ERROR' then
              ErrorDialog:show(err.message)

              return
            end

            local added = manga.in_library
            manga.in_library = not added

            if manga.in_library and Backend.getSettings().body.library_view_mode ~= 'base' then
              if NetworkMgr:isConnected() then
                local cancel_id = Backend.createCancelId()
                local response, cancelled = LoadingDialog:showAndRun(
                  _("Refreshing details..."),
                  function() return Backend.refreshMangaDetails(cancel_id, manga.source.id, manga.id) end,
                  function()
                    Backend.cancel(cancel_id)

                    local cancelledMessage = InfoMessage:new {
                      text = _("Refresh details cancelled."),
                    }
                    UIManager:show(cancelledMessage)
                  end
                )

                if cancelled then
                  return false
                end

                if response.type == 'ERROR' then
                  ErrorDialog:show(response.message)

                  return false
                end
              end
            end

            self:updateItems()

            Testing:emitEvent(added and "manga_removed_from_library" or "manga_added_to_library", {
              source_id = manga.source.id,
              manga_id = manga.id,
            })
          end)
        end
      },
    },
    {
      {
        text = Icons.FA_PLUS .. " " .. _("Add to Playlist"),
        callback = function()
          UIManager:close(dialog)
          addToPlaylist(manga)
        end
      }
    },
    {
      {
        text = Icons.INFO .. " " .. _("Details"),
        callback = function()
          UIManager:close(dialog)
          self:showMangaDetails(manga)
        end
      }
    },
  }

  dialog = ButtonDialog:new {
    buttons = buttons,
  }

  UIManager:show(dialog)
end

return MangaSearchResults
