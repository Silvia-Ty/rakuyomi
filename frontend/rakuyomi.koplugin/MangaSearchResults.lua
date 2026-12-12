local UIManager = require("ui/uimanager")
local ErrorText = require("utils/errorText")
local Screen = require("device").screen
local InfoMessage = require("ui/widget/infomessage")
local _ = require("gettext+")
local addToPlaylist = require("handlers/addToPlaylist")
local NetworkMgr = require("ui/network/manager")
local T = require("ffi/util").template

local Backend = require("Backend")
local ErrorDialog = require("ErrorDialog")
local MenuCustom = require("patch/MenuCustom")
local MenuItemCover = require("patch/MenuItemCover")
local MenuItemGrid = require("patch/MenuItemGrid")
local ListMenuItem = require("widgets/ListMenuItem")
local RefreshTimer = require("widgets/RefreshTimer")
local HoldMenu = require("widgets/HoldMenu")
local LoadingDialog = require("LoadingDialog")
local ChapterListing = require("ChapterListing")
local SearchJob = require("jobs/SearchJob")
local Testing = require("testing")
local Icons = require("Icons")
local MangaInfoWidget = require("MangaInfoWidget")
local calcLastReadText = require("utils/calcLastReadText")
local Trapper = require("ui/trapper")
local format_languages = require("utils/formatLanguages")
local SourceSearch = require("widgets/SourceSearch")
local SortChoice = require("widgets/SortChoice")
local SourceFavorite = require("widgets/SourceFavorite")
local SourceRemoval = require("widgets/SourceRemoval")
local Relevance = require("utils/relevance")

--- How often a running search is asked for new hits (and the list redrawn).
local REFRESH_INTERVAL_SECONDS = 2.5

local formatSearchErrors

--- The orders of the results, as the sort button offers them; the button
--- shows the glyph of the chosen one.
local SORT_ORDERS = {
  { value = "arrival",   label = _("Arrival"),      glyph = Icons.FA_SORT_ARRIVAL },
  { value = "relevance", label = _("Relevance"),    glyph = Icons.FA_BULLSEYE },
  { value = "score",     label = _("Source"), glyph = Icons.FA_SORT_SCORE },
  { value = "az",        label = _("A–Z"),          glyph = Icons.FA_SORT_ALPHA },
}

--- @return string the glyph of an order
local function sortGlyph(value)
  for __, order in ipairs(SORT_ORDERS) do
    if order.value == value then return order.glyph end
  end
  return SORT_ORDERS[1].glyph
end

--- The results of a search, shown while the search is still running: hits
--- are appended in the order they arrive, the title shows the progress.
--- Closing the list (back) cancels and deletes the search; opening a hit
--- does not, the list comes back with the search still running.
--- @class MangaSearchResults: { [any]: any }
--- @field results Manga[]
--- @field on_return_callback fun(): nil
local MangaSearchResults = MenuCustom:extend {
  name = "manga_search_results",
  is_enable_shortcut = false,
  is_popout = false,
  title = _("Search results..."),
  with_context_menu = true,

  -- list of mangas, in arrival order
  results = nil,
  -- callback to be called when pressing the back button
  on_return_callback = nil,
  -- the search
  search_text = nil,
  exclude = nil,
  only = nil,
  result_page = 1,
  --- @type SearchJob|nil
  job = nil,
  --- @type SearchProgress|nil the last progress of `job`
  progress = nil,
  -- errors of the searches before `job` ("Load more")
  prior_errors = nil,
  -- sources skipped by the searches before `job` and not searched since
  prior_skipped = nil,
  -- order of the shown results, also while the search runs (new hits are
  -- sorted in): "arrival", "relevance" (how well the title fits the
  -- search, see `utils/relevance`), "score" (rank of the source, best
  -- first) or "az"; kept for the next searches of the open list
  sort_mode = "arrival",
  -- the source records of the "score" order, by source id
  source_scores = nil,
  -- the sources removed from the list (`removeSource`), as a set of ids:
  -- their hits are dropped, also those the running search still brings
  removed_source_ids = nil,
}

function MangaSearchResults:init()
  self.results = self.results or {}
  self.prior_errors = self.prior_errors or {}
  self.prior_skipped = self.prior_skipped or {}
  self.removed_source_ids = self.removed_source_ids or {}
  local settings_response = Backend.getSettings()
  self.search_view_mode = (settings_response.type ~= 'ERROR' and settings_response.body.search_view_mode) or "base"

  self.width = Screen:getWidth()
  self.height = Screen:getHeight()
  local page = self.page
  MenuCustom.init(self)
  self.page = page

  -- see `ChapterListing` for an explanation on this
  self.paths = { 0 }
  self:updateItems()

  self.refresh_timer = RefreshTimer:new {
    interval_s = REFRESH_INTERVAL_SECONDS,
    on_tick = function() return self:onRefreshTick() end,
  }
  if self:isRunning() then
    self.refresh_timer:start()
  end
