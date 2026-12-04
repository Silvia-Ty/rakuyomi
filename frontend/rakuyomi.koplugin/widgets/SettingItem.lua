local Blitbuffer = require("ffi/blitbuffer")
local Font = require("ui/font")
local Geom = require("ui/geometry")
local GestureRange = require("ui/gesturerange")
local InputContainer = require("ui/widget/container/inputcontainer")
local LineWidget = require("ui/widget/linewidget")
local Screen = require("device").screen
local Size = require("ui/size")
local TextBoxWidget = require("ui/widget/textboxwidget")
local UIManager = require("ui/uimanager")
local VerticalGroup = require("ui/widget/verticalgroup")
local VerticalSpan = require("ui/widget/verticalspan")

local SettingItemValue = require("widgets/SettingItemValue")
local SpacedBetweenHorizontalGroup = require("widgets/SpacedBetweenHorizontalGroup")

local SETTING_ITEM_FONT_SIZE = 18

--- @class SettingItem: { [any]: any }
--- @field value_definition ValueDefinition
local SettingItem = InputContainer:extend {
  show_parent = nil,
  width = nil,
  label = nil,
  value_definition = nil,
  value = nil,
  on_value_changed_callback = nil,
  source_id = nil,
  -- A disabled item is shown in gray and ignores taps (e.g. a size that only
  -- matters while another setting is switched on).
  enabled = true,
}

function SettingItem:init()
  self.show_parent = self.show_parent or self
  self.width = self.width or Screen:getWidth()

  -- Leave a gap between the label and the value, so it is clear where one ends.
  local column_gap = Screen:scaleBySize(16)

  self.label_widget = TextBoxWidget:new {
    -- REFACT `text` setting definitions usually have the `placeholder` field as a replacement for
    -- `title`, however this is a implementation detail of Aidoku's extensions and it shouldn't
    -- leak here
    text = self.label,
    face = Font:getFace("cfont", SETTING_ITEM_FONT_SIZE),
    width = math.floor(self.width / 2) - column_gap,
    fgcolor = self.enabled and Blitbuffer.COLOR_BLACK or Blitbuffer.COLOR_DARK_GRAY,
  }

  self.value_widget = SettingItemValue:new {
    disabled = not self.enabled,
    show_parent = self.show_parent,
    value_definition = self.value_definition,
    max_width = math.floor(self.width / 2),
    value = self.value,
    source_id = self.source_id,
    on_value_changed_callback = function(new_value)
      return self:onValueChanged(new_value)
    end,
  }

  self.row = SpacedBetweenHorizontalGroup:new {
    width = self.width,
    self.label_widget,
    self.value_widget,
  }

  -- Some air above and below each row and a thin line under it, so it is easy to
  -- see which value on the right belongs to which text on the left.
  local row_padding = Size.padding.default
  self[1] = VerticalGroup:new {
    align = "left",
    VerticalSpan:new { width = row_padding },
    self.row,
    VerticalSpan:new { width = row_padding },
    LineWidget:new {
      background = Blitbuffer.COLOR_LIGHT_GRAY,
      dimen = Geom:new { w = self.width, h = Size.line.thin },
    },
  }

  -- Make the whole row tappable, forwarding taps to the value widget.
  self.ges_events = {
    Tap = {
      GestureRange:new {
        ges = "tap",
        range = function()
          return self.dimen
        end
      }
    },
  }
end

--- @param enabled boolean
function SettingItem:setEnabled(enabled)
  if self.enabled == enabled then
    return
  end

  self.enabled = enabled
  self.label_widget:free()
  self:init()
  UIManager:setDirty(self.show_parent, "ui")
end

--- @private
function SettingItem:onTap()
  if not self.enabled then
    return true
  end

  return self.value_widget:onTap()
end

--- @private
function SettingItem:onValueChanged(new_value)
  -- The layouts are cached, so we clear them
  self.row:resetLayout()
  self[1]:resetLayout()

  UIManager:setDirty(self.show_parent, "ui")

  return self.on_value_changed_callback(new_value)
end

return SettingItem
