--- The text filter of a list, the same in every list that has one: the
--- magnifier asks for a text, the list then shows only the entries one of
--- whose fields contains it (ignoring case). The list keeps the text in
--- `menu.search_query` ("" = no filter) and builds its items from it in
--- `updateItems`.
local UIManager = require("ui/uimanager")
local InputDialog = require("ui/widget/inputdialog")
local Utf8Proc = require("ffi/utf8proc")
---@diagnostic disable-next-line: different-requires
local util = require("util")
local _ = require("gettext+")

local ListSearch = {}

--- @param value string
--- @return string the text in lower case, for comparing
local function fold(value)
  return Utf8Proc.lowercase(util.fixUtf8(value, "?"))
end

--- Whether one of `fields` contains the text of `query`.
--- @param query string the list's `search_query`
--- @param fields string[]
--- @return boolean
function ListSearch.matches(query, fields)
  local folded = fold(query)
  return folded == "" or fold(table.concat(fields, "\n")):find(folded, 1, true) ~= nil
end

--- Asks for the filter text of `menu` and shows the filtered list.
--- @param menu table the list
--- @param title string
--- @param hint string what the text is compared with
function ListSearch.ask(menu, title, hint)
  local dialog
  local function apply(query)
    UIManager:close(dialog)
    menu.search_query = util.trim(query)
    menu.page = 1
    -- Items first: the title may count them.
    menu:updateItems()
    menu:refreshTitleBar()
  end

  dialog = InputDialog:new {
    title = title,
    input = menu.search_query,
    input_hint = hint,
    buttons = {
      {
        { text = _("Cancel"), id = "close", callback = function() UIManager:close(dialog) end },
        { text = _("Reset"), callback = function() apply("") end },
        {
          text = _("Search"),
          is_enter_default = true,
          callback = function() apply(dialog:getInputText()) end,
        },
      },
    },
  }
  UIManager:show(dialog)
  dialog:onShowKeyboard()
end

return ListSearch
