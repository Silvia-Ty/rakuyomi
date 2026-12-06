--- Searching for mangas: the title input, and the search inside chosen
--- sources, the same for installed sources, for a source being looked at
--- before installing it and for a new search from the search results.
local UIManager = require("ui/uimanager")
local InputDialog = require("ui/widget/inputdialog")
local Trapper = require("ui/trapper")
local _ = require("gettext+")

local SourceSearch = {}

--- Asks for a manga title.
--- @param title string
--- @param query string|nil the title shown at first
--- @param on_query fun(query: string) called with the trimmed title
--- @param on_cancel fun()|nil called when the dialog is cancelled
function SourceSearch.askQuery(title, query, on_query, on_cancel)
  local dialog
  dialog = InputDialog:new {
    title = title,
    input = query,
    input_hint = _("Manga title"),
    buttons = {
      {
        {
          text = _("Cancel"),
          id = "close",
          callback = function()
            UIManager:close(dialog)
            if on_cancel then on_cancel() end
          end,
        },
        {
          text = _("Search"),
          is_enter_default = true,
          callback = function()
            local text = dialog:getInputText():match("^%s*(.-)%s*$")
            UIManager:close(dialog)
            on_query(text)
          end,
        },
      },
    },
  }
  UIManager:show(dialog)
  dialog:onShowKeyboard()
end

--- Shows the results of `query` in the sources `source_ids`; an empty query
--- lists what the sources offer.
--- @param title string shown as the source name of the results
--- @param source_ids string[]
--- @param query string
--- @param on_return fun()|nil called when the results are closed
function SourceSearch.run(title, source_ids, query, on_return)
  -- Required here: the search results use this module for their own
  -- search button.
  local MangaSearchResults = require("MangaSearchResults")
  Trapper:wrap(function()
    MangaSearchResults:searchAndShow(query, nil, on_return, title, source_ids)
  end)
end

--- Asks for a manga title, then shows its results in the sources `source_ids`.
--- @param title string
--- @param source_ids string[]
--- @param on_return fun()|nil called when the dialog is cancelled or the results are closed
function SourceSearch.ask(title, source_ids, on_return)
  SourceSearch.askQuery(title, nil, function(query)
    SourceSearch.run(title, source_ids, query, on_return)
  end, on_return)
end

return SourceSearch
