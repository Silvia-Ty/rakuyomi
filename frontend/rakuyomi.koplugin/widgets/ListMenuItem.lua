local Blitbuffer = require("ffi/blitbuffer")
local Button = require("ui/widget/button")
local Font = require("ui/font")
local FrameContainer = require("ui/widget/container/framecontainer")
local Geom = require("ui/geometry")
local HorizontalGroup = require("ui/widget/horizontalgroup")
local HorizontalSpan = require("ui/widget/horizontalspan")
local LeftContainer = require("ui/widget/container/leftcontainer")
local LineWidget = require("ui/widget/linewidget")
local OverlapGroup = require("ui/widget/overlapgroup")
local RightContainer = require("ui/widget/container/rightcontainer")
local Size = require("ui/size")
local TextWidget = require("ui/widget/textwidget")
local VerticalGroup = require("ui/widget/verticalgroup")
local Gesture = require("ui/gesturerange")

local ListStyle = require("widgets/ListStyle")
local ListMarking = require("widgets/ListMarking")

--- A list row: the text with an optional post_text after it and a
--- mandatory text on the right, and an optional second line below it
--- (smaller and gray, e.g. the repository of a source). A marked row
--- (see `ListMarking`) shows a check box in front and is grayed.
---
--- Used with a `MenuCustom` list (tap calls `menu:onMenuSelect(entry, pos)`,
--- hold `menu:onMenuHold(entry, pos)`) or on its own with `callback`.
--- @class ListMenuItem
--- @field padding any
--- @field font_size number?
--- @field infont_size number?
--- @field text string?
--- @field second_text string?
--- @field mandatory string?
--- @field post_text string?
--- @field mandatory_func fun():string?
--- @field mandatory_dim_func fun():boolean?
--- @field dim any
--- @field show_parent any
--- @field is_current boolean?
--- @field text_font_face string
--- @field mandatory_dim any
--- @field new any
local ListMenuItem = Button:extend {
  name = "list_menu_item",
  text_font_face = "smallinfofont",
  text_font_bold = false,
  bordersize = 0,
  padding = 0,
  margin = 0,
  background = Blitbuffer.COLOR_WHITE,
  single_line = true,
}

