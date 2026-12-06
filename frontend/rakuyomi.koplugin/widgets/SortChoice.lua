--- The order choice of a list: a dialog with one radio button per order.
--- It stays open after a choice, so the new order can be seen behind it
--- and another one picked; closing it is the way out.
---
--- A list describes it in one call:
---   SortChoice.show { title = string, options = { { label, value }, ... },
---                     current = value, on_choose = fn(value) }
local RadioButtonWidget = require("ui/widget/radiobuttonwidget")
local UIManager = require("ui/uimanager")

local SortChoice = {}

--- @param spec { title: string, options: { label: string, value: any }[], current: any, on_choose: fun(value: any): boolean|nil }
function SortChoice.show(spec)
  local radio_buttons = {}
  for __, option in ipairs(spec.options) do
    table.insert(radio_buttons, {
      {
        text = option.label,
        provider = option.value,
        checked = spec.current == option.value,
      },
    })
  end

  local dialog
  dialog = RadioButtonWidget:new {
    title_text = spec.title,
    radio_buttons = radio_buttons,
    callback = function(radio)
      UIManager:close(dialog)
      -- A choice that could not be applied (on_choose returns false) ends it.
      if spec.on_choose(radio.provider) == false then
        return
      end
      SortChoice.show {
        title = spec.title,
        options = spec.options,
        current = radio.provider,
        on_choose = spec.on_choose,
      }
    end,
  }
  UIManager:show(dialog)
end

return SortChoice
