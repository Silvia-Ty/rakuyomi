local Blitbuffer = require("ffi/blitbuffer")
local CenterContainer = require("ui/widget/container/centercontainer")
local Device = require("device")
local Font = require("ui/font")
local FocusManager = require("widgets/FocusManagerWithTopZone")
local FrameContainer = require("ui/widget/container/framecontainer")
local Geom = require("ui/geometry")
local GestureRange = require("ui/gesturerange")
local HorizontalGroup = require("ui/widget/horizontalgroup")
local HorizontalSpan = require("ui/widget/horizontalspan")
local ImageWidget = require("ui/widget/imagewidget")
local ScrollableContainer = require("ui/widget/container/scrollablecontainer")
local TextViewer = require("ui/widget/textviewer")
local LeftContainer = require("ui/widget/container/leftcontainer")
local LineWidget = require("ui/widget/linewidget")
local ProgressWidget = require("ui/widget/progresswidget")
local Size = require("ui/size")
local TextBoxWidget = require("ui/widget/textboxwidget")
local TextWidget = require("ui/widget/textwidget")
local TitleBar = require("ui/widget/titlebar")
local UIManager = require("ui/uimanager")
local VerticalGroup = require("ui/widget/verticalgroup")
local VerticalSpan = require("ui/widget/verticalspan")
local InfoMessage = require("ui/widget/infomessage")
local Trapper = require("ui/trapper")
local _ = require("gettext+")
local NetworkMgr = require("ui/network/manager")
local Screen = Device.screen
local T = require("ffi/util").template

local LoadingDialog = require("LoadingDialog")
local Backend = require("Backend")
local ErrorDialog = require("ErrorDialog")
local calcLastReadText = require("utils/calcLastReadText")

local function parse_iso8601(str)
  local year, month, day, hour, min, sec =
      str:match("(%d+)%-(%d+)%-(%d+)T(%d+):(%d+):(%d+)")

  if not year then
    return nil
  end

  return os.time({
    year = year,
    month = month,
    day = day,
    hour = hour,
    min = min,
    sec = sec,
    isdst = false,
  })
end

--- @class FocusManager
--- @field key_events table<string, any>
--- @field ges_events table<string, any>
--- @field dimen boolean
--- @field close_callback fun() | nil
--- @field new fun(self: FocusManager): FocusManager

--- @class MangaInfoWidget : FocusManager
--- @field padding any
--- @field raw_manga Manga
--- @field manga MManga|nil
--- @field per_read number|nil
--- @field on_return_callback fun()|nil
local MangaInfoWidget = FocusManager:extend {
  padding = Size.padding.fullscreen,
  raw_manga = nil,
  manga = nil,
  per_read = nil,
  on_return_callback = nil,
}

function MangaInfoWidget:init()
  self.updated = nil
  self.layout = {}

  self.small_font_face = Font:getFace("smallffont")
  self.medium_font_face = Font:getFace("ffont")
  self.large_font_face = Font:getFace("largeffont")

  if Device:hasKeys() then
    self.key_events.Close = { { Device.input.group.Back } }
  end
  if Device:isTouchDevice() then
    self.ges_events.Swipe = {
      GestureRange:new {
        ges = "swipe",
        range = function() return self.dimen end,
      }
    }
    self.ges_events.MultiSwipe = {
      GestureRange:new {
        ges = "multiswipe",
        range = function() return self.dimen end,
      }
    }
  end

  local screen_size = Screen:getSize()
  self.covers_fullscreen = true -- hint for UIManager:_repaint()
  self[1] = FrameContainer:new {
    width = screen_size.w,
    height = screen_size.h,
    background = Blitbuffer.COLOR_WHITE,
    bordersize = 0,
    padding = 0,
    self:getStatusContent(screen_size.w, self.manga),
  }

  self.dithered = true
end