end

--- @private
function MangaSearchResults:isRunning()
  return self.job ~= nil and (self.progress == nil or self.progress.state == 'RUNNING')
end

--- @private
function MangaSearchResults:isFinished()
  return self.job ~= nil and not self:isRunning()
end

--- All errors of this search, "Load more" included.
--- @private
--- @return SearchError[]
function MangaSearchResults:allErrors()
  local errors = {}
  for __, err in ipairs(self.prior_errors) do table.insert(errors, err) end
  for __, err in ipairs(self.progress and self.progress.errors or {}) do table.insert(errors, err) end
  return errors
end

--- All sources the search skipped and that were not searched since.
--- @private
--- @return SourceInformation[]
function MangaSearchResults:allSkipped()
  local skipped = {}
  for __, source in ipairs(self.prior_skipped) do table.insert(skipped, source) end
  for __, source in ipairs(self.progress and self.progress.skipped or {}) do table.insert(skipped, source) end
  local kept = {}
  for __, source in ipairs(skipped) do
    if not self.removed_source_ids[source.id] then table.insert(kept, source) end
  end
  return kept
end

--- The sources of the search that have another page, without the removed
--- ones.
--- @private
--- @return string[]
function MangaSearchResults:moreSources()
  local more = {}
  for __, id in ipairs(self.progress and self.progress.more_sources or {}) do
    if not self.removed_source_ids[id] then table.insert(more, id) end
  end
  return more
end

--- Fetches the new hits; returns false (stops the timer) once the search
--- is no longer running. A failed poll is retried on the next tick.
--- @private
function MangaSearchResults:onRefreshTick()
  if not self.job then return false end
  local progress, new_mangas = self.job:fetch()
  if progress == nil then
    return true
  end
  self.progress = progress
  for __, manga in ipairs(new_mangas) do
    if not self.removed_source_ids[manga.source.id] then
      table.insert(self.results, manga)
    end
  end
  self:refreshTitleBar()
  self:updateItems()
  if not self:isRunning() then
    Testing:emitEvent("manga_search_results_shown")
    return false
  end
  return true
end

--- Starts a search and shows its results at once.
--- @private
--- @return boolean ok
function MangaSearchResults:startJob(page, only)
  local job, message = SearchJob:new(self.search_text, page, self.exclude, only)
  if not job then
    ErrorDialog:show(message)
    return false
  end
  self.job = job
  self.progress = nil
  self.result_page = page
  return true
end

--- Starts the same search again from page 1 (the view mode decides
--- whether covers are fetched).
--- @private
function MangaSearchResults:restartSearch()
  if not self.search_text then return end
  self.refresh_timer:stop()
  self.results = {}
  self.prior_errors = {}
  self.prior_skipped = {}
  if self:startJob(1, self.only) then
    self.refresh_timer:start()
  end
  self:refreshTitleBar()
  self:updateItems()
end

--- Searches further sources and appends their hits; the errors and skipped
--- sources so far stay listed (but `searched_id`, which is searched now).
--- @private
--- @param page number
--- @param only string[]
--- @param searched_id string|nil
function MangaSearchResults:continueSearch(page, only, searched_id)
  local errors = self:allErrors()
  local skipped = {}
  for __, source in ipairs(self:allSkipped()) do
    if source.id ~= searched_id then table.insert(skipped, source) end
  end
  self.refresh_timer:stop()
  if self:startJob(page, only) then
    self.prior_errors = errors
    self.prior_skipped = skipped
    self.refresh_timer:start()
  end
  self:refreshTitleBar()
  self:updateItems()
end

--- Searches the sources that have another page and appends their hits.
--- @private
function MangaSearchResults:loadMore()
  if not self:isFinished() then return end
  local more = self:moreSources()
  if #more == 0 then return end
  self:continueSearch(self.result_page + 1, more)
end

--- Searches a skipped source anyway and appends its hits.
--- @private
--- @param source SourceInformation
function MangaSearchResults:searchSkipped(source)
  if self:isRunning() then
    UIManager:show(InfoMessage:new { text = _("Wait until the search is done."), timeout = 2 })
    return
  end
  self:continueSearch(1, { source.id }, source.id)
