local GestureRange = require("ui/gesturerange")
local VerticalGroup = require("ui/widget/verticalgroup")
local VerticalSpan = require("ui/widget/verticalspan")
local Size = require("ui/size")
local TextWidget = require("ui/widget/textwidget")
local MenuItemRaw = require("MenuItem")
local Device = require("device")
local Font = require("ui/font")
local FrameContainer = require("ui/widget/container/framecontainer")
local CenterContainer = require("ui/widget/container/centercontainer")
local Geom = require("ui/geometry")
local Blitbuffer = require("ffi/blitbuffer")
local HorizontalGroup = require("ui/widget/horizontalgroup")
local HorizontalSpan = require("ui/widget/horizontalspan")
local TextBoxWidget = require("ui/widget/textboxwidget")
local Icons = require("Icons")

local MenuItemCover = require("patch/MenuItemCover")

local Screen = Device.screen

local MenuItemGrid = MenuItemRaw:extend {}

function MenuItemGrid:init()
  self.content_width = self.dimen.w - 2 * Size.padding.fullscreen
  self.content_height = self.dimen.h - 2 * Size.padding.fullscreen

  self.ges_events = {
    TapSelect = {
      GestureRange:new {
        ges = "tap",
        range = self.dimen,
      },
    },
    HoldSelect = {
      GestureRange:new {
        ges = self.handle_hold_on_hold_release and "hold_release" or "hold",
        range = self.dimen,
      },
    },
  }

  local show_title = G_reader_settings:readSetting("rakuyomi_grid_show_title", true)
  local show_metadata = G_reader_settings:readSetting("rakuyomi_grid_show_metadata", true)
  local content
  if self.entry.info_callback then
    content = self:searchResultContent(show_title, show_metadata)
  else
    content = self:coverContent(show_title, show_metadata)
  end

  self._underline_container = FrameContainer:new {
    padding = 0,
    bordersize = 0,
    HorizontalGroup:new {
      HorizontalSpan:new { width = 3 },
      VerticalGroup:new {
        VerticalSpan:new { width = 3 },
        content,
        VerticalSpan:new { width = 3 },
      },
      HorizontalSpan:new { width = 3 },
    },
  }

  self[1] = FrameContainer:new {
    width = self.dimen.w,
    height = self.dimen.h,
    padding = 0,
    margin = 0, -- remove margin to ensure full 1/3 width
    color = Blitbuffer.TRANSPARENT,
    bordersize = 0,
    self._underline_container,
  }
end

function MenuItemGrid:searchResultContent(show_title, show_metadata)
  local width = self.dimen.w - 6
  local height = self.dimen.h - 6
  local size = math.max(1, math.min(Screen:scaleBySize(40), math.floor(width / 3), math.floor(height / 3)))
  local max_font_size = math.max(1, TextBoxWidget:getFontSizeToFitHeight(math.floor(height / 6), 1))
  local title_face = Font:getFace(self.font, math.min(self.font_size, max_font_size))
  local info_face = Font:getFace(self.infont, math.min(self.infont_size, max_font_size))

  local metadata_width = width - 2 * size
  local metadata = HorizontalSpan:new { width = metadata_width }
  if show_metadata and self.mandatory and self.mandatory ~= "" then
    metadata = CenterContainer:new {
      dimen = Geom:new { w = metadata_width, h = size },
      TextWidget:new {
        text = self.mandatory,
        face = info_face,
        max_width = metadata_width,
      },
    }
  end
  local actions = HorizontalGroup:new {
    align = "center",
    MenuItemRaw.newActionButton(Icons.INFO, size, self.show_parent, self.entry.info_callback),
    metadata,
    MenuItemRaw.newActionButton(Icons.FA_ELLIPSIS_VERTICAL, size, self.show_parent, function()
      self.menu:onContextMenuChoice(self.entry)
    end),
  }

  local labels = VerticalGroup:new {
    align = "center",
    show_title and TextWidget:new {
      text = self.text:gsub("\n", " "),
      face = title_face,
      max_width = width,
      bold = self.bold,
    } or nil,
  }
  if self.entry.source_text then
    table.insert(labels, TextWidget:new {
      text = self.entry.source_text:gsub("\n", " "),
      face = info_face,
      max_width = width,
    })
  end
  table.insert(labels, actions)

  return VerticalGroup:new {
    align = "center",
    MenuItemCover.genCover(self, width, math.max(1, height - labels:getSize().h)),
    labels,
  }
end

function MenuItemGrid:coverContent(show_title, show_metadata)
  local text_height
  if show_title then
    text_height = Screen:scaleBySize(44)
  elseif show_metadata then
    text_height = Screen:scaleBySize(20)
  else
    text_height = 0
  end

  local img_width = self.dimen.w - 6
  local img_height = self.dimen.h - text_height - 12 - 6 -- padding y = 3

  -- Main text (Title)
  local title_widget
  if show_title then
    self.face = Font:getFace(self.font, self.font_size)
    title_widget = TextWidget:new {
      text = self.text,
      face = self.face,
      max_width = self.dimen.w - 6,
      padding = 0,
      bold = self.bold,
      fgcolor = self.dim and Blitbuffer.COLOR_DARK_GRAY or nil,
    }
  else
    title_widget = VerticalSpan:new { width = 0 }
  end

  -- Unread count / Mandatory info
  local mandatory_widget
  if show_metadata then
    local mandatory = self.mandatory_func and self.mandatory_func() or self.mandatory
    if mandatory and mandatory ~= "" then
      mandatory_widget = TextWidget:new {
        text = mandatory,
        face = Font:getFace(self.infont, self.infont_size),
        bold = self.bold,
        fgcolor = Blitbuffer.COLOR_BLACK,
      }
      -- Wrap mandatory in a small frame for better visibility over covers
      mandatory_widget = FrameContainer:new {
        padding = 0,
        bordersize = 0,
        background = Blitbuffer.COLOR_WHITE,
        color = Blitbuffer.TRANSPARENT,
        mandatory_widget
      }
    end
  end

  local cover_widget = MenuItemCover.genCover(self, img_width, img_height)

  local main_content = FrameContainer:new {
    padding = 0,
    bordersize = 0,
    VerticalGroup:new {
      VerticalGroup:new {
        align = "center",
        cover_widget,
      },
      title_widget,
    }
  }

  if mandatory_widget then
    return VerticalGroup:new {
      main_content,
      mandatory_widget
    }
  end
  return main_content
end

return MenuItemGrid
