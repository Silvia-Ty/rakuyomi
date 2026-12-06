--- Builds the title bar buttons of a list on top of KOReader's own
--- TitleBar (which the Menu creates): one group of buttons on the left, one
--- on the right next to KOReader's close button, all of the same size.
--- The title gets the room between the two groups and is centered in it;
--- when it does not fit, its font is made smaller first and only then the
--- title is cut with "…".
---
--- A list describes its buttons in `menu:titleButtons()`:
---   { left = { button, ... }, right = { button, ... }, close = false? }
--- A button is
---   { icon = "<KOReader icon>" | glyph = "<font glyph>",
---     count = number?, callback = fn, hold_callback = fn?, enabled = bool? }
--- A count (glyph buttons only) is shown next to the button when above 0.
local Button = require("ui/widget/button")
local Font = require("ui/font")
local HorizontalGroup = require("ui/widget/horizontalgroup")
local HorizontalSpan = require("ui/widget/horizontalspan")
local IconButton = require("ui/widget/iconbutton")
local TextWidget = require("ui/widget/textwidget")

local ListStyle = require("widgets/ListStyle")

local ListTitleBar = {}

--- @return any widget
local function makeButton(spec, menu)
  local size = ListStyle.iconSize()
  local padding = ListStyle.BUTTON_PADDING
  local enabled = spec.enabled ~= false
  local has_count = spec.count ~= nil and spec.count > 0
  local callback = spec.callback
  if spec.icon then
    return IconButton:new {
      icon = spec.icon,
      width = size,
      height = size,
      padding = padding,
      enabled = enabled,
      callback = callback,
      hold_callback = spec.hold_callback,
      show_parent = menu.show_parent,
    }
  end

  local text = spec.glyph or ""
  local font_size = ListStyle.GLYPH_FONT_SIZE
  if has_count then
    text = text .. " " .. spec.count
  end
  -- As wide as its text, at least as wide as an icon button.
  local measure = TextWidget:new { text = text, face = Font:getFace("cfont", font_size) }
  local width = math.max(size, measure:getWidth())
  measure:free()
  return Button:new {
    text = text,
    bordersize = 0,
    padding = padding,
    width = width + 2 * padding,
    height = size,
    text_font_size = font_size,
    text_font_bold = false,
    enabled = enabled,
    callback = callback,
    hold_callback = spec.hold_callback,
    show_parent = menu.show_parent,
  }
end

--- @return any group, any first_button
local function makeGroup(specs, menu)
  local group = HorizontalGroup:new { align = "center" }
  local first
  for __, spec in ipairs(specs or {}) do
    local button = makeButton(spec, menu)
    first = first or button
    table.insert(group, button)
  end
  return group, first
end

--- Puts the title between the button groups, shrinking its font first.
--- @private
function ListTitleBar.placeTitle(menu)
  local title_bar = menu.title_bar
  local state = menu._list_title_bar
  if not state then return end

  local text = menu.titleText and menu:titleText() or menu.title or ""
  local padding = title_bar.title_h_padding
  local left = state.left:getSize().w + padding
  local right = state.right:getSize().w + padding
  local room = math.max(1, title_bar.width - left - right)

  local old = title_bar.title_widget
  local base = state.title_face or old.face
  state.title_face = base
  local min_size = math.floor(base.orig_size * ListStyle.TITLE_MIN_FONT_RATIO)
  local widget
  for size = base.orig_size, min_size, -1 do
    widget = TextWidget:new {
      text = text,
      face = Font:getFace(base.orig_font, size),
      padding = 0,
    }
    if widget:getWidth() <= room or size == min_size then
      break
    end
    widget:free()
  end
  widget:setMaxWidth(room)

  for i, child in ipairs(title_bar.title_group) do
    if child == old then
      title_bar.title_group[i] = widget
    end
  end
  old:free()
  title_bar.title_widget = widget
  title_bar.title = text
  title_bar.title_group:resetLayout()
  title_bar.title_group.overlap_align = nil
  title_bar.title_group.overlap_offset = { left + math.floor((room - widget:getWidth()) / 2), 0 }
end

--- Builds (or rebuilds) the buttons described by `menu:titleButtons()`
--- and places the title. Call again whenever a count, an enabled state or
--- the title changes.
function ListTitleBar.apply(menu)
  local title_bar = menu.title_bar
  if not title_bar or not menu.titleButtons then return end
  local spec = menu:titleButtons()

  local state = menu._list_title_bar
  if state and state.title_bar == title_bar then
    for i = #title_bar, 1, -1 do
      if title_bar[i] == state.left or title_bar[i] == state.right then
        table.remove(title_bar, i)
      end
    end
    state.left:free()
    state.right:free()
  else
    state = { title_bar = title_bar, close = title_bar.right_button }
    menu._list_title_bar = state
  end

  -- KOReader's close button stays; hidden when the list asks for it.
  local close_index
  for i, child in ipairs(title_bar) do
    if child == state.close then close_index = i end
  end
  local close_width = 0
  if spec.close == false then
    if close_index then
      table.remove(title_bar, close_index)
      close_index = nil
    end
  elseif state.close then
    -- Only the visible icon: its tap zone reaches further left, but the
    -- groups come first in the title bar and get their taps.
    close_width = state.close.width + 2 * ListStyle.BUTTON_PADDING
  end

  local left, first_left = makeGroup(spec.left, menu)
  local right = makeGroup(spec.right, menu)
  table.insert(right, HorizontalSpan:new { width = close_width })
  right.overlap_align = "right"
  state.left, state.right = left, right

  local at = close_index or (#title_bar + 1)
  table.insert(title_bar, at, right)
  table.insert(title_bar, at, left)
  title_bar.left_button = first_left
  title_bar.right_button = spec.close ~= false and state.close or nil

  ListTitleBar.placeTitle(menu)
end

return ListTitleBar