end

--- The errors and skipped sources: each skipped source can be searched
--- anyway by tapping it.
--- @private
function MangaSearchResults:showErrors()
  local rows = {}
  for __, source in ipairs(self:allSkipped()) do
    table.insert(rows, { {
      text = T(_("Search anyway: %1"), source.name),
      callback = function() self:searchSkipped(source) end,
    } })
  end
  HoldMenu.show {
    title = formatSearchErrors(self:allErrors(), self:allSkipped()),
    rows = rows,
  }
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

  local had_covers = self.search_view_mode ~= "base"
  self.search_view_mode = next_mode
  Testing:emitEvent("search_view_mode_changed", { mode = next_mode })
  -- The list mode does not fetch covers: search again to get them.
  if not had_covers and next_mode ~= "base" and NetworkMgr:isConnected() then
    self:restartSearch()
  else
    self:updateItems()
  end
end

function MangaSearchResults:_recalculateDimen(flag)
  MenuCustom._recalculateDimen(self, flag)
  self.page = math.min(self.page, self.page_num)
end

--- Back: cancels and deletes the search.
function MangaSearchResults:onClose()
  if self.job then
    self.job:delete()
    self.job = nil
  end
  UIManager:close(self)
  if self.on_return_callback then
    self.on_return_callback()
  end
end

function MangaSearchResults:onCloseWidget()
  self.refresh_timer:stop()
end

--- Updates the menu item contents with the manga information
--- @private
function MangaSearchResults:updateItems()
  self.item_table = self:generateItemTableFromSearchResults(self:shownResults())

  local mode = self.search_view_mode
  local MenuItemChoice = ListMenuItem
  if mode == "grid" then
    MenuItemChoice = MenuItemGrid
    self.grid_columns = G_reader_settings:readSetting("rakuyomi_grid_columns") or 3
  else
    self.grid_columns = nil
    if mode == "cover" then
      MenuItemChoice = MenuItemCover
    end
  end

  MenuCustom.updateItems(self, MenuItemChoice)
end

--- Offers the orders of the results. The "score" order reads the records
--- as they are when chosen, so a source that failed during the search
--- already counts.
--- @private
function MangaSearchResults:showSortChoice()
  SortChoice.show {
    title = _("Sort search results"),
    options = SORT_ORDERS,
    current = self.sort_mode,
    on_choose = function(value)
      if value == "score" then
        local response = Backend.getSourceScores()
        if response.type == 'ERROR' then
          ErrorDialog:show(response.message)
          return false
        end
        self.source_scores = response.body
      end
      self.sort_mode = value
      self:refreshTitleBar()
      self:updateItems()
    end,
  }
end

--- How well a hit (title, then description) fits the search, kept per hit
--- for the current search text.
--- @private
--- @return number
function MangaSearchResults:relevanceOf(manga)
  if not self.relevance or self.relevance.text ~= self.search_text then
    self.relevance = { text = self.search_text, query = Relevance.query(self.search_text or ""), by_hit = {} }
  end
  local key = manga.source.id .. "\0" .. manga.id
  local value = self.relevance.by_hit[key]
  if value == nil then
    value = Relevance.of(self.relevance.query, manga.title or "", manga.description)
    self.relevance.by_hit[key] = value
  end
  return value
end

--- The results in the order chosen with the sort button.
--- @private
--- @return Manga[]
function MangaSearchResults:shownResults()
  if self.sort_mode == "arrival" then
    return self.results
  end
  -- table.sort is not stable: equal keys keep their arrival order by index.
  local entries = {}
  for i, manga in ipairs(self.results) do entries[i] = { manga = manga, index = i } end
  local less
  if self.sort_mode == "relevance" then
    less = function(a, b)
      local ra, rb = self:relevanceOf(a.manga), self:relevanceOf(b.manga)
      if ra ~= rb then return ra > rb end
      return a.index < b.index
    end
  elseif self.sort_mode == "score" then
    local scores = self.source_scores or {}
    local function scoreOf(manga)
      local score = scores[manga.source.id]
      return score and score.rank or 0
    end
    less = function(a, b)
      local sa, sb = scoreOf(a.manga), scoreOf(b.manga)
      if sa ~= sb then return sa > sb end
      return a.index < b.index
    end
  else
    less = function(a, b)
      local ta, tb = (a.manga.title or ""):lower(), (b.manga.title or ""):lower()
      if ta ~= tb then return ta < tb end
      return a.index < b.index
    end
  end
  table.sort(entries, less)
  local sorted = {}
  for i, entry in ipairs(entries) do sorted[i] = entry.manga end
  return sorted
