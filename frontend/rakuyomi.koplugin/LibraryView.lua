-- FIXME make class names have _some_ kind of logic
local ConfirmBox = require("ui/widget/confirmbox")
local InputDialog = require("ui/widget/inputdialog")
local UIManager = require("ui/uimanager")
local Screen = require("device").screen
local Trapper = require("ui/trapper")
local _ = require("gettext+")
local Icons = require("Icons")
local ButtonDialog = require("ui/widget/buttondialog")
local CleanerDialog = require("widgets/CleanerDialog")
local InstalledSourcesListing = require("InstalledSourcesListing")
local SourceListsListing = require("SourceListsListing")
local LanguagesListing = require("LanguagesListing")
local IconButton = require("ui/widget/iconbutton")
local HorizontalGroup = require("ui/widget/horizontalgroup")
local HorizontalSpan = require("ui/widget/horizontalspan")
local Button = require("ui/widget/button")
local Font = require("ui/font")
local VerticalGroup = require("ui/widget/verticalgroup")
local VerticalSpan = require("ui/widget/verticalspan")
local InfoMessage = require("ui/widget/infomessage")
local addToPlaylist = require("handlers/addToPlaylist")
local NetworkMgr = require("ui/network/manager")
local logger = require("logger")

local Backend = require("Backend")
local ErrorDialog = require("ErrorDialog")
local ChapterListing = require("ChapterListing")
local MangaSearchResults = require("MangaSearchResults")
local Menu = require("widgets/Menu")
local Settings = require("Settings")
local TrackingSettings = require("TrackingSettings")
local TrackingMenu = require("TrackingMenu")
local Testing = require("testing")
local TaskManagerView = require("TaskManagerView")
local UpdateChecker = require("UpdateChecker")
local calcLastReadText = require("utils/calcLastReadText")
local findEntries = require("utils/findEntries")
local findLastRead = require("utils/findLastRead")
local getChapterDisplayName = require("utils/getChapterDisplayName")
local filterChaptersByLang = require("utils/filterChaptersByLang")
local md5 = require("ffi/sha2").md5
local DataStorage = require("datastorage")
local LuaSettings = require("luasettings")
local NotificationView = require("NotificationView")
local CookieSyncView = require("CookieSyncView")
local RadioButtonWidget = require("ui/widget/radiobuttonwidget")

local LoadingDialog = require("LoadingDialog")
local MangaInfoWidget = require("MangaInfoWidget")
local CheckboxDialog = require("CheckboxDialog")

local RefreshLibraryChapters = require("jobs/RefreshLibraryChapters")
local RefreshLibraryDetails = require("jobs/RefreshLibraryDetails")
local BasicJobDialog = require("BasicJobDialog")

local MenuItemCover = require("patch/MenuItemCover")
local MenuItemGrid = require("patch/MenuItemGrid")
local MenuCustom = require("patch/MenuCustom")
local PlaylistDialog = require("PlaylistDialog")
local formatBytes = require("utils/formatBytes")

local DGENERIC_ICON_SIZE = G_defaults:readSetting("DGENERIC_ICON_SIZE")
local SMALL_FONT_FACE = Font:getFace("smallffont")
local LibraryView = MenuCustom:extend {
  name = "library_view",
  is_enable_shortcut = false,
  is_popout = false,
  title = _("Library"),
  with_context_menu = true,

  -- list of mangas in your library
  mangas = nil,
}

function LibraryView:init()
  self.mangas = self.mangas or {}
  self.title_bar_left_icon = "appbar.menu"
  self.onLeftButtonTap = function()
    self:openMenu()
  end
  self.width = Screen:getWidth()
  self.height = Screen:getHeight()

  if self.current_playlist then
    self.title = self.current_playlist.name
  end
  local page = self.page
  Menu.init(self)
  MenuCustom.init(self)
  self.page = page

  self.mangas_raw = self.mangas
  self.favorite_search_keyword = nil
  -- self.current_playlist = nil

  self:patchTitleBar(0)
  self:fetchCountNotification()

  -- fix bottom bar size
  self:updateItems()
end

--- @private
--- @param no_exit boolean
function LibraryView:onClose(no_exit)
  MenuCustom.onClose(self)

  if no_exit then
    return
  end

  -- if close from playlist view, do not stop server
  if self.current_playlist ~= nil then
    return
  end

  local delay = G_reader_settings:readSetting("rakuyomi_auto_kill_server_delay", "disabled")
  if delay == "immediate" then
    logger.info("Cleaning up server...")
    Backend.cleanup()
  elseif delay ~= "disabled" then
    local seconds = tonumber(delay)
    if seconds and seconds > 0 then
      self:scheduleServerKill(seconds)
    end
  end
end

function LibraryView:onReturn()
  self:onClose(false)
end

--- Schedule server kill after delay (cancelled if library view reopens)
function LibraryView:scheduleServerKill(seconds)
  -- Cancel any existing timer
  if LibraryView._kill_server_timer then
    UIManager:unschedule(LibraryView._kill_server_timer)
    LibraryView._kill_server_timer = nil
  end
  logger.info("Server will be killed in " .. seconds .. " seconds")
  LibraryView._kill_server_timer = UIManager:scheduleIn(seconds, function()
    logger.info("Killing server...")
    Backend.cleanup()
    LibraryView._kill_server_timer = nil
  end)
end

--- Cancel scheduled server kill (called when library view reopens)
function LibraryView:cancelServerKill()
  if LibraryView._kill_server_timer then
    UIManager:unschedule(LibraryView._kill_server_timer)
    LibraryView._kill_server_timer = nil
  end
end