function ListMenuItem:init()
  if not self.padding_h then
    self.padding_h = self.padding
  end
  if not self.padding_v then
    self.padding_v = self.padding
  end

  local entry = self.entry or {}
  -- The frame below puts its padding on both sides of the content.
  local content_width = self.dimen.w - 2 * Size.padding.large
  -- In a list the row must fit the height the list gives it, padding and
  -- separator line included.
  local inner_h = self.dimen.h
  if self.menu and not self.callback then
    inner_h = self.dimen.h - 2 * Size.padding.default - (self.linesize or 0)
  end
  local font_size = self.font_size or 14
  local infont_size = self.infont_size or (font_size - 4)

  local face = Font:getFace(self.text_font_face, font_size)
  local info_face = Font:getFace(self.text_font_face, infont_size)
  local text_fgcolor = self.dim and ListStyle.MARKED_COLOR or Blitbuffer.COLOR_BLACK

  local text = (self.text or ""):gsub("\n", " ")
  if entry.marked then
    text = ListMarking.ICON .. "  " .. text
  end
  local second_text = self.second_text or entry.second_text

  local mandatory = self.mandatory_func and self.mandatory_func() or self.mandatory
  local mandatory_dim = self.mandatory_dim_func and self.mandatory_dim_func() or self.mandatory_dim

  local text_mandatory_padding = 0
  if mandatory then
    text_mandatory_padding = Size.span.horizontal_default
  end
  local mandatory_widget = TextWidget:new {
    text = mandatory or "",
    face = info_face,
    bold = false,
    fgcolor = mandatory_dim and Blitbuffer.COLOR_DARK_GRAY or nil,
  }
  local mandatory_w = mandatory_widget:getWidth()

  local available_width = content_width - text_mandatory_padding - mandatory_w

  local post_text_widget
  if self.post_text then
    post_text_widget = TextWidget:new {
      text = self.post_text,
      face = Font:getFace(self.text_font_face, infont_size),
      max_width = math.floor(available_width / 2),
      fgcolor = text_fgcolor,
    }
    available_width = available_width - post_text_widget:getWidth() - Size.padding.large * 2
  end

  local item_name = TextWidget:new {
    text = text,
    face = face,
    bold = self.bold or false,
    fgcolor = text_fgcolor,
  }
  if item_name:getWidth() > available_width then
    item_name:setMaxWidth(available_width)
  end

  local first_line = HorizontalGroup:new {
    item_name,
    post_text_widget and HorizontalSpan:new { width = Size.padding.large },
    post_text_widget,
  }
  local lines = first_line
  if second_text then
    lines = VerticalGroup:new {
      align = "left",
      first_line,
      TextWidget:new {
        text = second_text,
        face = Font:getFace(self.text_font_face, font_size - ListStyle.SECOND_LINE_FONT_DELTA),
        max_width = available_width,
        fgcolor = ListStyle.SECOND_LINE_COLOR,
      },
    }
  end

  local text_container = LeftContainer:new {
    dimen = Geom:new { w = content_width, h = inner_h },
    lines,
  }

  local mandatory_container = RightContainer:new {
    dimen = Geom:new { w = content_width, h = inner_h },
    mandatory_widget,
  }
  self.label_widget = OverlapGroup:new {
    dimen = Geom:new { w = content_width, h = inner_h },
    fgcolor = Blitbuffer.COLOR_WHITE,
    text_container,
    mandatory_container,
  }

  local frame_content = self.label_widget
  if self.linesize then
    -- The separator line under the row, like KOReader's menu rows.
    frame_content = VerticalGroup:new {
      self.label_widget,
      LineWidget:new {
        dimen = Geom:new { w = content_width, h = self.linesize },
        background = self.line_color or Blitbuffer.COLOR_DARK_GRAY,
      },
    }
  end

  self.frame = FrameContainer:new {
    bordersize = 0,
    padding = 0,
    padding_left = Size.padding.large,
    padding_right = Size.padding.large,
    padding_top = Size.padding.default,
    padding_bottom = Size.padding.default,
    background = Blitbuffer.COLOR_WHITE,
    dimen = Geom:new {
      x = 0, y = 0,
      w = self.dimen.w,
      h = self.dimen.h,
    },
    show_parent = self.show_parent,
    frame_content
  }

  self.dimen = self.frame:getSize()
  self[1] = self.frame

  if self.is_current then
    self.frame.invert = true
  end

  self.ges_events = {
    TapSelectButton = {
      Gesture:new {
        ges = "tap",
        range = self.dimen,
      },
    },
    HoldSelectButton = {
      Gesture:new {
        ges = "hold",
        range = self.dimen,
      },
    }
  }
end

--- Where on the row a gesture happened, as fractions of its size (the
--- list opens the hold menu for taps on the right edge).
--- @private
function ListMenuItem:gesturePosition(ges)
  return {
    x = (ges.pos.x - self.dimen.x) / self.dimen.w,
    y = (ges.pos.y - self.dimen.y) / self.dimen.h,
  }
end

function ListMenuItem:onTapSelectButton(arg, ges)
  if self.callback or not self.menu then
    return Button.onTapSelectButton(self, arg, ges)
  end
  self.menu:onMenuSelect(self.entry, self:gesturePosition(ges))
  return true
end

function ListMenuItem:onHoldSelectButton(arg, ges)
  if self.callback or not self.menu then
    return Button.onHoldSelectButton(self, arg, ges)
  end
  self.menu:onMenuHold(self.entry, self:gesturePosition(ges))
  return true
end

return ListMenuItem