end

--- Generates the item table for displaying the search results.
--- @private
--- @param results Manga[]
--- @return table
function MangaSearchResults:generateItemTableFromSearchResults(results)
  local item_table = {}
  local is_base = self.search_view_mode == "base"
  local is_cover = self.search_view_mode == "cover"

  for __, manga in ipairs(results) do
    local mandatory_parts = {}
    if manga.last_read then
      table.insert(mandatory_parts, calcLastReadText(manga.last_read) .. " ")
    end

    if manga.unread_chapters_count ~= nil and manga.unread_chapters_count > 0 then
      table.insert(mandatory_parts, Icons.FA_BELL .. manga.unread_chapters_count)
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
      second_text = is_base and source_text or nil,
      post_text = is_cover and mandatory or (not is_base and source_text or nil),
      manga_cover = not is_base and manga.manga_cover or nil,
      mandatory = is_cover and Icons.FA_ELLIPSIS_VERTICAL or mandatory,
      info_callback = function() self:showMangaDetails(manga) end,
    })
  end

  if #item_table == 0 then
    item_table[1] = {
      text = self:isRunning() and _("Searching...") or _("No titles found."),
      dim = true,
      select_enabled = false,
    }
  end

  -- At the end of the hits: the next page of the sources that have one
  -- (the same as the button in the title bar).
  local more = self:isFinished() and #self:moreSources() or 0
  if more > 0 then
    table.insert(item_table, {
      text = Icons.FA_ANGLES_DOWN .. " " .. T(_("Next page (sources: %1)"), more),
      callback = function() self:loadMore() end,
    })
  end

  return item_table
end

--- @private
function MangaSearchResults:onReturn()
  table.remove(self.paths)

  self:onClose()
end

--- @param errors SearchError[]
--- @param skipped SourceInformation[]
function formatSearchErrors(errors, skipped)
  if #errors == 0 and #skipped == 0 then
    return _("No errors")
  end

  local lines = {}
  for __, err in ipairs(errors) do
    local reason = err.reason
    if reason == "timeout" then
      reason = _("Timed out")
    elseif reason == "cloudflare" then
      reason = _("Cloudflare check needed")
    else
      reason = ErrorText.reason(reason)
    end
    table.insert(lines, (err.source_name or err.source_id) .. " | " .. reason)
  end
  for __, source in ipairs(skipped) do
    table.insert(lines, source.name .. " | " .. _("Skipped"))
  end

  return table.concat(lines, "\n")
end

--- @private
function MangaSearchResults:titleText()
  local prefix = self.source_name and (self.source_name .. " · ") or ""
  if not self.job then
    return prefix .. self.title
  end
  local progress = self.progress or { done = 0, total = 0 }
  local errors = #self:allErrors()
  if self:isRunning() then
    return prefix .. T(_("Searching · %1 of %2 sources · %3 errors"), progress.done, progress.total, errors)
  end
  return prefix .. T(_("Done · %1 sources · %2 errors"), progress.total, errors)
end

--- Searches for mangas and shows the results at once; the hits come in
--- while the list is shown.
--- @param search_text string The text to be searched for.
--- @param exclude string[]|nil
--- @param onReturnCallback any
--- @param source_name string|nil
--- @param only string[]|nil Only search these sources (searched even when they do not work).
--- @return boolean
function MangaSearchResults:searchAndShow(search_text, exclude, onReturnCallback, source_name, only)
  local job, message = SearchJob:new(search_text, 1, exclude, only)
  if not job then
    ErrorDialog:show(message)
    return false
  end

  local ui = MangaSearchResults:new {
    job = job,
    search_text = search_text,
    source_name = source_name,
    exclude = exclude,
    only = only,
    result_page = 1,
    on_return_callback = onReturnCallback,
    covers_fullscreen = true, -- hint for UIManager:_repaint()
  }
  UIManager:show(ui)

  return true
end

function MangaSearchResults:showMangaDetails(manga)
  Trapper:wrap(function()
    MangaInfoWidget:fetchAndShow(manga, nil, true)
  end)
end

function MangaSearchResults:onMenuSelect(item, pos)
  -- The "next page" row has no hold menu: a tap anywhere loads.
  if item.callback then
    item.callback()
    return true
  end
  if self.search_view_mode == "grid" and item.info_callback then
    -- Grid tiles have their own context button. All remaining space opens chapters.
    return self:onPrimaryMenuChoice(item)
  end
  return MenuCustom.onMenuSelect(self, item, pos)
end

