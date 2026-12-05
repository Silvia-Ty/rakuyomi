local DocumentRegistry = require("document/documentregistry")
local InputContainer = require("ui/widget/container/inputcontainer")
local UIManager = require("ui/uimanager")
local Dispatcher = require("dispatcher")
local logger = require("logger")
local _ = require("gettext+")
local OfflineAlertDialog = require("OfflineAlertDialog")

local Backend = require("Backend")
local CbzDocument = require("extensions/CbzDocument")
local ErrorDialog = require("ErrorDialog")
local LibraryView = require("LibraryView")
local MangaReader = require("MangaReader")
local UpdateChecker = require("UpdateChecker")
local Testing = require("testing")

require("RakuyomiShared")
require("utils/migrateSettings")()

local disable_logging = G_reader_settings:isTrue("rakuyomi_disable_logging")
if disable_logging then logger:setLevel(logger.levels.err) end

local Rakuyomi = InputContainer:extend({
  name = "rakuyomi"
})

-- Whether this KOReader session already started. It lives in the module and
-- not in the plugin instance: leaving a chapter opens a new FileManager with
-- a new plugin instance, and that must not count as a start.
local session_started = false

-- We can get initialized from two contexts:
-- - when the `FileManager` is initialized, we're called
-- - when the `ReaderUI` is initialized, we're also called
-- so we should register to the menu accordingly
function Rakuyomi:init()
  if self.ui.name == "ReaderUI" then
    -- KOReader started with a book, not in the file manager.
    session_started = true
    MangaReader:initializeFromReaderUI(self.ui)
  else
    self.ui.menu:registerToMainMenu(self)
  end

  CbzDocument:register(DocumentRegistry)
  Dispatcher:registerAction("start_library_view", {
    category = "none",
    event = "StartLibraryView",
    title = _("Rakuyomi"),
    general = true
  })

  Testing:init()
  Testing:emitEvent('initialized')
end

--- Opens the library when KOReader starts in the file manager, if enabled in
--- the settings. The FileManager sends Show to its plugins when it appears.
function Rakuyomi:onShow()
  if session_started then
    return
  end
  session_started = true

  if G_reader_settings:isTrue("rakuyomi_open_on_startup") then
    UIManager:scheduleIn(0, function()
      self:openLibraryView()
    end)
  end
end

function Rakuyomi:onStartLibraryView()
  if self.ui.name == "ReaderUI" then
    MangaReader:initializeFromReaderUI(self.ui)
  else
    self:openLibraryView()
  end
end

function Rakuyomi:addToMainMenu(menu_items)
  menu_items.rakuyomi = {
    text = _("Rakuyomi"),
    sorting_hint = "search",
    callback = function()
      self:openLibraryView()
    end
  }
end

function Rakuyomi:showErrorDialog()
  ErrorDialog:show(
    _("Oops!") .. _("Rakuyomi encountered an issue while starting up!") .. "\n" ..
    _("Here are some messages that might help identify the problem:") .. "\n\n" ..
    Backend.getLogs(),
    function()
      Backend.cleanup()
      Backend.getBackend()
    end
  )
end

---@class OpenOptions
---@field hideTopClose? boolean - Whether to hide the top close button
---@field focus_manga_id? string
---@field focus_manga_source_id? string
---@param options OpenOptions?
function Rakuyomi:openLibraryView(options)
  Backend.getBackend()
  if not Backend.getInitialized() then
    self:showErrorDialog()

    return
  end

  LibraryView:fetchAndShow(nil, nil, options)
  OfflineAlertDialog:showIfOffline()
  UpdateChecker:checkOnStart()
end

function Rakuyomi:openFromToolbar()
  self:openLibraryView()
end

return Rakuyomi
