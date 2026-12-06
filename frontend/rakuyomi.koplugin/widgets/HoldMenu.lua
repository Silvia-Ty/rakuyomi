--- The menu a list shows when a row is held (and the details of a
--- source): its information on top, the actions below. It is as large as
--- its content, the same in every list; information taller than
--- `ListStyle.HOLD_MENU_INFO_MAX_RATIO` of the screen scrolls, so the menu
--- never gets taller than the screen.
---
--- A list describes it in `menu:holdMenu(item)`:
---   { title = "line\nline", rows = { { action, action }, { action } } }
--- An action is `{ text = string | text_func = fn, callback = fn,
--- enabled = bool? }`. The menu closes itself before an action runs.
local ButtonDialog = require("ui/widget/buttondialog")
local ScrollTextWidget = require("ui/widget/scrolltextwidget")
local TextBoxWidget = require("ui/widget/textboxwidget")
local UIManager = require("ui/uimanager")
local Screen = require("device").screen
local _ = require("gettext+")

local ListStyle = require("widgets/ListStyle")

local HoldMenu = {}

--- Puts the information on top of the dialog: as its title when it fits,
--- otherwise in a scrolling box of the highest allowed size.
local function setInfo(dialog, text)
  local width = dialog:getAddedWidgetAvailableWidth()
  local max_height = math.floor(Screen:getHeight() * ListStyle.HOLD_MENU_INFO_MAX_RATIO)
  local measure = TextBoxWidget:new {
    text = text,
    width = width,
    face = dialog.info_face,
    for_measurement_only = true,
  }
  local height = measure:getSize().h
  measure:free()

  if height <= max_height then
    dialog:setTitle(text)
    return
  end
  local box = ScrollTextWidget:new {
    text = text,
    width = width,
    height = max_height,
    face = dialog.info_face,
    dialog = dialog,
  }
  box.not_focusable = true
  dialog:addWidget(box)
end

--- @param spec table
function HoldMenu.show(spec)
  local dialog
  local rows = {}
  for __, actions in ipairs(spec.rows or {}) do
    local row = {}
    for __, action in ipairs(actions) do
      row[#row + 1] = {
        text = action.text,
        text_func = action.text_func,
        enabled = action.enabled,
        callback = function()
          UIManager:close(dialog)
          action.callback()
        end,
      }
    end
    rows[#rows + 1] = row
  end
  -- ButtonDialog takes its width from its buttons: without any, the
  -- information would get a width below zero. A menu without actions
  -- gets the one to close it.
  if #rows == 0 then
    rows[1] = { {
      text = _("Close"),
      callback = function() UIManager:close(dialog) end,
    } }
  end
  dialog = ButtonDialog:new {
    title_align = spec.title and "left" or nil,
    buttons = rows,
  }
  if spec.title then
    setInfo(dialog, spec.title)
  end
  UIManager:show(dialog)
  return dialog
end

return HoldMenu