--- @private
--- @param cleanup boolean|nil
function LibraryView:fetchMangas(cleanup)
  local response
  if self.current_playlist then
    response = Backend.getMangasInPlaylist(self.current_playlist.id)
  else
    response = Backend.getMangasInLibrary()
  end

  if response.type == 'ERROR' then
    ErrorDialog:show(response.message, cleanup and function()
      Backend.cleanup()
      Backend.initialize()
    end or nil)
    return nil
  end

  return response.body
end

--- @private
--- @return LibraryViewMode
function LibraryView:getLibraryViewMode()
  return self.library_view_mode
end

--- @private
function LibraryView:fetchCountNotification()
  local response = Backend.getCountNotification()
  if response.type == 'ERROR' then
    ErrorDialog:show(response.message)

    return
  end

  local count_notify = response.body
  self:patchTitleBar(count_notify)

  UIManager:setDirty(self.show_parent, "ui", self.dimen)
end

--- @private
--- @param count_notify number
function LibraryView:patchTitleBar(count_notify)
  -- custom
  local left_icon_size_ratio = self.title_bar.left_icon_size_ratio
  local right_icon_size_ratio = self.title_bar.right_icon_size_ratio
  local right_icon_rotation_angle = self.title_bar.right_icon_rotation_angle

  local left_icon_size = Screen:scaleBySize(DGENERIC_ICON_SIZE * left_icon_size_ratio)
  local right_icon_size = Screen:scaleBySize(DGENERIC_ICON_SIZE * right_icon_size_ratio)
  local button_padding = Screen:scaleBySize(11)

  self.title_bar.left_button = HorizontalGroup:new {
    IconButton:new {
      icon = "appbar.settings",
      icon_rotation_angle = self.left_icon_rotation_angle,
      width = left_icon_size,
      height = left_icon_size,
      padding = button_padding,
      padding_bottom = left_icon_size,
      callback = self.title_bar.left_icon_tap_callback,
      hold_callback = self.title_bar.left_icon_hold_callback,
      allow_flash = self.title_bar.left_icon_allow_flash,
      show_parent = self.title_bar.show_parent,
    },
    IconButton:new {
      icon = "column.two",
      width = left_icon_size,
      height = left_icon_size,
      padding = button_padding,
      padding_bottom = right_icon_size,
      callback = function()
        self:openPlaylistDialog()
      end,
      allow_flash = self.title_bar.left_icon_allow_flash,
      show_parent = self.title_bar.show_parent,
    },
    IconButton:new {
      icon = "cre.render.reload",
      width = left_icon_size,
      height = left_icon_size,
      padding = button_padding,
      padding_bottom = right_icon_size,
      callback = function()
        self:refreshAllChapters()
      end,
      allow_flash = self.title_bar.left_icon_allow_flash,
      show_parent = self.title_bar.show_parent,
    },
    IconButton:new {
      icon = "align.center",
      width = left_icon_size,
      height = left_icon_size,
      padding = button_padding,
      padding_bottom = right_icon_size,
      padding_right = 2 * left_icon_size,
      callback = function()
        Trapper:wrap(function()
          local response = Backend.getSettings()
          if response.type == 'ERROR' then
            ErrorDialog:show(response.message)
            return
          end

          local settings = response.body

          local key = "library_sorting_mode"
          local tuple = findEntries(Settings.setting_value_definitions, key)

          local radio_buttons = {}
          for __, option in ipairs(tuple.options) do
            table.insert(radio_buttons, {
              {
                text = option.label,
                provider = option.value,
                checked = settings[key] == option.value,
              },
            })
          end

          local dialog
          dialog = RadioButtonWidget:new {
            title_text = tuple.title,
            radio_buttons = radio_buttons,
            callback = function(radio)
              UIManager:close(dialog)

              settings[key] = radio.provider

              local response_s = Backend.setSettings(settings)
              if response_s.type == 'ERROR' then
                ErrorDialog:show(response_s.message)
                return
              end

              local mangas = self:fetchMangas()
              if not mangas then
                return
              end

              self.mangas_raw = mangas
              self.favorite_search_keyword = nil
              self.mangas = mangas

              self:updateItems()

              UIManager:show(dialog)
            end
          }

          UIManager:show(dialog)
        end)
      end
    },
  }

  ---@type boolean
  local hide_top_close = self.hide_top_close or false
  local right_widgets = {
    HorizontalSpan:new {
      width = Screen:getWidth() - button_padding - right_icon_size - button_padding * 2 - right_icon_size - button_padding * 2 - (not hide_top_close and (right_icon_size + button_padding) or 0),
    },
    VerticalGroup:new {
      Button:new {
        text = Icons.FA_BELL .. count_notify,
        face = SMALL_FONT_FACE,
        bordersize = 0,
        enabled = true,
        width = right_icon_size,
        height = right_icon_size,
        text_font_size = 16,
        text_font_bold = false,
        callback = function()
          Trapper:wrap(function()
            local onReturnCallback = function()
              self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
            end

            NotificationView:fetchAndShow(onReturnCallback)

            self:onClose(true)
          end)
        end
      },
      VerticalSpan:new {
        width = right_icon_size / 2
      }
    },
    IconButton:new {
      icon = "appbar.search",
      width = right_icon_size,
      height = right_icon_size,
      padding = button_padding,
      padding_bottom = right_icon_size,
      callback = function()
        self:openSearchMangasDialog()
      end,
    },
  }
  if not hide_top_close then
    table.insert(right_widgets, IconButton:new {
      icon = "close",
      icon_rotation_angle = right_icon_rotation_angle,
      width = right_icon_size,
      height = right_icon_size,
      padding = button_padding,
      padding_bottom = right_icon_size,
      callback = self.title_bar.right_icon_tap_callback,
      hold_callback = self.title_bar.right_icon_hold_callback,
    })
  end

  self.title_bar.right_button = HorizontalGroup:new(right_widgets)

  --- [1] title
  --- [2] left button
  --- [3] right button
  if self.title_bar[2] ~= nil then
    self.title_bar[2] = self.title_bar.left_button
  end
  if self.title_bar[3] ~= nil then
    self.title_bar[3] = self.title_bar.right_button
  end