--- Opens a hit; the search keeps running and the list comes back with it.
--- @private
function MangaSearchResults:onPrimaryMenuChoice(item)
  if not item.manga then return end

  Trapper:wrap(function()
    --- @type Manga
    local manga = item.manga

    local onReturnCallback = function()
      local ui = MangaSearchResults:new {
        results = self.results,
        job = self.job,
        progress = self.progress,
        prior_errors = self.prior_errors,
        prior_skipped = self.prior_skipped,
        sort_mode = self.sort_mode,
        source_scores = self.source_scores,
        removed_source_ids = self.removed_source_ids,
        search_text = self.search_text,
        source_name = self.source_name,
        exclude = self.exclude,
        only = self.only,
        result_page = self.result_page,
        on_return_callback = self.on_return_callback,
        covers_fullscreen = true, -- hint for UIManager:_repaint()
        page = self.page
      }
      UIManager:show(ui)
    end

    if ChapterListing:fetchAndShow(manga, onReturnCallback) then
      UIManager:close(self)
    end
  end)
end

--- @private
function MangaSearchResults:titleButtons()
  local finished = self:isFinished()
  local errors = self:allErrors()
  local more = finished and #self:moreSources() > 0
  return {
    left = {
      { icon = "column.two", callback = function() self:cycleViewMode() end },
      { glyph = sortGlyph(self.sort_mode), callback = function() self:showSortChoice() end },
    },
    right = {
      { glyph = Icons.FA_ANGLES_DOWN, enabled = more, callback = function() self:loadMore() end },
      {
        glyph = Icons.FA_WARNING,
        count = #errors + #self:allSkipped(),
        enabled = #errors + #self:allSkipped() > 0,
        callback = function() self:showErrors() end,
      },
      { icon = "appbar.search", callback = function() self:showNewSearch() end },
    },
  }
end

--- Asks for another title and searches it in the same sources, replacing
--- the current results.
--- @private
function MangaSearchResults:showNewSearch()
  SourceSearch.askQuery(self.source_name or _("Manga search..."), self.search_text, function(query)
    if self.job then
      self.job:delete()
      self.job = nil
    end
    self.search_text = query
    self:restartSearch()
  end)
end

--- @private
function MangaSearchResults:holdMenu(item)
  if not item.manga then return nil end

  --- @type Manga
  local manga = item.manga

  local rows = {
    {
      {
        text_func = function()
          if manga.in_library then
            return Icons.FA_BELL .. " " .. _("Remove from Library")
          end

          return Icons.FA_BELL .. " " .. _("Add to Library")
        end,
        callback = function()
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
          addToPlaylist(manga)
        end
      }
    },
    {
      {
        text = Icons.INFO .. " " .. _("Details"),
        callback = function()
          self:showMangaDetails(manga)
        end
      }
    },
    { self:favoriteAction(manga.source) },
    {
      {
        text = Icons.FA_TRASH .. " " .. _("Remove source"),
        callback = function()
          self:removeSource(manga.source)
        end
      }
    },
  }
  return { rows = rows }
end

--- The action that marks the source of a hit as favorite or takes the
--- mark away (see `SourceFavorite`); the "score" order follows at once.
--- @private
--- @param source SourceInformation
--- @return table
function MangaSearchResults:favoriteAction(source)
  local response = Backend.getSourceScores()
  local scores = response.type == 'SUCCESS' and response.body or {}
  local favorite = (scores[source.id] or {}).favorite == true
  local action = SourceFavorite.action(source.id, favorite, function()
    if self.sort_mode == "score" then
      local scores_response = Backend.getSourceScores()
      if scores_response.type == 'SUCCESS' then
        self.source_scores = scores_response.body
      end
      self:updateItems()
    end
  end)
  action.text = (favorite and Icons.FA_HEART or Icons.FA_HEART_EMPTY) .. " " .. action.text
  return action
end

--- Removes the source of a hit (see `SourceRemoval`); its hits leave the
--- list, and those the running search still brings are dropped.
--- @private
--- @param source SourceInformation
function MangaSearchResults:removeSource(source)
  SourceRemoval.confirm({ source }, function(removed_ids)
    if #removed_ids == 0 then return end
    for __, id in ipairs(removed_ids) do
      self.removed_source_ids[id] = true
    end
    local kept = {}
    for __, manga in ipairs(self.results) do
      if not self.removed_source_ids[manga.source.id] then table.insert(kept, manga) end
    end
    self.results = kept
    self:refreshTitleBar()
    self:updateItems()
  end)
end

return MangaSearchResults
