local UIManager = require("ui/uimanager")
local ConfirmBox = require("ui/widget/confirmbox")
local logger = require("logger")
local _ = require("gettext+")

local Backend = require("Backend")
local ErrorDialog = require("ErrorDialog")

-- While the server is starting, Rakuyomi checks again this often. It is
-- scheduled, not a pause, so KOReader keeps working meanwhile.
local START_CHECK_INTERVAL_SECONDS = 1

-- The "Rakuyomi is starting" dialog while Rakuyomi waits for its server; nil
-- otherwise. It lives in the module: leaving a chapter creates a new plugin
-- instance, and opening Rakuyomi twice must not start two waits.
local start_dialog = nil

local BackendStart = {}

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

--- Shows why the backend did not start, with its last log lines and a button
--- to try again.
function BackendStart.showStartErrorDialog()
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

--- Runs `on_ready` once the server is ready. While the server starts
--- (Android: the Bridge app starts or loads its sources), a "Rakuyomi is
--- starting" dialog with a Cancel button covers KOReader: taps do not reach
--- what is below it, and Rakuyomi does not appear out of nowhere later.
--- Cancel leaves Rakuyomi closed and `on_ready` is not run. When the server
--- does not start, a message or an error dialog explains why.
---@param on_ready fun()
function BackendStart.whenReady(on_ready)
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
      on_ready()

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
      BackendStart.showStartErrorDialog()
    end
  end

  check()
end

return BackendStart