end

--- @private
function LibraryView:updateItems()
  if #self.mangas > 0 then
    self.item_table = self:generateItemTableFromMangas(self.mangas)
    self.multilines_show_more_text = false
    self.single_line = true
    self.items_per_page = nil
    self.single_line = true
  else
    self.item_table = self:generateEmptyViewItemTable()
    self.multilines_show_more_text = true
    self.single_line = false
    self.items_per_page = 1
    self.single_line = false
  end

  local mode = self:getLibraryViewMode()
  local MenuItemChoice = MenuItemCover
  if mode == "grid" then
    MenuItemChoice = MenuItemGrid
    self.grid_columns = G_reader_settings:readSetting("rakuyomi_grid_columns") or 3
  else
    self.grid_columns = nil
  end

  if mode ~= "base" then
    MenuCustom.updateItems(self, MenuItemChoice)
  else
    Menu.updateItems(self)
  end
end

--- @private
function LibraryView:_recalculateDimen(flag)
  if self:getLibraryViewMode() ~= "base" then
    MenuCustom._recalculateDimen(self, flag)
  else
    Menu._recalculateDimen(self, flag)
  end
end

--- @private
--- @param mangas Manga[]
function LibraryView:generateItemTableFromMangas(mangas)
  local item_table = {}
  local is_cover = self:getLibraryViewMode() == "cover"

  for __, manga in ipairs(mangas) do
    local mandatory_parts = {}

    if is_cover then
      table.insert(mandatory_parts, manga.source.name)
    end

    if manga.last_read then
      local text = calcLastReadText(manga.last_read, self:getLibraryViewMode() ~= "base")
      if not is_cover then
        text = text .. " "
      end
      table.insert(mandatory_parts, text)
    end

    if manga.unread_chapters_count ~= nil and manga.unread_chapters_count > 0 then
      local bell = Icons.FA_BELL
      if is_cover then
        bell = bell .. " "
      end
      table.insert(mandatory_parts, bell .. manga.unread_chapters_count)
    end

    local space = is_cover and "  " .. Icons.DOT .. "  " or ""
    local mandatory = table.concat(mandatory_parts, space)

    table.insert(item_table, {
      manga = manga,
      text = manga.title,
      post_text = self:getLibraryViewMode() == "cover" and mandatory or manga.source.name,
      manga_cover = manga.manga_cover,
      mandatory = self:getLibraryViewMode() ~= "cover" and mandatory or nil,
    })
  end

  return item_table
end

--- @private
function LibraryView:generateEmptyViewItemTable()
  return {
    {
      text = _("No mangas found in library") .. ". " .. _("Try adding some by holding their name on the search results!"),
      dim = true,
      select_enabled = false,
    }
  }
end

---@class FetchAndShowOptions
---@field playlist any? - Playlist to fetch mangas from
---@field on_after_open function? - Callback to execute after opening the library view
---@param options OpenOptions?
function LibraryView:fetchAndShow(playlist, on_after_open, options)
  local old = self.current_playlist
  self.current_playlist = playlist

  -- Cancel any pending server kill since user is reopening library view
  self:cancelServerKill()

  local settings = Backend.getSettings()

  if settings.type == 'ERROR' then
    ErrorDialog:show(settings.message, function()
      Backend.cleanup()
      Backend.initialize()
    end)

    return
  end

  local mangas = self:fetchMangas(true)
  if not mangas then
    return
  end

  local lv = LibraryView:new {
    mangas = mangas,
    covers_fullscreen = true, -- hint for UIManager:_repaint()
    page = self.page,
    library_view_mode = settings.body.library_view_mode,
    current_playlist = self.current_playlist,
    hide_top_close = options and options.hideTopClose,
  }
  UIManager:show(lv)

  if options and options.focus_manga_id then
    for i, item in ipairs(lv.mangas or {}) do
      if item.id == options.focus_manga_id
          and item.source and item.source.id == options.focus_manga_source_id then
        lv.itemnumber = i
        lv:switchItemTable(nil, nil, i)
        break
      end
    end
  end

  self.current_playlist = old
  if on_after_open then
    on_after_open()
  end

  Testing:emitEvent('library_view_shown')
end

--- @private
function LibraryView:onPrimaryMenuChoice(item)
  Trapper:wrap(function()
    --- @type Manga
    local manga = item.manga

    local tap_action = G_reader_settings:readSetting("rakuyomi_tap_manga_action", "chapter_list")

    if tap_action == "continue_reading" then
      self:_handleContinueReading(manga)
    else
      local onReturnCallback = function()
        self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
      end

      if ChapterListing:fetchAndShow(manga, onReturnCallback, true) then
        self:onClose(true)
      end
    end
  end)
end

