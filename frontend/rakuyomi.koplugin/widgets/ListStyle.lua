--- The sizes, spacing, fonts and colors of every list (title bar buttons,
--- rows, hold menus). Lists never set their own numbers; they all come
--- from here.
local Blitbuffer = require("ffi/blitbuffer")
local Screen = require("device").screen

local DGENERIC_ICON_SIZE = G_defaults:readSetting("DGENERIC_ICON_SIZE")

local ListStyle = {
  -- Title bar icons, relative to KOReader's generic icon size (the size
  -- the library's icons always had).
  ICON_SIZE_RATIO = 0.6,
  -- Padding around a title bar button, like KOReader's TitleBar.
  BUTTON_PADDING = Screen:scaleBySize(11),
  -- Font size of a glyph used as a title bar button (filter, mark, ...),
  -- so it is as tall as a KOReader icon.
  GLYPH_FONT_SIZE = 22,
  -- Font size of the count next to a title bar button.
  COUNT_FONT_SIZE = 16,
  -- Smallest title font, relative to the normal one, before the title is
  -- cut with "…".
  TITLE_MIN_FONT_RATIO = 0.7,
  -- Second line of a row (e.g. the repository of a source).
  SECOND_LINE_COLOR = Blitbuffer.COLOR_DARK_GRAY,
  SECOND_LINE_FONT_DELTA = 4,
  -- Marked rows: their text is dimmed like a disabled row.
  MARKED_COLOR = Blitbuffer.COLOR_DARK_GRAY,
  -- Rows with more languages show only their number.
  MAX_LISTED_LANGUAGES = 5,
  -- Highest information on top of a hold menu, relative to the screen;
  -- taller information scrolls.
  HOLD_MENU_INFO_MAX_RATIO = 0.6,
}

--- Size of a title bar icon in pixels.
--- @return integer
function ListStyle.iconSize()
  return Screen:scaleBySize(DGENERIC_ICON_SIZE * ListStyle.ICON_SIZE_RATIO)
end

return ListStyle