--- @param manga MManga
function MangaInfoWidget:getStatusContent(width, manga)
  local title_bar = TitleBar:new {
    width = width,
    bottom_v_padding = 0,
    close_callback = function() self:onClose() end,
    left_icon = "appbar.menu",
    left_icon_tap_callback = function()
      local raw_manga = self.raw_manga
      local on_return_callback = self.on_return_callback

      local ChapterListing = require("ChapterListing")
      Trapper:wrap(function()
        local onReturnCallback = function()
          Trapper:wrap(function()
            self:fetchAndShow(raw_manga, on_return_callback, self.allow_partial_details)
          end)
        end
        if ChapterListing:fetchAndShow(raw_manga, onReturnCallback, true) then
          self:onClose(false)
        end
      end)
    end,
    show_parent = self,
  }
  local statistics_header = self:genHeader(_("Statistics"))
  local statistics = self:genStatisticsGroup(width, manga)
  local description_header = self:genHeader(_("Description"))
  local available_height = Screen:getHeight() - title_bar:getHeight()
    - statistics_header:getSize().h - statistics:getSize().h - description_header:getSize().h
    - Size.span.vertical_large
  local book_info = self:genBookInfoGroup(manga, math.max(1, math.floor(available_height * 2 / 3)))
  return VerticalGroup:new {
    align = "left",
    title_bar,
    book_info,
    statistics_header,
    statistics,
    description_header,
    self:genSummaryGroup(width, manga, math.max(1, available_height - book_info:getSize().h)),
  }
end

function MangaInfoWidget:genHeader(title)
  local width, height = Screen:getWidth(), Size.item.height_default

  local header_title = TextWidget:new {
    text = title,
    face = self.medium_font_face,
    fgcolor = Blitbuffer.COLOR_GRAY_9,
  }

  local padding_span = HorizontalSpan:new { width = self.padding }
  local line_width = (width - header_title:getSize().w) / 2 - self.padding * 2
  local line_container = LeftContainer:new {
    dimen = Geom:new { w = line_width, h = height },
    LineWidget:new {
      background = Blitbuffer.COLOR_LIGHT_GRAY,
      dimen = Geom:new {
        w = line_width,
        h = Size.line.thick,
      }
    }
  }
  local span_top, span_bottom
  if Screen:getScreenMode() == "landscape" then
    span_top = VerticalSpan:new { width = Size.span.horizontal_default }
    span_bottom = VerticalSpan:new { width = Size.span.horizontal_default }
  else
    span_top = VerticalSpan:new { width = Size.item.height_default }
    span_bottom = VerticalSpan:new { width = Size.span.vertical_large }
  end

  return VerticalGroup:new {
    span_top,
    HorizontalGroup:new {
      align = "center",
      padding_span,
      line_container,
      padding_span,
      header_title,
      padding_span,
      line_container,
      padding_span,
    },
    span_bottom,
  }
end

