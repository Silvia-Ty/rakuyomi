--- Marking rows of a list for an action on all of them at once (install,
--- remove, ...). Tapping a markable row marks or unmarks it; a marked row
--- shows a check box in front and is grayed. The title bar gets a mark
--- button and the action button with the number of marked rows, grayed
--- while nothing is marked. The mark button offers to mark all shown rows,
--- the shown rows of a group, to invert the marks of the shown rows and to
--- remove all marks.
---
--- A list describes it with:
---   `menu:markKey(item)`: the key of a markable row, nil when it cannot
---   be marked; rows with the same key share one mark.
---   `menu:markAction()`: `{ glyph = string, callback = fn }`.
---   `menu:markGroups()` (optional): the ways to mark the shown rows of a
---   group, each one of
---     `{ text = string, values = fn(item) -> string[] }`: a row belongs
---     to every group named in its values; the groups are offered with the
---     number of their shown rows.
---     `{ text = string, hint = string, number = fn(item) -> number }`:
---     asks for a number and marks the shown rows whose number is at most
---     that; rows whose number is nil are not marked.
--- Marks are kept in `menu.marked` (key -> true) while the list is open,
--- also for rows a filter hides; marking a group adds to the marks.
local InfoMessage = require("ui/widget/infomessage")
local InputDialog = require("ui/widget/inputdialog")
local UIManager = require("ui/uimanager")
local logger = require("logger")
local T = require("ffi/util").template
local _ = require("gettext+")

local HoldMenu = require("widgets/HoldMenu")
local Icons = require("Icons")

local ListMarking = {
  ICON = Icons.FA_CHECK_SQUARE,
}

--- @return integer
function ListMarking.count(menu)
  local count = 0
  for __ in pairs(menu.marked or {}) do
    count = count + 1
  end
  return count
end

--- Sets the marked state of a row (for its row widget).
function ListMarking.decorate(menu, item)
  local key = menu:markKey(item)
  item.marked = key ~= nil and (menu.marked or {})[key] == true or nil
  item.dim = item.marked
end

--- Marks or unmarks a row and refreshes the list.
--- @return boolean handled false when the row cannot be marked
function ListMarking.toggle(menu, item)
  local key = menu:markKey(item)
  if not key then return false end
  menu.marked = menu.marked or {}
  menu.marked[key] = not menu.marked[key] or nil
  logger.dbg("rakuyomi: marked", key, menu.marked[key] == true)
  ListMarking.decorate(menu, item)
  menu:refreshTitleBar()
  menu:updateItems(nil, true)
  return true
end

--- Removes the marks of the given keys (e.g. after the action ran).
--- @param keys string[]|nil all marks when nil
function ListMarking.unmark(menu, keys)
  if keys == nil then
    menu.marked = {}
    return
  end
  for __, key in ipairs(keys) do
    menu.marked[key] = nil
  end
end

--- The shown markable rows, one per key, in list order.
--- @return { key: string, item: table }[]
local function shownRows(menu)
  local rows = {}
  local seen = {}
  for __, item in ipairs(menu.item_table or {}) do
    local key = menu:markKey(item)
    if key and not seen[key] then
      seen[key] = true
      rows[#rows + 1] = { key = key, item = item }
    end
  end
  return rows
end

--- Changes the marks and shows the list with them.
local function apply(menu, change)
  menu.marked = menu.marked or {}
  change()
  logger.dbg("rakuyomi: marks changed, now", ListMarking.count(menu))
  menu:refreshTitleBar()
  menu:updateItems()
end

--- Offers the groups of a `values` grouping with the number of their shown
--- rows, sorted by name; choosing one marks its shown rows.
local function showGroups(menu, grouping, rows)
  local members, names = {}, {}
  for __, row in ipairs(rows) do
    local seen = {}
    for __, name in ipairs(grouping.values(row.item)) do
      if not seen[name] then
        seen[name] = true
        if not members[name] then
          members[name] = {}
          names[#names + 1] = name
        end
        table.insert(members[name], row.key)
      end
    end
  end
  table.sort(names, function(a, b) return a:lower() < b:lower() end)

  local choices = {}
  for __, name in ipairs(names) do
    choices[#choices + 1] = { {
      text = T("%1 (%2)", name, #members[name]),
      callback = function()
        apply(menu, function()
          for __, key in ipairs(members[name]) do menu.marked[key] = true end
        end)
      end,
    } }
  end
  HoldMenu.show { title = grouping.text, rows = choices }
end

--- Reads a number as typed: "-1", "+1", "-0,5" or "-0.5".
--- @return number|nil
local function parseNumber(text)
  local cleaned = text:gsub("%s", ""):gsub(",", "."):gsub("^%+", "")
  return tonumber(cleaned)
end

--- Asks for the limit of a `number` grouping and marks the shown rows
--- whose number is at most that.
local function askNumber(menu, grouping, rows)
  local dialog
  dialog = InputDialog:new {
    title = grouping.text,
    input_hint = grouping.hint,
    buttons = { {
      {
        text = _("Cancel"),
        id = "close",
        callback = function() UIManager:close(dialog) end,
      },
      {
        text = _("Mark"),
        is_enter_default = true,
        callback = function()
          local limit = parseNumber(dialog:getInputText())
          if not limit then
            UIManager:show(InfoMessage:new { text = _("Please enter a number.") })
            return
          end
          UIManager:close(dialog)
          apply(menu, function()
            for __, row in ipairs(rows) do
              local number = grouping.number(row.item)
              if number and number <= limit then
                menu.marked[row.key] = true
              end
            end
          end)
        end,
      },
    } },
  }
  UIManager:show(dialog)
  dialog:onShowKeyboard()
end

--- Offers the ways to mark the shown rows, and to remove all marks.
--- @private
function ListMarking.showMarkMenu(menu)
  local rows = shownRows(menu)
  local marked = ListMarking.count(menu)

  local choices = { { {
    text = T(_("Mark all shown (%1)"), #rows),
    enabled = #rows > 0,
    callback = function()
      apply(menu, function()
        for __, row in ipairs(rows) do menu.marked[row.key] = true end
      end)
    end,
  } } }
  for __, grouping in ipairs(menu.markGroups and menu:markGroups() or {}) do
    choices[#choices + 1] = { {
      text = grouping.text,
      enabled = #rows > 0,
      callback = function()
        if grouping.values then
          showGroups(menu, grouping, rows)
        else
          askNumber(menu, grouping, rows)
        end
      end,
    } }
  end
  choices[#choices + 1] = { {
    text = T(_("Invert marks of the shown (%1)"), #rows),
    enabled = #rows > 0,
    callback = function()
      apply(menu, function()
        for __, row in ipairs(rows) do menu.marked[row.key] = not menu.marked[row.key] or nil end
      end)
    end,
  } }
  choices[#choices + 1] = { {
    text = T(_("Remove all marks (%1)"), marked),
    enabled = marked > 0,
    callback = function()
      apply(menu, function() menu.marked = {} end)
    end,
  } }
  HoldMenu.show { rows = choices }
end

--- The title bar buttons of marking: the mark button and the action
--- button with the number of marked rows.
--- @return table[] button specs for `ListTitleBar`
function ListMarking.buttons(menu)
  local action = menu:markAction()
  local count = ListMarking.count(menu)
  return {
    { glyph = ListMarking.ICON, callback = function() ListMarking.showMarkMenu(menu) end },
    { glyph = action.glyph, count = count, enabled = count > 0, callback = action.callback },
  }
end

return ListMarking
