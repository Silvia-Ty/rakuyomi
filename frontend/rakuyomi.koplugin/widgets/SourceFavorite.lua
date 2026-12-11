--- Marking a source as favorite by hand, the same wherever a source is
--- held (the installed sources, a hit of a search): one hold menu action
--- that sets or takes away the mark.
local _ = require("gettext+")

local Backend = require("Backend")
local ErrorDialog = require("ErrorDialog")

local SourceFavorite = {}

--- The hold menu action of a source (see `HoldMenu`).
--- @param source_id string
--- @param favorite boolean whether the source is a favorite now
--- @param on_changed fun() Called after the mark was set or taken away.
--- @return table
function SourceFavorite.action(source_id, favorite, on_changed)
  return {
    text = favorite and _("Remove favorite") or _("Mark as favorite"),
    callback = function()
      local response = Backend.setSourceFavorite(source_id, not favorite)
      if response.type == 'ERROR' then
        ErrorDialog:show(response.message)
        return
      end
      on_changed()
    end,
  }
end

return SourceFavorite
