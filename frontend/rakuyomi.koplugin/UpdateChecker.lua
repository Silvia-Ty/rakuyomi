local ButtonDialog = require("ui/widget/buttondialog")
local UIManager = require("ui/uimanager")
local InfoMessage = require("ui/widget/infomessage")
local NetworkMgr = require("ui/network/manager")
local Trapper = require("ui/trapper")
local _ = require("gettext+")
local beforeWifi = require("utils/beforeWifi")
local ffiutil = require("ffi/util")
local logger = require("logger")
local rapidjson = require("rapidjson")

local Backend = require("Backend")
local ErrorDialog = require("ErrorDialog")
local LoadingDialog = require("LoadingDialog")

local UpdateChecker = {}

local PENDING_KEY = "rakuyomi_update_pending"
local BRIDGE_PENDING_KEY = "rakuyomi_bridge_update_pending"
local LAST_CHECK_KEY = "rakuyomi_update_last_check"
local INTERVALS = {
  always = 0,
  daily = 24 * 60 * 60,
  weekly = 7 * 24 * 60 * 60,
}

--- Reads the installed plugin version from BUILD_INFO.json, without the
--- leading "v". Returns nil when the file is missing or unreadable.
local function installedVersion()
  local dir = debug.getinfo(1, "S").source:match("^@(.*/)") or "./"
  local file = io.open(dir .. "BUILD_INFO.json", "r")
  if not file then
    return nil
  end
  local content = file:read("*a")
  file:close()
  return content:match('"version"%s*:%s*"v?([^"]+)"')
end

--- Shows the hint that the installed Rakuyomi Bridge is outdated. The
--- plugin cannot update the Bridge, it is a separate Android app.
function UpdateChecker:showBridgeHint()
  UIManager:show(InfoMessage:new {
    text = _("Your Bridge version is outdated. Please update the Rakuyomi Bridge app."),
  })
end

--- Remembers or forgets the found updates, so that after "Later" they are
--- offered again on the next start without asking GitHub.
--- @param update_info UpdateInfo
local function rememberUpdates(update_info)
  if update_info.available then
    G_reader_settings:saveSetting(PENDING_KEY, {
      current_version = update_info.current_version,
      latest_version = update_info.latest_version,
      auto_installable = update_info.auto_installable,
    })
  else
    G_reader_settings:delSetting(PENDING_KEY)
  end

  if update_info.bridge then
    G_reader_settings:saveSetting(BRIDGE_PENDING_KEY, {
      current_version = update_info.bridge.current_version,
      latest_version = update_info.bridge.latest_version,
    })
  else
    G_reader_settings:delSetting(BRIDGE_PENDING_KEY)
  end
end

--- Shows what a check found: the plugin update dialog and, on top of it,
--- the Bridge hint.
--- @param update_info UpdateInfo
function UpdateChecker:showFoundUpdates(update_info)
  if update_info.available then
    self:showUpdateDialog(update_info)
  end
  if update_info.bridge then
    self:showBridgeHint()
  end
end

--- Runs once per KOReader session when rakuyomi opens. Shows updates found
--- earlier again without asking GitHub, or asks GitHub when the interval
--- set in the settings has passed. Stays silent when offline or when the
--- check fails.
function UpdateChecker:checkOnStart()
  if self.checked_this_session then
    return
  end
  self.checked_this_session = true

  local interval = INTERVALS[G_reader_settings:readSetting("rakuyomi_auto_update_check", "daily")]
  if interval == nil then
    return
  end

  local found = { available = false }

  local pending = G_reader_settings:readSetting(PENDING_KEY)
  if pending then
    if pending.current_version == installedVersion() then
      found = {
        available = true,
        current_version = pending.current_version,
        latest_version = pending.latest_version,
        auto_installable = pending.auto_installable,
      }
    else
      -- The plugin was updated in the meantime.
      G_reader_settings:delSetting(PENDING_KEY)
    end
  end

  local bridge_pending = G_reader_settings:readSetting(BRIDGE_PENDING_KEY)
  if bridge_pending then
    if bridge_pending.current_version == Backend.getBridgeVersion() then
      found.bridge = bridge_pending
    else
      -- The Bridge was updated in the meantime.
      G_reader_settings:delSetting(BRIDGE_PENDING_KEY)
    end
  end

  if found.available or found.bridge then
    UIManager:nextTick(function()
      self:showFoundUpdates(found)
    end)
    return
  end

  local last_check = G_reader_settings:readSetting(LAST_CHECK_KEY, 0)
  if os.time() - last_check < interval then
    return
  end
  if not NetworkMgr:isConnected() then
    return
  end

  -- Let the library draw first. The check asks GitHub and waits for the
  -- answer, so it runs in a subprocess: KOReader keeps reacting to taps.
  UIManager:scheduleIn(1, function()
    G_reader_settings:saveSetting(LAST_CHECK_KEY, os.time())

    local pid, read_fd = ffiutil.runInSubProcess(function(_, write_fd)
      ffiutil.writeToFD(write_fd, rapidjson.encode(Backend.checkForUpdates()), true)
    end, true)
    if not pid then
      logger.warn("rakuyomi: update check: subprocess could not be started")
      return
    end
    logger.dbg("rakuyomi: update check started in subprocess", pid)

    -- Collects the finished subprocess, so it does not stay a zombie.
    local function reap()
      if not ffiutil.isSubProcessDone(pid) then
        UIManager:scheduleIn(0.5, reap)
      end
    end
    local function poll()
      local done = ffiutil.isSubProcessDone(pid)
      if not done and ffiutil.getNonBlockingReadSize(read_fd) == 0 then
        UIManager:scheduleIn(0.5, poll)
        return
      end
      -- The subprocess writes its whole answer and exits, so reading up
      -- to the end does not wait long.
      local output = ffiutil.readAllFromFD(read_fd)
      if not done then
        reap()
      end

      local response = output ~= "" and rapidjson.decode(output) or nil
      logger.dbg("rakuyomi: update check finished:", response and response.type or "no answer")
      if not response or response.type ~= "SUCCESS" then
        return
      end
      rememberUpdates(response.body)
      self:showFoundUpdates(response.body)
    end
    UIManager:scheduleIn(0.5, poll)
  end)
