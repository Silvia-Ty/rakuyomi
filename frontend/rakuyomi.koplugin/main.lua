local DocumentRegistry = require("document/documentregistry")
local InputContainer = require("ui/widget/container/inputcontainer")
local UIManager = require("ui/uimanager")
local ConfirmBox = require("ui/widget/confirmbox")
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

-- While the server is starting, Rakuyomi checks again this often. It is
-- scheduled, not a pause, so KOReader keeps working meanwhile.
local START_CHECK_INTERVAL_SECONDS = 1

-- The "Rakuyomi is starting" dialog while Rakuyomi waits for its server; nil
-- otherwise. It lives in the module: leaving a chapter creates a new plugin
-- instance, and opening Rakuyomi twice must not start two waits.
local start_dialog = nil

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

local function closeStartDialog()
  if start_dialog ~= nil then
    UIManager:close(start_dialog)
    start_dialog = nil
  end
end

--- Starts the backend if needed. An error raised while doing so is written to
--- the log with its traceback instead of taking KOReader down.
---@return boolean ok
---@return string|nil error The error message when starting raised one.
local function startBackend()
  local error_message
  local ok = xpcall(Backend.getBackend, function(err)
    error_message = tostring(err)
    logger.err("starting Rakuyomi failed:", debug.traceback(error_message, 2))
  end)

  return ok, error_message
end

---@class OpenOptions
---@field hideTopClose? boolean - Whether to hide the top close button
---@field focus_manga_id? string
---@field focus_manga_source_id? string

--- Opens the library once the server is ready. While the server starts
--- (Android: the Bridge app starts or loads its sources), a "Rakuyomi is
--- starting" dialog with a Cancel button covers KOReader: taps do not reach
--- the file browser, and Rakuyomi does not appear out of nowhere later.
--- Cancel leaves Rakuyomi closed.
---@param options OpenOptions?
function Rakuyomi:openLibraryView(options)
  if start_dialog ~= nil then
    -- Already waiting for the server.
    return
  end

  local wait_started_at = os.time()
  local cancelled = false

  local function check()
    if cancelled then
      return
    end

    local ok, error_message = startBackend()
    if not ok then
      closeStartDialog()
      ErrorDialog:show(_("Rakuyomi could not start.") .. "\n\n" .. error_message)

      return
    end

    if Backend.getInitialized() then
      if start_dialog ~= nil then
        logger.info("Rakuyomi server ready after", os.time() - wait_started_at, "s")
      end
      closeStartDialog()
      LibraryView:fetchAndShow(nil, nil, options)
      OfflineAlertDialog:showIfOffline()
      UpdateChecker:checkOnStart()

      return
    end

    local problem = Backend.getStartProblem()
    if problem == "starting" then
      if start_dialog == nil then
        logger.info("Rakuyomi server is starting, waiting for it")
        start_dialog = ConfirmBox:new({
          text = _("Rakuyomi is starting…"),
          icon = "notice-info",
          no_ok_button = true,
          dismissable = false,
          cancel_callback = function()
            cancelled = true
            start_dialog = nil
            logger.info("Rakuyomi start cancelled after", os.time() - wait_started_at, "s")
          end,
        })
        UIManager:show(start_dialog)
      end
      UIManager:scheduleIn(START_CHECK_INTERVAL_SECONDS, check)

      return
    end

    closeStartDialog()
    if problem == "unreachable" then
      -- android_platform already logged that the Bridge does not answer.
      ErrorDialog:show(_("Rakuyomi Bridge does not answer. Please open the Rakuyomi Bridge app."))
    else
      logger.err("Rakuyomi could not start:", Backend.getLogs())
      self:showErrorDialog()
    end
  end

  check()
end

function Rakuyomi:openFromToolbar()
  self:openLibraryView()
end

return Rakuyomi