--- @param manga MManga
function MangaInfoWidget:genBookInfoGroup(manga, max_height)
  local screen_width = Screen:getWidth()
  local split_span_width = math.floor(screen_width * 0.05)
  local height = math.min(max_height, Screen:scaleBySize(Screen:getScreenMode() == "landscape" and 184 or 276))
  local img_width = math.min(math.floor(screen_width / 3), math.max(1, math.floor(height * 132 / 184)))
  local function local_cover(uri)
    return uri and uri:match("^file://(.+)$")
  end
  local thumbnail = local_cover(manga.cover_url) or local_cover(self.raw_manga.manga_cover) or local_cover(manga.url)

  local column_width = screen_width - 2 * split_span_width - (thumbnail and img_width + split_span_width or 0)
  local width = column_width - ScrollableContainer:getScrollbarWidth()

  local book_meta_info_group = VerticalGroup:new {
    align = "center",
    TextBoxWidget:new {
      text = manga.title or self.raw_manga.title,
      width = width,
      face = self.medium_font_face,
      alignment = "center",
    },
  }
  local source = self.raw_manga.source
  local origin = {}
  local source_name = source.name or source.id
  if source_name then
    origin[#origin + 1] = T(_("Source: %1"), source_name)
  end
  if source.languages and #source.languages > 0 then
    origin[#origin + 1] = _("Languages") .. ": " .. table.concat(source.languages, ", ")
  end
  if source.source_of_source then
    origin[#origin + 1] = _("Repository") .. ": " .. source.source_of_source
  end
  if #origin > 0 then
    table.insert(book_meta_info_group, TextBoxWidget:new {
      text = table.concat(origin, "\n"),
      width = width,
      face = self.small_font_face,
      alignment = "center",
    })
  end
  -- author
  if manga.author ~= nil then
    local text_author = TextBoxWidget:new {
      text = manga.author,
      -- lang = lang,
      face = self.small_font_face,
      width = width,
      alignment = "center",
    }
    table.insert(book_meta_info_group,
      CenterContainer:new {
        dimen = Geom:new { w = width, h = text_author:getSize().h },
        text_author
      }
    )
  end
  -- artist
  if manga.artist ~= nil then
    local text_artist = TextBoxWidget:new {
      text = manga.artist,
      -- lang = lang,
      face = self.small_font_face,
      width = width,
      alignment = "center",
    }
    table.insert(book_meta_info_group,
      CenterContainer:new {
        dimen = Geom:new { w = width, h = text_artist:getSize().h },
        text_artist
      }
    )
  end
  -- progress bar
  local read_percentage = self.per_read
  if type(read_percentage) == "number" then
    table.insert(book_meta_info_group, ProgressWidget:new {
      width = math.floor(width * 0.7),
      height = Screen:scaleBySize(10),
      percentage = read_percentage,
    })
    table.insert(book_meta_info_group, TextWidget:new {
      text = T(_("%1\xE2\x80\xAF% Completed"), string.format("%1.f", read_percentage * 100)),
      face = self.small_font_face,
      max_width = width,
    })
  end

  -- tags text
  if manga.tags ~= nil and #manga.tags > 0 then
    local tags_text = table.concat(manga.tags, ", ")
    local text_tags = TextBoxWidget:new {
      text = "\n" .. tags_text,
      -- lang = lang,
      face = self.small_font_face,
      width = width,
      alignment = "center",
    }
    table.insert(book_meta_info_group,
      CenterContainer:new {
        dimen = Geom:new { w = width, h = text_tags:getSize().h },
        text_tags
      }
    )
  end

  -- last read text
  if manga.last_read ~= nil then
    local ts = parse_iso8601(manga.last_read)
    local last_read_str = ts and calcLastReadText(ts) or _("N/A")
    local text_last_read = TextWidget:new {
      text = T(_("Last read: %1"), last_read_str),
      face = self.small_font_face,
      max_width = width,
      alignment = "right",
    }
    table.insert(book_meta_info_group,
      CenterContainer:new {
        dimen = Geom:new { w = width, h = text_last_read:getSize().h },
        text_last_read
      }
    )
  end

  -- build the final group
  local book_info_group = HorizontalGroup:new {
    align = "top",
    HorizontalSpan:new { width = split_span_width }
  }
  if thumbnail then
    table.insert(book_info_group, ImageWidget:new {
      file = thumbnail:gsub("%%(%x%x)", function(hex) return string.char(tonumber(hex, 16)) end),
      width = img_width,
      height = height,
    })
    table.insert(book_info_group, HorizontalSpan:new { width = split_span_width })
  end

  if book_meta_info_group:getSize().h > height then
    table.insert(book_info_group, ScrollableContainer:new {
      dimen = Geom:new { w = column_width, h = height },
      show_parent = self,
      book_meta_info_group,
    })
  else
    table.insert(book_info_group, CenterContainer:new {
      dimen = Geom:new { w = column_width, h = height },
      book_meta_info_group,
    })
  end

  return CenterContainer:new {
    dimen = Geom:new { w = screen_width, h = height },
    book_info_group,
  }
end

--- @param manga MManga
function MangaInfoWidget:genStatisticsGroup(width, manga)
  local height = Screen:scaleBySize(60)
  local statistics_container = CenterContainer:new {
    dimen = Geom:new { w = width, h = height },
  }

  local statistics_group = VerticalGroup:new { align = "left" }

  local tile_width = width * (1 / 3)
  local tile_height = height * (1 / 2)

  local titles_group = HorizontalGroup:new {
    align = "center",
    CenterContainer:new {
      dimen = Geom:new { w = tile_width, h = tile_height },
      TextWidget:new {
        text = _("Status"),
        face = self.small_font_face,
      },
    },
    CenterContainer:new {
      dimen = Geom:new { w = tile_width, h = tile_height },
      TextWidget:new {
        text = _("NSFW"),
        face = self.small_font_face,
      },
    },
    CenterContainer:new {
      dimen = Geom:new { w = tile_width, h = tile_height },
      TextWidget:new {
        text = _("Last Updated"),
        face = self.small_font_face,
      }
    }
  }

  local last_updated_text = _("N/A")
  if manga.last_updated then
    local ts = parse_iso8601(manga.last_updated)
    if ts then
      last_updated_text = calcLastReadText(ts)
    end
  end

  local data_group = HorizontalGroup:new {
    align = "center",
    CenterContainer:new {
      dimen = Geom:new { w = tile_width, h = tile_height },
      TextWidget:new {
        text = self:getStatus(manga),
        face = self.medium_font_face,
      },
    },
    CenterContainer:new {
      dimen = Geom:new { w = tile_width, h = tile_height },
      TextWidget:new {
        text = self:getNSFW(manga),
        face = self.medium_font_face,
      },
    },
    CenterContainer:new {
      dimen = Geom:new { w = tile_width, h = tile_height },
      TextWidget:new {
        text = last_updated_text,
        face = self.medium_font_face,
      }
    }
  }

  table.insert(statistics_group, titles_group)
  table.insert(statistics_group, data_group)

  table.insert(statistics_container, statistics_group)
  return statistics_container
end

--- @param manga MManga
function MangaInfoWidget:getStatus(manga)
  if manga.status == PublishingStatus.Ongoing then
    return _("Ongoing")
  elseif manga.status == PublishingStatus.Completed then
    return _("Completed")
  elseif manga.status == PublishingStatus.Cancelled then
    return _("Cancelled")
  elseif manga.status == PublishingStatus.Hiatus then
    return _("Hiatus")
  elseif manga.status == PublishingStatus.NotPublished then
    return _("Not published")
  end
  return _("Unknown")
end

--- @param manga MManga
function MangaInfoWidget:getNSFW(manga)
  if manga.nsfw == MangaContentRating.Safe then
    return _("Safe")
  elseif manga.nsfw == MangaContentRating.Suggestive then
    return _("Suggestive")
  elseif manga.nsfw == MangaContentRating.Nsfw then
    return _("NSFW")
  end

  return "N/A"
end

--- @param manga MManga
function MangaInfoWidget:genSummaryGroup(width, manga, max_height)
  -- Use all the space left on the screen, so the description is not cut short
  -- while the lower half of the screen stays empty.
  local height = math.max(1, max_height - Screen:scaleBySize(10))

  local description = manga.description or _("N/A")
  local container_width = width - self.padding * 2
  -- Same kind of container as the info block above: the text follows the
  -- finger while dragging and a swipe scrolls by its length, instead of
  -- jumping by whole pages.
  self.input_note = ScrollableContainer:new {
    dimen = Geom:new { w = container_width, h = math.floor(height) },
    show_parent = self,
    TextBoxWidget:new {
      text = description,
      face = self.medium_font_face,
      width = container_width - ScrollableContainer:getScrollbarWidth(),
    },
  }

  return VerticalGroup:new {
    VerticalSpan:new { width = Size.span.vertical_large },
    CenterContainer:new {
      dimen = Geom:new { w = width, h = height },
      self.input_note
    }
  }
end

function MangaInfoWidget:onSwipe(__, ges_ev)
  if ges_ev.direction == "south" then
    -- Allow easier closing with swipe down
    self:onClose()
  elseif ges_ev.direction == "west" or ges_ev.direction == "north" then
    UIManager:show(TextViewer:new {
      title = _("Description"),
      text = self.manga.description or _("N/A")
    })
  elseif ges_ev.direction == "east" or ges_ev.direction == "west" or ges_ev.direction == "north" then
    -- no use for now
    do end -- luacheck: ignore 541
  else     -- diagonal swipe
    -- trigger full refresh
    UIManager:setDirty(nil, "full", nil, true)
    -- a long diagonal swipe may also be used for taking a screenshot,
    -- so let it propagate
    return false
  end
end

function MangaInfoWidget:onMultiSwipe(__, _)
  -- For consistency with other fullscreen widgets where swipe south can't be
  -- used to close and where we then allow any multiswipe to close, allow any
  -- multiswipe to close this widget too.
  self:onClose()
  return true
end

function MangaInfoWidget:onClose(run_return_callback)
  -- NOTE: Flash on close to avoid ghosting, since we show an image.
  UIManager:close(self, "flashpartial")
  if self.close_callback then
    self.close_callback()
  end
  if self.on_return_callback and run_return_callback ~= false then
    self.on_return_callback()
  end
  return true
end

--- @param source_id string
--- @param manga_id string
--- @param allow_partial boolean|nil
--- @return SuccessfulResponse<[MManga, number]>|ErrorResponse|nil
function MangaInfoWidget:refreshDetails(source_id, manga_id, allow_partial)
  if not NetworkMgr:isConnected() then
    local cancel_id = Backend.createCancelId()
    return Backend.cachedMangaDetails(cancel_id, source_id, manga_id)
  end

  local cancel_id_1 = Backend.createCancelId()
  local cancel_id_2 = Backend.createCancelId()

  local responses, cancelled = LoadingDialog:showAndRun(
    _("Refreshing details..."),
    function()
      local a1 = Backend.refreshMangaDetails(cancel_id_1, source_id, manga_id)
      local a2 = Backend.cachedMangaDetails(cancel_id_2, source_id, manga_id)

      return { a1, a2 }
    end,
    function()
      Backend.cancel(cancel_id_1)
      Backend.cancel(cancel_id_2)

      local cancelledMessage = InfoMessage:new {
        text = _("Refresh details cancelled."),
      }
      UIManager:show(cancelledMessage)
    end
  )

  if cancelled then
    return
  end

  if responses[1].type == 'ERROR' and not (allow_partial and responses[2].type ~= 'ERROR') then
    return responses[1]
  end

  return responses[2]
end

--- @param raw_manga Manga
--- @param on_return_callback fun()|nil
--- @param allow_partial boolean|nil Show the search result's own metadata if details are unavailable.
function MangaInfoWidget:fetchAndShow(raw_manga, on_return_callback, allow_partial)
  local response = self:refreshDetails(raw_manga.source.id, raw_manga.id, allow_partial)
  if response == nil then
    return
  end

  local failed = response.type == 'ERROR'
  if failed and not allow_partial then
    ErrorDialog:show(response.message)
    return
  end

  ---@diagnostic disable-next-line: redundant-parameter
  local widget = MangaInfoWidget:new {
    raw_manga = raw_manga,
    manga = failed and {} or response.body[1],
    per_read = not failed and response.body[2] or nil,
    on_return_callback = on_return_callback,
    allow_partial_details = allow_partial,
  }
  UIManager:show(widget)
  if failed then
    ErrorDialog:show(response.message)
  end
end

return MangaInfoWidget
