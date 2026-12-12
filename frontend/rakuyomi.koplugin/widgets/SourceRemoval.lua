--- Removing sources, the same wherever sources are removed (the installed
--- sources, a hit of a search): a confirmation that names how many library
--- entries come from them, then the removal; failures are shown together.
--- Sources that are used or marked as favorite (see
--- `SourceRow.isProtected`) are named in the confirmation, and when only
--- some of them are, they can be left out.
local ConfirmBox = require("ui/widget/confirmbox")
local ErrorText = require("utils/errorText")
local MultiConfirmBox = require("ui/widget/multiconfirmbox")
local UIManager = require("ui/uimanager")
local logger = require("logger")
local T = require("ffi/util").template
local _ = require("gettext+")

local Backend = require("Backend")
local ErrorDialog = require("ErrorDialog")
local SourceRow = require("widgets/SourceRow")

local SourceRemoval = {}

--- Removes the sources, then hands the ids of the removed ones over;
--- failures are shown after that.
--- @param sources SourceInformation[]
--- @param on_done fun(removed_ids: string[])
local function remove(sources, on_done)
  local removed = {}
  local failed = {}
  for __, source in ipairs(sources) do
    local response = Backend.uninstallSource(source.id)
    if response.type == 'ERROR' then
      logger.warn("rakuyomi: removing source failed", source.id, response.message)
      failed[#failed + 1] = (source.name or source.id) .. ": " .. ErrorText.format(response.message)
    else
      removed[#removed + 1] = source.id
    end
  end

  on_done(removed)

  if #failed > 0 then
    ErrorDialog:show(table.concat(failed, "\n"))
  end
end

--- Asks, then removes the sources.
--- @param sources SourceInformation[]
--- @param on_done fun(removed_ids: string[]) Called after the removal, also when some of the sources could not be removed (their errors are shown after it); not called when the removal is cancelled.
function SourceRemoval.confirm(sources, on_done)
  if #sources == 0 then return end
  local ids = {}
  for __, source in ipairs(sources) do ids[#ids + 1] = source.id end

  -- Without scores no source counts as used: the confirmation still comes.
  local scores_response = Backend.getSourceScores()
  local scores = scores_response.type == 'SUCCESS' and scores_response.body or {}
  local protected = {}
  local others = {}
  for __, source in ipairs(sources) do
    if SourceRow.isProtected(scores[source.id]) then
      protected[#protected + 1] = source
    else
      others[#others + 1] = source
    end
  end

  local text
  if #sources == 1 then
    text = _("Do you want to remove the") .. " \"" .. (sources[1].name or sources[1].id) .. "\" " .. _("source?")
  else
    text = T(_("Do you want to remove %1 sources?"), #sources)
  end
  local entries = SourceRow.libraryEntries(ids)
  if entries then
    text = text .. "\n\n" .. T(_("Your library has %1 entries from these sources."), entries)
  end

  if #protected > 0 and #others > 0 then
    UIManager:show(MultiConfirmBox:new {
      text = text .. "\n\n" .. T(_("Among them are %1 sources you use or marked as favorite."), #protected),
      choice1_text = _("Leave these out"),
      choice1_callback = function() remove(others, on_done) end,
      choice2_text = _("Remove all"),
      choice2_callback = function() remove(sources, on_done) end,
    })
    return
  end

  if #protected == 1 and #sources == 1 then
    text = text .. "\n\n" .. _("You use this source or marked it as favorite.")
  elseif #protected > 0 then
    text = text .. "\n\n" .. _("You use these sources or marked them as favorite.")
  end
  UIManager:show(ConfirmBox:new {
    text = text,
    ok_text = _("Remove"),
    ok_callback = function() remove(sources, on_done) end,
  })
end

return SourceRemoval
