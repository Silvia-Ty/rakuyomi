local Button = require("ui/widget/button")
local CheckButton = require("ui/widget/checkbutton")
local Geom = require("ui/geometry")
local logger = require("logger")
local HorizontalGroup = require("ui/widget/horizontalgroup")
local InputDialog = require("ui/widget/inputdialog")
local UIManager = require("ui/uimanager")
local Utf8Proc = require("ffi/utf8proc")
local CustomDialog = require("CustomDialog")
local _ = require("gettext+")
---@diagnostic disable-next-line: different-requires
local util = require("util")

--- @class LanguageFilterOption
--- @field id string Category id: a language code, `__multiple` or `__unknown`.
--- @field name string Label shown in the dialog.
--- @field indent boolean|nil Shown indented under its base language.
--- @field children string[]|nil Ids of the variants listed under this language.

--- The language filter of the available sources: one checkbox per
--- category, with "All", "None" and a search field on top. Checking a base
--- language also checks the variants listed under it; each variant can
--- still be unchecked on its own.
--- @class LanguageFilterDialog: CustomDialog
--- @field options LanguageFilterOption[]
--- @field current string[]
--- @field query string
--- @field update_callback fun(value: string[])
local LanguageFilterDialog = CustomDialog:extend {
  query = "",
  -- InfoMessage is modal, which keeps it above the search input dialog
  -- this dialog opens; the search dialog would stay hidden behind it.
  modal = false,
}

local function fold(value)
  return Utf8Proc.lowercase(util.fixUtf8(value, "?"))
end

--- Opens the dialog again with the same settings, so that every checkbox
--- shows the current selection.
--- @private
function LanguageFilterDialog:reopen(query)
  logger.dbg("LanguageFilterDialog: reopen, query:", query or self.query)
  UIManager:close(self)
  UIManager:show(LanguageFilterDialog:new {
    title = self.title,
    all_options = self.all_options,
    current = self.current,
    query = query or self.query,
    update_callback = self.update_callback,
  })
end

--- @private
function LanguageFilterDialog:setSelection(ids)
  logger.dbg("LanguageFilterDialog: selection set to", #ids, "entries")
  self.current = ids
  self.update_callback(self.current)
  self:reopen()
end

--- @private
function LanguageFilterDialog:showSearch()
  logger.dbg("LanguageFilterDialog: search tapped, query:", self.query)
  local dialog
  local function apply(query)
    UIManager:close(dialog)
    self:reopen(util.trim(query))
  end
  dialog = InputDialog:new {
    title = _("Search languages"),
    input = self.query,
    buttons = {
      {
        { text = _("Cancel"), id = "close", callback = function() UIManager:close(dialog) end },
        { text = _("Reset"), callback = function() apply("") end },
        { text = _("Search"), is_enter_default = true, callback = function() apply(dialog:getInputText()) end },
      },
    },
  }
  UIManager:show(dialog)
  dialog:onShowKeyboard()
end

function LanguageFilterDialog:init()
  local query = fold(self.query or "")
  local options = { { actions = true } }
  for __, option in ipairs(self.all_options) do
    if query == "" or fold(option.name):find(query, 1, true) then
      options[#options + 1] = option
    end
  end
  self.options = options

  local selected = {}
  for __, id in ipairs(self.current) do
    selected[id] = true
  end

  self.generate = function(option, max_width)
    if option.actions then
      local width = math.floor(max_width / 3)
      local all_ids = {}
      for __, o in ipairs(self.all_options) do
        all_ids[#all_ids + 1] = o.id
      end
      local search_text = _("Search")
      if self.query ~= "" then
        search_text = search_text .. ": " .. self.query
      end
      local row = HorizontalGroup:new {
        Button:new { text = _("Select all"), width = width, callback = function() self:setSelection(all_ids) end },
        Button:new { text = _("Select none"), width = width, callback = function() self:setSelection({}) end },
        Button:new { text = search_text, width = width, callback = function() self:showSearch() end },
      }
      -- CustomDialog sums up `dimen.h` of every row; a HorizontalGroup does
      -- not set `dimen` on its own before it is painted.
      local size = row:getSize()
      row.dimen = Geom:new { x = 0, y = 0, w = size.w, h = size.h }
      return row
    end

    return CheckButton:new {
      text = (option.indent and "    " or "") .. option.name,
      checked = selected[option.id] == true,
      width = max_width,
      callback = function()
        local ids = { option.id }
        for __, child in ipairs(option.children or {}) do
          ids[#ids + 1] = child
        end
        local check = not selected[option.id]
        for __, id in ipairs(ids) do
          selected[id] = check or nil
        end

        local current = {}
        for __, o in ipairs(self.all_options) do
          if selected[o.id] then
            current[#current + 1] = o.id
          end
        end
        self.current = current
        self.update_callback(self.current)
        if option.children and #option.children > 0 then
          -- The variants changed too: redraw their checkboxes.
          self:reopen()
        else
          UIManager:setDirty(self, "ui")
        end
      end,
    }
  end

  CustomDialog:init(self)
end

return LanguageFilterDialog
