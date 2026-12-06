local ffiutil = require('ffi/util')

local Backend = require('Backend')

local JOB_POLLING_INTERVAL_SECONDS = 1

-- FIXME this is way too similar to the CompletedJob|PendingJob|ErroredJob thingy
-- maybe make them the same..?
--- @class PendingResponse<T>: { type: 'PENDING', body: T }

--- @class Job
--- @field job_id string
--- @field result unknown|nil
--- @field retry_errors boolean|nil Whether a failed poll is not final.
local Job = {}

function Job:extend()
  local o = {}
  setmetatable(o, self)
  self.__index = self

  return o
end

--- @return SuccessfulResponse<unknown>|PendingResponse<unknown>|ErrorResponse
function Job:poll()
  if self.result ~= nil then
    return self.result
  end

  if self.job_id == nil then
    return { type = 'ERROR', message = 'job not started' }
  end

  local response = Backend.getJobDetails(self.job_id, self:pollParams())
  if response.type == 'ERROR' then
    -- A job whose answers can be fetched again (see `retry_errors`) keeps
    -- polling: the next poll may get through.
    if not self.retry_errors then
      self.result = response
    end

    return response
  end

  local details = response.body

  if details.type == 'PENDING' then
    return {
      type = 'PENDING',
      body = details.data,
    }
  elseif details.type == 'COMPLETED' then
    self.result = {
      type = 'SUCCESS',
      --- @diagnostic disable-next-line: assign-type-mismatch
      body = details.data
    }
  else
    self.result = {
      type = 'ERROR',
      message = details.data.message
    }
  end

  return self.result
end

--- Query parameters sent with every poll; a job that needs some overrides it.
--- @return table|nil
function Job:pollParams()
  return nil
end

--- @return boolean ok Whether the request completed successfully.
function Job:requestCancellation()
  local response = Backend.requestJobCancellation(self.job_id)
  if response.type == 'ERROR' then
    return false
  end

  return true
end

--- @param onProgress fun(progress: DownloadProgress)|nil
--- @return SuccessfulResponse<unknown>|ErrorResponse
function Job:runUntilCompletion(onProgress)
  while true do
    local result = self:poll()

    if result.type == 'PENDING' and onProgress ~= nil then
      onProgress(result.body)
    end

    if result.type ~= 'PENDING' then
      return result
    end

    ffiutil.sleep(JOB_POLLING_INTERVAL_SECONDS)
  end
end

return Job
