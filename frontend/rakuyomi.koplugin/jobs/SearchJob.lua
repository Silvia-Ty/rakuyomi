local logger = require('logger')
local Backend = require('Backend')
local Job = require('jobs/Job')

--- A search over the installed sources, running on the server. Each poll
--- asks for the mangas from `received` on; the server keeps them all, so a
--- poll that got lost is simply repeated.
--- @class SearchJob: Job
--- @field received number How many mangas this job has handed out so far.
local SearchJob = Job:extend()

--- Starts a search job.
--- @param search_text string
--- @param page number
--- @param exclude string[]|nil
--- @param only string[]|nil
--- @return SearchJob|nil job
function SearchJob:new(search_text, page, exclude, only)
  local o = { received = 0, retry_errors = true }
  setmetatable(o, self)
  self.__index = self

  local response = Backend.startSearchJob(search_text, page, exclude, only)
  if response.type == 'ERROR' then
    logger.warn('could not start search job', response.message)
    return nil, response.message
  end
  o.job_id = response.body

  return o
end

function SearchJob:pollParams()
  return { since = tostring(self.received) }
end

--- Polls and returns the mangas that are new since the last poll.
--- @return SearchProgress|nil progress nil when the poll failed
--- @return Manga[] new_mangas
function SearchJob:fetch()
  local result = self:poll()
  if result.type == 'ERROR' then
    logger.dbg('rakuyomi: search poll failed', result.message)
    return nil, {}
  end
  --- @type SearchProgress
  local progress = result.body
  -- `since` may be lower than asked (never higher): skip what we have.
  local new_mangas = {}
  for i, manga in ipairs(progress.mangas) do
    if progress.since + i > self.received then
      table.insert(new_mangas, manga)
    end
  end
  self.received = math.max(self.received, progress.since + #progress.mangas)

  return progress, new_mangas
end

--- Cancels and deletes the search on the server.
function SearchJob:delete()
  self.result = nil
  self:requestCancellation()
end

return SearchJob