--- @private
function LibraryView:onContextMenuChoice(item)
  --- @type Manga
  local manga = item.manga
  if manga == nil then
    return
  end
  local dialog_context_menu

  local context_menu_buttons = {
    {
      {
        text = Icons.REFRESHING .. " " .. _("Refresh"),
        callback = function()
          UIManager:close(dialog_context_menu)
          local response = self:_refreshManga(Backend.createCancelId(), manga)

          if response.type == 'ERROR' then
            UIManager:show(InfoMessage:new {
              text = response.message
            })
          else
            UIManager:show(InfoMessage:new {
              text = _("Refreshed manga")
            })
          end

          self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
          UIManager:close(self)
        end
      },
      {
        text = Icons.INFO .. " " .. _("Details"),
        callback = function()
          UIManager:close(dialog_context_menu)

          Trapper:wrap(function()
            local onReturnCallback = function()
              self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
            end
            MangaInfoWidget:fetchAndShow(manga, onReturnCallback)
            UIManager:close(self)
          end)
        end
      }
    },
    {
      {
        text = Icons.CHECK_ALL .. " " .. _("Mark read"),
        callback = function()
          UIManager:close(dialog_context_menu)

          ChapterListing:openMarkDialog(manga, true, function(count)
            manga.unread_chapters_count = count
            self:updateItems()
          end)
        end
      },
      {
        text = Icons.CHECK_ALL .. " " .. _("Mark unread"),
        callback = function()
          UIManager:close(dialog_context_menu)

          ChapterListing:openMarkDialog(manga, false, function(count)
            manga.unread_chapters_count = count
            self:updateItems()
          end)
        end
      }
    },
    {
      {
        text = _("Continue Reading"),
        callback = function()
          UIManager:close(dialog_context_menu)
          self:_handleContinueReading(manga)
        end,
      },
    },
    {
      {
        text = Icons.SYNC .. " " .. _("Tracking"),
        callback = function()
          UIManager:close(dialog_context_menu)
          TrackingMenu.openTrackingMenu(manga)
        end
      },
    },
    {
      {
        text = Icons.FA_PLUS .. " " .. _("Add to Playlist"),
        callback = function()
          UIManager:close(dialog_context_menu)
          addToPlaylist(manga)
        end,
      },
    },
  }

  local tap_action = G_reader_settings:readSetting("rakuyomi_tap_manga_action", "chapter_list")
  if tap_action == "continue_reading" then
    table.insert(context_menu_buttons, 1, { {
      text = _("List chapters"),
      callback = function()
        local onReturnCallback = function()
          self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
        end

        Trapper:wrap(function()
          if ChapterListing:fetchAndShow(manga, onReturnCallback, true) then
            self:onClose(true)
          end
        end)
      end
    } })
  end

  if self.current_playlist == nil then
    table.insert(context_menu_buttons, {
      {
        text = _("Remove from Library"),
        callback = function()
          UIManager:close(dialog_context_menu)
          self:_handleRemoveFromLibrary(manga)
        end,
      },
    })
  else
    table.insert(context_menu_buttons, {
      {
        text = _("Remove from Playlist"),
        callback = function()
          UIManager:close(dialog_context_menu)
          self:_handleRemoveFromPlaylist(manga)
        end,
      },
    })
  end
  dialog_context_menu = ButtonDialog:new {
    title = manga.title .. "\n\n" .. manga.source.name,
    buttons = context_menu_buttons,
  }
  UIManager:show(dialog_context_menu)
end

--- Handles "Continue Reading" action
--- @private
--- @param manga Manga
function LibraryView:_handleContinueReading(manga)
  Trapper:wrap(function()
    local response = LoadingDialog:showAndRun(_("Finding next chapter..."), function()
      return Backend.listCachedChapters(manga.source.id, manga.id)
    end)

    if response.type == 'ERROR' then
      ErrorDialog:show(response.message)
      return
    end

    local chapter_results = response.body
    if #chapter_results == 0 then
      ErrorDialog:show(_("No chapters found for this manga."))
      return
    end

    local langs_set = {}
    local langs_list = {}
    for __, chapter in ipairs(chapter_results) do
      local lang = chapter.lang or "unknown"
      if not langs_set[lang] then
        langs_set[lang] = true
        table.insert(langs_list, lang)
      end
    end

    local chapters
    -- Load / initialize language preferences only when it matters (2+ langs)
    if #langs_list >= 2 then
      table.sort(langs_list)

      local key = md5(manga.source.id .. "/" .. manga.id) .. "_lang"
      local langs_selected = LuaSettings:open(DataStorage:getSettingsDir() .. "/rakuyomi_lang.lua"):readSetting(key, {})
      -- If no preferences are set, default to selecting all available languages
      if not langs_selected or #langs_selected == 0 then
        langs_selected = langs_list
      end

      chapters = filterChaptersByLang(chapter_results, langs_selected)
    else
      chapters = chapter_results
    end

    local chapter_to_open = findLastRead(chapters)
    if not chapter_to_open then
      UIManager:show(InfoMessage:new { text = _("Sadly, no next chapter available! :c") })
      return
    end

    local function openContinueReading()
      local response_s = Backend.getSettings()
      if response_s.type == 'ERROR' then
        ErrorDialog:show(response_s.message)
        return
      end

      local settings = response_s.body

      local onReturnCallback = function()
        self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
      end
      local temp_listing = ChapterListing:new {
        manga = manga,
        chapter_sorting_mode = settings.chapter_sorting_mode,
        on_return_callback = onReturnCallback,
        covers_fullscreen = true,
        page = self.page,
        preload_count = settings.preload_chapters
      }
      temp_listing.on_return_callback = onReturnCallback
      temp_listing.chapters = chapters
      temp_listing:openChapterOnReader(chapter_to_open, nil, function()
        self:onClose(true)
      end)
    end

    if G_reader_settings:isTrue("rakuyomi_skip_resume_confirm") then
      openContinueReading()
    else
      local confirm_dialog
      confirm_dialog = ConfirmBox:new {
        text = _("Resume reading with:") .. "\n" .. getChapterDisplayName(chapter_to_open) .. "?",
        ok_text = _("Read"),
        cancel_text = _("Cancel"),
        ok_callback = function()
          UIManager:close(confirm_dialog)
          openContinueReading()
        end,
        cancel_callback = function()
          UIManager:close(confirm_dialog)
        end
      }
      UIManager:show(confirm_dialog)
    end
  end)
end

--- @private
function LibraryView:_handleRemoveFromLibrary(manga)
  UIManager:show(ConfirmBox:new {
    text = _("Do you want to remove") .. " \"" .. manga.title .. "\" " .. _("from your library?"),
    ok_text = _("Remove"),
    ok_callback = function()
      local response = Backend.removeMangaFromLibrary(manga.source.id, manga.id)

      if response.type == 'ERROR' then
        ErrorDialog:show(response.message)

        return
      end
      self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
      self:onClose(true)
    end
  })
