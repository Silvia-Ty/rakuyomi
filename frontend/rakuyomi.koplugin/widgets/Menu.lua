local BaseMenu = require("ui/widget/menu")
local NetworkMgr = require("ui/network/manager")
local logger = require("logger")
local _ = require("gettext+")

local HoldMenu = require("widgets/HoldMenu")
local Icons = require("Icons")
local ListMarking = require("widgets/ListMarking")
local ListTitleBar = require("widgets/ListTitleBar")
local TopZoneHandler = require("widgets/TopZoneHandler")

--- The base of every list. A list describes what it needs and the
--- building blocks build it:
--- - `titleButtons()`: its title bar buttons (see `ListTitleBar`),
---   `titleText()`: its title when it is not the fixed `title`;
--- - `holdMenu(item)`: the menu of a held row (see `HoldMenu`);
--- - `markKey(item)` and `markAction()`: marking rows (see `ListMarking`).
local Menu = BaseMenu:extend {
  with_context_menu = false,
}

function Menu:init()
  if self.with_context_menu then
    self.align_baselines = true
  end

  self:updateOfflineSubtitle(true)

  BaseMenu.init(self)
  TopZoneHandler.enableTopZoneHandler(self)
  ListTitleBar.apply(self)
end

--- Rebuilds the title bar buttons and places the title again, after a
--- count, an enabled state or the title changed.
function Menu:refreshTitleBar()
  ListTitleBar.apply(self)
end

--- Sets the marked state of every row of a list that marks rows.
--- @protected
function Menu:decorateItems()
  if not self.markKey then return end
  for __, item in ipairs(self.item_table) do
    ListMarking.decorate(self, item)
  end
end

function Menu:updateItems(select_number)
  self:decorateItems()
  for __, item in ipairs(self.item_table) do
    if self.with_context_menu and item.select_enabled ~= false then
      item.mandatory = (item.mandatory and (item.mandatory .. " ") or "") .. Icons.FA_ELLIPSIS_VERTICAL
    end
  end

  BaseMenu.updateItems(self, select_number)
end

function Menu:onMenuSelect(entry, pos)
  if entry.select_enabled == false then
    return true
  end

  local selected_context_menu = pos ~= nil and pos.x > 0.8

  if selected_context_menu then
    self:onContextMenuChoice(entry, pos)
  else
    self:onPrimaryMenuChoice(entry, pos)
  end
end

function Menu:onMenuHold(entry, pos)
  self:onContextMenuChoice(entry, pos)
end

--- A markable row is marked or unmarked; otherwise the entry's callback
--- runs, or, without one, the hold menu opens.
--- Override this function to change the behavior.
function Menu:onPrimaryMenuChoice(entry, pos)
  if self.markKey and ListMarking.toggle(self, entry) then
    return true
  end
  if entry.callback then
    entry.callback()
  elseif self.holdMenu then
    self:onContextMenuChoice(entry, pos)
  end

  return true
end

--- Shows the hold menu the list describes for the row.
function Menu:onContextMenuChoice(entry, _)
  local spec = self.holdMenu and self:holdMenu(entry)
  if spec then
    HoldMenu.show(spec)
  end
  return true
end

---@private
function Menu:onNetworkConnected()
  logger.info("Menu:onNetworkConnected()")

  self:updateOfflineSubtitle()
end

---@private
function Menu:onNetworkDisconnected()
  logger.info("Menu:onNetworkDisconnected()")

  self:updateOfflineSubtitle()
end

---@private
function Menu:updateOfflineSubtitle(skip_reinit)
  if NetworkMgr:isConnected() then
    self.subtitle = nil
  else
    self.subtitle = Icons.WIFI_OFF .. " " .. _("Offline mode")
  end

  if not skip_reinit then
    BaseMenu.init(self)
    ListTitleBar.apply(self)
  end
end

return Menu
