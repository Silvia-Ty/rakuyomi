local ButtonDialog = require("ui/widget/buttondialog")
local UIManager = require("ui/uimanager")
local InfoMessage = require("ui/widget/infomessage")
local NetworkMgr = require("ui/network/manager")
local Trapper = require("ui/trapper")
local _ = require("gettext+")
local beforeWifi = require("utils/beforeWifi")

local Backend = require("Backend")
local ErrorDialog = require("ErrorDialog")
local LoadingDialog = require("LoadingDialog")

local UpdateChecker = {}

local PENDING_KEY = "rakuyomi_update_pending"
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

--- Runs once per KOReader session when rakuyomi opens. Shows an update
--- found earlier again without asking GitHub, or asks GitHub when the
--- interval set in the settings has passed. Stays silent when offline or
--- when the check fails.
function UpdateChecker:checkOnStart()
  if self.checked_this_session then
    return
  end
  self.checked_this_session = true

  local interval = INTERVALS[G_reader_settings:readSetting("rakuyomi_auto_update_check", "daily")]
  if interval == nil then
    return
  end

  local pending = G_reader_settings:readSetting(PENDING_KEY)
  if pending then
    if pending.current_version == installedVersion() then
      UIManager:nextTick(function()
        self:showUpdateDialog(pending)
      end)
      return
    end
    -- The plugin was updated in the meantime.
    G_reader_settings:delSetting(PENDING_KEY)
  end

  local last_check = G_reader_settings:readSetting(LAST_CHECK_KEY, 0)
  if os.time() - last_check < interval then
    return
  end
  if not NetworkMgr:isConnected() then
    return
  end

  -- Let the library draw first; the check asks GitHub and waits for it.
  UIManager:scheduleIn(1, function()
    G_reader_settings:saveSetting(LAST_CHECK_KEY, os.time())

    local response = Backend.checkForUpdates()
    if response.type == "ERROR" or not response.body.available then
      return
    end

    local update_info = response.body
    G_reader_settings:saveSetting(PENDING_KEY, {
      current_version = update_info.current_version,
      latest_version = update_info.latest_version,
      auto_installable = update_info.auto_installable,
    })
    self:showUpdateDialog(update_info)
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
  if not update_info.available then
    G_reader_settings:delSetting(PENDING_KEY)
    UIManager:show(InfoMessage:new {
      text = _("You're running the latest version!")
    })
    return
  end

  self:showUpdateDialog(update_info)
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