end

---@private
---@param manga Manga
function LibraryView:_handleRemoveFromPlaylist(manga)
  UIManager:show(ConfirmBox:new {
    text = _("Do you want to remove") .. " \"" .. manga.title .. "\" " .. _("from your playlist?"),
    ok_text = _("Remove"),
    ok_callback = function()
      local response = Backend.removeMangaFromPlaylist(self.current_playlist.id, manga.source.id, manga.id)

      if response.type == 'ERROR' then
        ErrorDialog:show(response.message)

        return
      end
      self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
      self:onClose(true)
    end
  })
end

--- @private
function LibraryView:openMenu()
  local dialog

  local buttons = {
    {
      {
        text = Icons.FA_MAGNIFYING_GLASS .. " " .. _("Search for mangas"),
        callback = function()
          UIManager:close(dialog)

          self:openSearchMangasDialog()
        end
      },
    },
    {
      {
        text = "\u{E644}" .. " " .. _("Search favorites"),
        callback = function()
          UIManager:close(dialog)

          self:openSearchFavoritesDialog()
        end
      }
    },
    {
      {
        text = "\u{e000}" .. " " .. _("Cleaner chapters"),
        callback = function()
          UIManager:close(dialog)

          self:openCleanerDialog()
        end
      },
      {
        text = Icons.FA_LIST .. " " .. _("Playlists"),
        callback = function()
          UIManager:close(dialog)
          self:openPlaylistDialog()
        end
      },
    },
    {
      {
        text = Icons.REFRESHING .. " " .. _("Refresh mangas"),
        callback = function()
          UIManager:close(dialog)

          self:refreshAllChapters()
        end
      },
      {
        text = Icons.REFRESHING .. " " .. _("Refresh details"),
        callback = function()
          UIManager:close(dialog)

          self:refreshAllDetails()
        end
      },
    },
    {
      {
        text = Icons.FA_PLUG .. " " .. _("Manage sources"),
        callback = function()
          UIManager:close(dialog)

          self:openInstalledSourcesListing()
        end
      },
      {
        text = Icons.REPO .. " " .. _("Source lists"),
        callback = function()
          UIManager:close(dialog)

          local onReturnCallback = function()
            self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
          end
          SourceListsListing:fetchAndShow(onReturnCallback)
        end
      },
      {
        text = Icons.LANG .. " " .. _("Languages"),
        callback = function()
          UIManager:close(dialog)

          local onReturnCallback = function()
            self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
          end
          LanguagesListing:fetchAndShow(onReturnCallback)
        end
      },
    },
    {
      {
        text = Icons.FA_GEAR .. " " .. _("Settings"),
        callback = function()
          UIManager:close(dialog)

          self:openSettings()
        end
      },
      {
        text = Icons.FA_BELL .. " " .. _("Tracking"),
        callback = function()
          UIManager:close(dialog)

          self:openTrackingSettings()
        end
      },
    },
    { {
      text = Icons.SYNC .. " " .. _("Sync Database (Beta)"),
      callback = function()
        Trapper:wrap(function()
          local response = LoadingDialog:showAndRun(
            _("Sync to WebDAV..."),
            function() return Backend.syncDatabase(false, false) end
          )

          if response.type == 'ERROR' then
            ErrorDialog:show(response.message)

            return
          end

          if response.body == 'update_required' then
            UIManager:show(ConfirmBox:new {
              text = _("The remote database is newer than the local one.") .. "\n" .. _("Do you want to migrate your local database from the server?") .. "\n\n" .. _("This action cannot be undone."),
              ok_text = _("Migrate"),
              ok_callback = function()
                Trapper:wrap(function()
                  local response_m = LoadingDialog:showAndRun(
                    _("Migrating database..."),
                    function() return Backend.syncDatabase(true, false) end
                  )

                  if response_m.type == 'ERROR' then
                    ErrorDialog:show(response_m.message)

                    return
                  end

                  UIManager:show(InfoMessage:new {
                    text = _("Local database has been migrated from the server!")
                  })

                  UIManager:close(self)
                  UIManager:close(dialog)
                  self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
                end)
              end,
              other_buttons = {
                {
                  {
                    text = _("Replace Cloud"),
                    callback = function()
                      Trapper:wrap(function()
                        local response_r = LoadingDialog:showAndRun(
                          _("Replacing cloud..."),
                          function() return Backend.syncDatabase(false, true) end
                        )
                        if response_r.type == 'ERROR' then
                          ErrorDialog:show(response_r.message)

                          return
                        end

                        UIManager:show(InfoMessage:new {
                          text = _("Cloud database has been forcedly replaced with local one!")
                        })

                        UIManager:close(self)
                        UIManager:close(dialog)
                        self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
                      end)
                    end,
                  }
                }
              }
            })

            return
          end

          local msg
          if response.body == 'up_to_date' then
            msg = _("Database is already up to date!")
          elseif response.body == 'updated_to_server' then
            msg = _("Database has been synced to the server!")
          elseif response.body == 'updated' then
            msg = _("Local database has been migrated from the server!")
          else
            msg = _("Sync completed!")
          end

          UIManager:show(InfoMessage:new {
            text = msg
          })
        end)
      end
    } },
    {
      {
        text = Icons.SYNC .. " " .. _("Cookie Sync"),
        callback = function()
          UIManager:close(dialog)
          self:openCookieSyncView()
        end
      },
      {
        text = Icons.REFRESHING .. " " .. _("Sync Cookies"),
        enabled_func = function()
          local resp = Backend.getCookieSyncStatus().body
          return resp and resp.paired
        end,
        callback = function()
          UIManager:close(dialog)
          local loading = InfoMessage:new {
            text = _("Syncing cookies..."),
            dismissable = false,
          }
          UIManager:show(loading)
          UIManager:forceRePaint()
          local resp = Backend.syncCookies()
          UIManager:close(loading)
          if resp.type == 'ERROR' then
            UIManager:show(InfoMessage:new {
              text = _("Failed to sync cookies: ") .. (resp.message or "unknown error"),
            })
            return
          end
          local count = #(resp.body.domains or {})
          UIManager:show(InfoMessage:new {
            text = _("Synced cookies for ") .. count .. _(" domain(s)."),
          })
        end
      },
    },
    {
      {
        text = Icons.INFO .. " " .. _("System resources"),
        callback = function()
          UIManager:close(dialog)

          Trapper:wrap(function()
            local response = Backend.getSystemStats()

            if response.type == 'ERROR' then
              ErrorDialog:show(response.message)

              return
            end

            local s = response.body
            local parts = {}
            table.insert(parts, _("CPU") .. ": " .. s.cpu.model .. "\n"
              .. _("Cores") .. ": " .. s.cpu.cores .. " | "
              .. _("Usage") .. ": " .. string.format("%.1f", s.cpu.usage_percent) .. "%")
            table.insert(parts, _("Memory") .. ": "
              .. formatBytes(s.memory.used_bytes) .. " / " .. formatBytes(s.memory.total_bytes) .. " ("
              .. string.format("%.1f", s.memory.used_bytes / math.max(s.memory.total_bytes, 1) * 100) .. "%)")
            table.insert(parts, _("Storage") .. ": "
              .. formatBytes(s.storage.used_bytes) .. " / " .. formatBytes(s.storage.total_bytes) .. " ("
              .. string.format("%.1f", s.storage.used_bytes / math.max(s.storage.total_bytes, 1) * 100) .. "%)")
            if s.tmpfs then
              table.insert(parts, _("Tmpfs") .. ": "
                .. formatBytes(s.tmpfs.used_bytes) .. " / " .. formatBytes(s.tmpfs.total_bytes) .. " ("
                .. string.format("%.1f", s.tmpfs.used_bytes / math.max(s.tmpfs.total_bytes, 1) * 100) .. "%)")
            elseif s.tmpfs_mount_error then
              table.insert(parts, _("Tmpfs") .. ": " .. _("unavailable") .. "\n"
                .. s.tmpfs_mount_error)
            end
            table.insert(parts, _("Process RSS") .. ": " .. formatBytes(s.process.memory_rss_bytes)
              .. " | " .. _("Virtual") .. ": " .. formatBytes(s.process.memory_virtual_bytes))

            UIManager:show(InfoMessage:new {
              text = table.concat(parts, "\n\n"),
            })
          end)
        end
      },
      {
        text = Icons.FA_GAUGE .. " " .. _("Task manager"),
        callback = function()
          UIManager:close(dialog)

          TaskManagerView:fetchAndShow(function()
            self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
          end)
        end
      },
      {
        text = Icons.FA_ARROW_UP .. " " .. _("Check for updates"),
        callback = function()
          UIManager:close(dialog)

          UpdateChecker:checkForUpdates()
        end
      },
    },
  }

  dialog = ButtonDialog:new {
    buttons = buttons,
  }

  UIManager:show(dialog)

  Testing:emitEvent('library_view_menu_opened')
