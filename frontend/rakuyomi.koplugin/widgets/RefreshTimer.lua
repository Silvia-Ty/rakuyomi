local UIManager = require("ui/uimanager")

--- Calls `on_tick` again and again, every `interval_s` seconds, through
--- KOReader's own scheduler (it never blocks the UI). A view starts it when
--- it is shown and stops it when it is closed.
---
---   local timer = RefreshTimer:new { interval_s = 2, on_tick = function() ... end }
---   timer:start()   -- runs `on_tick` after `interval_s`, then again ...
---   timer:stop()
---
--- `on_tick` returns `false` to stop the timer itself.
--- @class RefreshTimer
--- @field interval_s number
--- @field on_tick fun(): boolean|nil
local RefreshTimer = {}

--- @return RefreshTimer
function RefreshTimer:new(o)
  o = o or {}
  setmetatable(o, self)
  self.__index = self
  return o
end

--- Schedules the next tick, unless one is already scheduled.
function RefreshTimer:start()
  if self._scheduled then
    return
  end
  local function tick()
    self._scheduled = nil
    if self.on_tick() ~= false then
      self:start()
    end
  end
  -- UIManager:scheduleIn does not return a handle, so keep the callback
  -- itself and unschedule with the same reference.
  self._scheduled = tick
  UIManager:scheduleIn(self.interval_s, tick)
end

function RefreshTimer:stop()
  if self._scheduled then
    UIManager:unschedule(self._scheduled)
    self._scheduled = nil
  end
end

--- Changes the interval; a scheduled tick is moved to the new one.
--- @param interval_s number
function RefreshTimer:setInterval(interval_s)
  self.interval_s = interval_s
  if self._scheduled then
    self:stop()
    self:start()
  end
end

return RefreshTimer
