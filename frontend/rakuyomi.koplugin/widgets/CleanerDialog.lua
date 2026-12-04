local Blitbuffer = require("ffi/blitbuffer")
local Button = require("ui/widget/button")
local CenterContainer = require("ui/widget/container/centercontainer")
local Device = require("device")
local Font = require("ui/font")
local FrameContainer = require("ui/widget/container/framecontainer")
local Geom = require("ui/geometry")
local GestureRange = require("ui/gesturerange")
local HorizontalGroup = require("ui/widget/horizontalgroup")
local HorizontalSpan = require("ui/widget/horizontalspan")
local InputContainer = require("ui/widget/container/inputcontainer")
local Screen = Device.screen
local Size = require("ui/size")
local TextBoxWidget = require("ui/widget/textboxwidget")
local UIManager = require("ui/uimanager")
local VerticalGroup = require("ui/widget/verticalgroup")
local VerticalSpan = require("ui/widget/verticalspan")

--- The cleaner's mode picker: two long buttons ("Normal" and "Library") stacked,
--- with a small square "All" button to their left, so it is hard to hit by
--- accident. There is no cancel button; tapping outside of the dialog closes it.
---
--- @class CleanerDialog: InputContainer
--- @field text string Explanation shown above the buttons.
--- @field normal_text string
--- @field library_text string
--- @field all_text string
--- @field on_normal fun()
--- @field on_library fun()
--- @field on_all fun()
local CleanerDialog = InputContainer:extend {
  modal = true,
  text = "",
  normal_text = "",
  library_text = "",
  all_text = "",
  on_normal = function() end,
  on_library = function() end,
  on_all = function() end,
}

function CleanerDialog:init()
  local width = math.floor(math.min(Screen:getWidth(), Screen:getHeight()) * 0.9)
  local padding = Size.padding.large
  local inner_width = width - 2 * Size.border.window - 2 * padding
  local gap = Size.padding.default

  local description = TextBoxWidget:new {
    text = self.text,
    width = inner_width,
    face = Font:getFace("infofont"),
  }

  -- Measure how tall a button is, so the "All" button can be as tall as the two
  -- stacked ones and the square is really square.
  local probe = Button:new { text = self.normal_text, width = inner_width }
  local button_height = probe:getSize().h
  probe:free()

  local square = 2 * button_height + gap
  local long_width = inner_width - square - gap

  local function close_and(callback)
    return function()
      UIManager:close(self)
      callback()
    end
  end

  local normal_button = Button:new {
    text = self.normal_text,
    width = long_width,
    callback = close_and(self.on_normal),
    show_parent = self,
  }
  local library_button = Button:new {
    text = self.library_text,
    width = long_width,
    callback = close_and(self.on_library),
    show_parent = self,
  }
  local all_button = Button:new {
    text = self.all_text,
    width = square,
    height = square,
    background = Blitbuffer.COLOR_LIGHT_GRAY,
    callback = close_and(self.on_all),
    show_parent = self,
  }

  self.frame = FrameContainer:new {
    background = Blitbuffer.COLOR_WHITE,
    bordersize = Size.border.window,
    radius = Size.radius.window,
    padding = padding,
    VerticalGroup:new {
      align = "left",
      description,
      VerticalSpan:new { width = 2 * gap },
      HorizontalGroup:new {
        align = "top",
        all_button,
        HorizontalSpan:new { width = gap },
        VerticalGroup:new {
          align = "left",
          normal_button,
          VerticalSpan:new { width = gap },
          library_button,
        },
      },
    },
  }

  self[1] = CenterContainer:new {
    dimen = Screen:getSize(),
    self.frame,
  }

  self.ges_events = {
    TapClose = {
      GestureRange:new {
        ges = "tap",
        range = Geom:new { x = 0, y = 0, w = Screen:getWidth(), h = Screen:getHeight() },
      },
    },
  }

  if Device:hasKeys() then
    self.key_events = { Close = { { Device.input.group.Back } } }
  end
end

function CleanerDialog:onTapClose(__, ges)
  if ges.pos:notIntersectWith(self.frame.dimen) then
    UIManager:close(self)
  end

  return true
end

function CleanerDialog:onClose()
  UIManager:close(self)

  return true
end

function CleanerDialog:onShow()
  UIManager:setDirty(self, function()
    return "ui", self.frame.dimen
  end)
end

function CleanerDialog:onCloseWidget()
  UIManager:setDirty(nil, function()
    return "flashui", self.frame.dimen
  end)
end

return CleanerDialog