end

---@private
function LibraryView:openPlaylistDialog()
  PlaylistDialog:fetchAndShow(function(playlist)
    local need_close = self.current_playlist ~= nil
    LibraryView:fetchAndShow(playlist, function()
      if need_close then
        self:onClose(true)
      end
    end, { hideTopClose = self.hide_top_close })
  end)
end

--- @private
function LibraryView:openSearchMangasDialog()
  local dialog
  dialog = InputDialog:new {
    title = _("Manga search..."),
    input_hint = _("Houseki no Kuni"),
    description = _("Type the manga name to search for"),
    buttons = {
      {
        {
          text = _("Search"),
          is_enter_default = false,
          callback = function()
            UIManager:close(dialog)

            self:searchMangas(dialog:getInputText())
          end,
        },
        {
          text = _("Search") .. "*",
          is_enter_default = true,
          callback = function()
            UIManager:close(dialog)

            self:searchMangas(dialog:getInputText(), G_reader_settings:readSetting(
              "exlucde_source_ids_select_search", {}
            ))
          end,
        },
      },
      {
        {
          text = _("Settings"),
          callback = function()
            self:openSettingsSearchDialog()
          end
        },
        {
          text = _("Cancel"),
          id = "close",
          callback = function()
            UIManager:close(dialog)
          end,
        },
      }
    }
  }

  UIManager:show(dialog)
  dialog:onShowKeyboard()
end

--- @private
function LibraryView:openSettingsSearchDialog()
  local response = Backend.listInstalledSources()
  if response.type == 'ERROR' then
    ErrorDialog:show(response.message)

    return
  end

  local key = "exlucde_source_ids_select_search"
  local options = {}
  local format_languages = require("utils/formatLanguages")
  for __, source_information in ipairs(response.body) do
    local name = source_information.name
    local languages_text = format_languages(source_information.languages)
    if languages_text then
      name = name .. " (" .. languages_text .. ")"
    end
    table.insert(options, {
      id = source_information.id,
      name = name,
    })
  end

  ---@diagnostic disable-next-line: redundant-parameter
  local dialog = CheckboxDialog:new {
    title = _("Exclude source search for") .. " \"" .. _("Search") .. "*\"",
    current = G_reader_settings:readSetting(key, {}),
    options = options,
    update_callback = function(value)
      G_reader_settings:saveSetting(key, value)
    end
  }

  UIManager:show(dialog)
end

