--- Marking rows of a list for an action on all of them at once (install,
--- remove, ...). Tapping a markable row marks or unmarks it; a marked row
--- shows a check box in front and is grayed. The title bar gets a mark
--- button (mark all shown / remove all marks) and the action button with
--- the number of marked rows, grayed while nothing is marked.
---
--- A list describes it with:
---   `menu:markKey(item)`: the key of a markable row, nil when it cannot
---   be marked; rows with the same key share one mark.
---   `menu:markAction()`: `{ glyph = string, callback = fn }`.
--- Marks are kept in `menu.marked` (key -> true) while the list is open,
--- also for rows a filter hides.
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

--- Offers to mark every shown markable row, or to remove all marks.
--- @private
function ListMarking.showMarkMenu(menu)
  local markable = {}
  local seen = {}
  for __, item in ipairs(menu.item_table or {}) do
    local key = menu:markKey(item)
    if key and not seen[key] then
      seen[key] = true
      markable[#markable + 1] = key
    end
  end
  local marked = ListMarking.count(menu)

  local function apply(change)
    change()
    logger.dbg("rakuyomi: marks changed, now", ListMarking.count(menu))
    menu:refreshTitleBar()
    menu:updateItems()
  end
  HoldMenu.show {
    rows = {
      { {
        text = T(_("Mark all shown (%1)"), #markable),
        enabled = #markable > 0,
        callback = function()
          apply(function()
            menu.marked = menu.marked or {}
            for __, key in ipairs(markable) do menu.marked[key] = true end
          end)
        end,
      } },
      { {
        text = T(_("Remove all marks (%1)"), marked),
        enabled = marked > 0,
        callback = function()
          apply(function() menu.marked = {} end)
        end,
      } },
    },
  }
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