end

function UpdateChecker:checkForUpdates()
  beforeWifi(function()
    self:_checkForUpdates()
  end)
end

function UpdateChecker:_checkForUpdates()
  if not NetworkMgr:isConnected() then
    ErrorDialog:show(_("Cannot check for updates while offline"))
    return
  end

  local response = Backend.checkForUpdates()

  if response.type == "ERROR" then
    ErrorDialog:show(response.message)
    return
  end

  --- @type UpdateInfo
  local update_info = response.body
  rememberUpdates(update_info)

  if not update_info.available and not update_info.bridge then
    UIManager:show(InfoMessage:new {
      text = _("You're running the latest version!")
    })
    return
  end

  self:showFoundUpdates(update_info)
end

--- Shows the dialog offering the given update.
--- @param update_info UpdateInfo
function UpdateChecker:showUpdateDialog(update_info)
  local dialog

  local dialog_title
  local buttons
  if update_info.auto_installable then
    dialog_title = string.format(
      _("A newer version was found.") .. "\n" .. _("You're currently running version ") .. "%s." .. "\n\n" .. _("Would you like to update now?"),
      update_info.current_version or "unknown"
    )

    buttons = {
      {
        {
          text = _("Later"),
          callback = function()
            UIManager:close(dialog)
          end
        },
        {
          text = _("Update Now"),
          callback = function()
            UIManager:close(dialog)
            self:installUpdate(update_info.latest_version)
          end
        }
      }
    }
  else
    dialog_title = string.format(
      _("A newer version was found.") .. "\n" .. _("You're currently running version ") .. "%s." .. "\n\n" ..
      _("This update cannot be installed automatically") .. ", " .. _("please visit the user guide for instructions."),
      update_info.current_version or "unknown"
    )

    buttons = {
      {
        {
          text = _("OK"),
          callback = function()
            UIManager:close(dialog)
          end
        }
      }
    }
  end

  dialog = ButtonDialog:new {
    title = dialog_title,
    buttons = buttons
  }

  UIManager:show(dialog)
end

function UpdateChecker:installUpdate(version)
  Trapper:wrap(function()
    local response = LoadingDialog:showAndRun(
      _("Updating rakuyomi, please wait..."),
      function()
        -- The dialog may come from an earlier check; install the newest
        -- release instead if one came out since, unless it needs a manual
        -- update.
        local check = Backend.checkForUpdates()
        if check.type ~= "ERROR" and check.body.available and check.body.auto_installable then
          version = check.body.latest_version
        end

        return Backend.installUpdate(version)
      end
    )

    if response.type == "ERROR" then
      ErrorDialog:show(response.message)
      return
    end

    G_reader_settings:delSetting(PENDING_KEY)

    local dialog
    -- Show success and prompt for restart
    local buttons = {
      {
        {
          text = _("Restart Now"),
          callback = function()
            UIManager:close(dialog)

            self:showMessageAndRestart()
          end
        }
      }
    }

    dialog = ButtonDialog:new {
      title = _("The update has been installed successfully") .. ". " .. _("KOReader needs to be restarted to apply the changes."),
      buttons = buttons
    }

    UIManager:show(dialog)
  end)
end

function UpdateChecker:showMessageAndRestart()
  UIManager:show(InfoMessage:new {
    text = _("Restarting..."),
    dismissable = false,
  })

  UIManager:nextTick(function()
    UIManager:restartKOReader()
  end)
end

return UpdateChecker