--- @private
function LibraryView:openSearchFavoritesDialog()
  local dialog
  dialog = InputDialog:new {
    title = _("Favorite search..."),
    input = self.favorite_search_keyword,
    input_hint = _("Tonikaku Kawaii"),
    description = _("Type the manga name to search for"),
    buttons = {
      {
        {
          text = _("Cancel"),
          id = "close",
          callback = function()
            UIManager:close(dialog)
          end,
        },
        {
          text = _("Search"),
          is_enter_default = true,
          callback = function()
            UIManager:close(dialog)

            local query = dialog:getInputText()

            query = query and query:match("^%s*(.-)%s*$"):lower()

            local mangas = {}

            if query and query ~= "" then
              for __, manga in ipairs(self.mangas_raw) do
                -- convert manga title to lowercase for comparison
                local title = (manga.title or ""):lower()
                if title:find(query, 1, true) then
                  table.insert(mangas, manga)
                end
              end
            else
              mangas = self.mangas_raw
            end

            self.mangas = mangas
            self.favorite_search_keyword = dialog:getInputText()

            self:updateItems()
          end,
        },
      }
    }
  }

  UIManager:show(dialog)
  dialog:onShowKeyboard()
end

function LibraryView:startCleaner(mode)
  Trapper:wrap(function()
    -- Passing an `onCancel` callback makes the dialog dismissable. The scan only
    -- reads files, so abandoning it is harmless.
    local response, cancelled = LoadingDialog:showAndRun(
      _("Scanning files..."),
      function() return Backend.findOrphanOrReadFiles(mode) end,
      function() end
    )

    if cancelled or response == nil then
      return
    end

    if response.type == 'ERROR' then
      ErrorDialog:show(response.message)

      return
    end

    local filenames = response.body.filenames or {}
    local total_size = response.body.total_text

    local function deleteFilesNow()
      local ProgressbarDialog = require("ui/widget/progressbardialog")

      local progressbar_dialog = ProgressbarDialog:new {
        title = _("Deleting..."),
        progress_max = #filenames
      }
      UIManager:show(progressbar_dialog)
      -- Paint the dialog now: the deletion below blocks the UI, and the
      -- confirmation dialog must be gone before that.
      UIManager:forceRePaint()

      -- Delete in batches: a library can hold thousands of cached covers and one
      -- request per file would take very long.
      local BATCH_SIZE = 50
      for first = 1, #filenames, BATCH_SIZE do
        local last = math.min(first + BATCH_SIZE - 1, #filenames)
        local batch = {}
        for i = first, last do
          batch[#batch + 1] = filenames[i]
        end

        local response_f = Backend.removeFiles(batch)
        if response_f.type == 'ERROR' then
          -- Older backends have no batch endpoint: delete file by file instead.
          for __, filename in ipairs(batch) do
            response_f = Backend.removeFile(filename)
            if response_f.type == 'ERROR' then
              progressbar_dialog:close()
              ErrorDialog:show(response_f.message)
              return
            end
          end
        end

        progressbar_dialog:reportProgress(last)
        progressbar_dialog:redrawProgressbarIfNeeded()
      end

      progressbar_dialog:close()

      if mode == "all" then
        -- "All" also empties the library (downloads, covers and the library
        -- entries); bookmarks and reading progress stay.
        local response_l = Backend.getMangasInLibrary()
        if response_l.type == 'ERROR' then
          ErrorDialog:show(response_l.message)
          return
        end

        for __, manga in ipairs(response_l.body) do
          local response_c = Backend.removeMangaFromLibrary(manga.source.id, manga.id)
          if response_c.type == 'ERROR' then
            ErrorDialog:show(response_c.message)
            return
          end
        end

        -- Reload the library so the removed mangas disappear from the list.
        Trapper:wrap(function()
          self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
          UIManager:close(self)
        end)
      end

      UIManager:show(InfoMessage:new {
        text = string.format(_("Cleaned free %s storage"), total_size)
      })
    end

    -- Let the confirmation dialog close and repaint first, so the progress bar
    -- is not hidden behind it.
    local function deleteFiles()
      UIManager:nextTick(deleteFilesNow)
    end

    local summary = string.format(
      _("Found %d files.") .. "\n\n" .. _("Total size %s."),
      #filenames,
      total_size
    )

    if mode == "all" then
      self:showHoldToConfirm(
        summary .. "\n\n" ..
        _("WARNING: This deletes EVERYTHING that was downloaded, including chapters you have not read yet.") .. "\n\n" ..
        _("Your library will be emptied too.") .. "\n\n" ..
        _("Bookmarks and reading progress are kept."),
        deleteFiles
      )
    else
      UIManager:show(ConfirmBox:new {
        text = summary,
        ok_text = _("Clean"),
        ok_callback = deleteFiles,
      })
    end
  end
  )
end

--- Asks the user to keep a button pressed for a few seconds before something
--- destructive happens. Letting go early cancels it; tapping outside the dialog
--- closes it, as with any dialog.
--- @private
--- @param text string The warning to show.
--- @param on_confirm fun() Called once the button has been held long enough.
function LibraryView:showHoldToConfirm(text, on_confirm)
  -- KOReader reports a hold about a second after the finger went down, so counting
  -- 6 more seconds from there adds up to roughly the 7 seconds shown on the button.
  local HOLD_SECONDS = 6
  local BUTTON_ID = "hold_to_confirm"
  local idle_label = _("Hold for 7 seconds to delete")

  local dialog
  -- Every hold, release and close bumps this, so timers of an earlier hold do
  -- nothing when they fire.
  local generation = 0
  local confirmed = false

  local function setLabel(label)
    local button = dialog:getButtonById(BUTTON_ID)
    if button then
      button:setText(label, button.width)
      UIManager:setDirty(dialog, "ui")
    end
  end

  -- Letting go too early (or just tapping) cancels the whole thing. The message
  -- stays on screen to explain what went wrong.
  local function abort()
    generation = generation + 1
    UIManager:close(dialog)
    UIManager:show(InfoMessage:new {
      text = _("Cancelled: the button must be held until the countdown ends."),
    })
  end

  local function tick(this_generation, seconds_left)
    if this_generation ~= generation then
      return
    end

    if seconds_left <= 0 then
      generation = generation + 1
      confirmed = true
      UIManager:close(dialog)
      on_confirm()

      return
    end

    setLabel(string.format(_("Keep holding... %d"), seconds_left))
    UIManager:scheduleIn(1, function()
      tick(this_generation, seconds_left - 1)
    end)
  end

  dialog = ButtonDialog:new {
    title = text,
    title_align = "center",
    buttons = { {
      {
        id = BUTTON_ID,
        text = idle_label,
        callback = abort,
        hold_callback = function()
          generation = generation + 1
          tick(generation, HOLD_SECONDS)
        end,
      },
    } },
    tap_close_callback = function()
      generation = generation + 1
    end,
  }

  -- Also stop when the dialog goes away some other way (e.g. the back key).
  local original_on_close_widget = dialog.onCloseWidget
  dialog.onCloseWidget = function(this, ...)
    generation = generation + 1
    if original_on_close_widget then
      return original_on_close_widget(this, ...)
    end
  end

  UIManager:show(dialog)

  -- `Button` has no "released" callback, so hook into its release handler.
  local button = dialog:getButtonById(BUTTON_ID)
  if button then
    local original_on_hold_release = button.onHoldReleaseSelectButton
    button.onHoldReleaseSelectButton = function(this, ...)
      if not confirmed then
        abort()
      end

      return original_on_hold_release(this, ...)
    end
  end
end

--- @private
--- @param cancel_id number
--- @param manga Manga
function LibraryView:_refreshManga(cancel_id, manga)
  if not NetworkMgr:isConnected() then
    return { type = 'ERROR', message = _("Cannot refresh while offline") }
  end

  local response = Backend.refreshChapters(cancel_id, manga.source.id, manga.id)
  return response
end

--- @private
--- @private
function LibraryView:refreshAllChapters()
  if not NetworkMgr:isConnected() then
    UIManager:show(InfoMessage:new {
      text = _("Cannot refresh while offline"),
    })

    return
  end

  local job = RefreshLibraryChapters:new()
  if job then
    self:_runLibraryJob(
      job,
      _("Refresh mangas..."),
      _("All chapters manga updated!"),
      _("Some manga updates fail:")
    )
  end
end

--- @private
function LibraryView:refreshAllDetails()
  if not NetworkMgr:isConnected() then
    UIManager:show(InfoMessage:new {
      text = _("Cannot refresh while offline"),
    })

    return
  end

  local job = RefreshLibraryDetails:new()
  if job then
    self:_runLibraryJob(
      job,
      _("Refresh manga details..."),
      _("All manga details refresh!"),
      _("Some manga details refresh fail:")
    )
  end
end

--- @private
function LibraryView:_runLibraryJob(job, title, success_msg, error_prefix)
  Trapper:wrap(function()
    local dialog = BasicJobDialog:new({
      show_parent = self,
      job = job,
      title = title,
      success_message = success_msg,
      error_prefix = error_prefix,
      format_progress = function(data)
        if data and data.type == 'REFRESHING' then
          return _("Progress") .. ": " .. (data.current or 0) .. " / " .. (data.total or #self.mangas_raw)
        end
        return nil
      end,
      dismiss_callback = function()
        self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
        UIManager:close(self)
      end
    })
    dialog:show()
  end)
end

--- @private
function LibraryView:openCleanerDialog()
  UIManager:show(CleanerDialog:new {
    text = _("Cleaner") .. "\n\n" ..
        _("Normal") .. ": " .. _("Deletes everything outside your library and playlists.") .. "\n\n" ..
        _("Library") .. ": " .. _("Deletes all fully read chapters of your library.") .. "\n\n" ..
        _("All") .. ": " .. _("Deletes all downloads, even unread ones.") .. "\n\n" ..
        _("Bookmarks and reading progress are kept."),
    normal_text = _("Normal"),
    library_text = _("Library"),
    all_text = _("All"),
    on_normal = function() self:startCleaner("normal") end,
    on_library = function() self:startCleaner("library") end,
    on_all = function() self:startCleaner("all") end,
  })
end

--- @private
function LibraryView:searchMangas(search_text, exclude)
  Trapper:wrap(function()
    local onReturnCallback = function()
      self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
    end

    if MangaSearchResults:searchAndShow(search_text, exclude, onReturnCallback) then
      self:onClose(true)
    end
  end)
end

--- @private
function LibraryView:openInstalledSourcesListing()
  Trapper:wrap(function()
    local onReturnCallback = function()
      self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
    end

    InstalledSourcesListing:fetchAndShow(onReturnCallback)

    self:onClose(true)
  end)
end

--- @private
function LibraryView:openSettings()
  Trapper:wrap(function()
    local onReturnCallback = function()
      self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
    end

    Settings:fetchAndShow(onReturnCallback)

    self:onClose(true)
  end)
end

--- @private
function LibraryView:openTrackingSettings()
  Trapper:wrap(function()
    local onReturnCallback = function()
      self:fetchAndShow(self.current_playlist, nil, { hideTopClose = self.hide_top_close })
    end

    TrackingSettings:fetchAndShow(onReturnCallback)

    self:onClose(true)
  end)
end

function LibraryView:openCookieSyncView()
  Trapper:wrap(function()
    local playlist = self.current_playlist
    local hide_top = self.hide_top_close
    CookieSyncView:new {
      on_return_callback = function()
        LibraryView:new {}:fetchAndShow(playlist, nil, { hideTopClose = hide_top })
      end,
    }:fetchAndShow()
    self:onClose(true)
  end)
end

return LibraryView
