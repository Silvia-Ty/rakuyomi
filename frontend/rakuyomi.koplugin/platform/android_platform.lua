local logger = require("logger")
local ltn12 = require("ltn12")
local socket_http = require("socket.http")

local PORT = 8787
local HOST = "127.0.0.1"
local BASE_URL = "http://" .. HOST .. ":" .. PORT

--- @class AndroidServer: Server
--- @field logBuffer string[]
local AndroidServer = {}

function AndroidServer:new(error_logs)
  return setmetatable({ logBuffer = error_logs or {} }, { __index = self })
end

function AndroidServer:request(request)
  local url = BASE_URL .. (request.path or "/")
  local method = request.method or "GET"
  local headers = {}

  if request.headers then
    for k, v in pairs(request.headers) do
      headers[k] = v
    end
  end

  local response = {}
  local request_table = {
    url = url,
    method = method,
    headers = headers,
    sink = ltn12.sink.table(response),
    timeout = request.timeout_seconds or 60,
  }

  if request.body then
    request_table.source = ltn12.source.string(request.body)
  end
  -- LuaSocket ignores a per-request `timeout` field and uses the module-wide
  -- `TIMEOUT` instead, so apply the requested value there for this call only.
  local previous_timeout = socket_http.TIMEOUT
  socket_http.TIMEOUT = request_table.timeout
  local ok, status = socket_http.request(request_table)
  socket_http.TIMEOUT = previous_timeout

  if not ok then
    return {
      type = "ERROR",
      message = tostring(status or "connection refused"),
    }
  end

  return {
    type = "RESPONSE",
    status = status,
    body = table.concat(response),
  }
end

function AndroidServer:getLogBuffer()
  return self.logBuffer
end

--- Whether the bridge server still answers. `Backend.running()` asks this every time
--- Rakuyomi is opened again; without it that call failed and took KOReader down.
---@return boolean
function AndroidServer:isAlive()
  local ok, resp = pcall(function()
    return self:request({
      path = "/health-check",
      timeout_seconds = 2,
    })
  end)

  return ok and resp ~= nil and resp.type == "RESPONSE"
end

function AndroidServer:stop()
  local android = require("android")
  android.openLink("rakuyomi_bridge://stop")
end

--- @class AndroidPlatform: Platform
local AndroidPlatform = {}

-- How long the Bridge may take to answer after it was started before the
-- user is told to open the Bridge app.
local BRIDGE_START_GRACE_SECONDS = 30

-- When the plugin last started the Bridge; nil once it answered.
local bridge_started_at = nil

--- The server is the Rakuyomi Bridge app. When it does not answer, it is
--- started in the background with its start link and this returns at once:
--- waiting for it here blocked KOReader, which froze it while the Bridge was
--- starting.
--- @return AndroidServer|nil server nil when the Bridge does not answer.
--- @return "starting"|"unreachable"|nil problem Why there is no server.
function AndroidPlatform:startServer()
  local server = AndroidServer:new()

  if server:isAlive() then
    bridge_started_at = nil
    logger.info("Successfully connected to Rakuyomi Bridge server at", BASE_URL)

    return server
  end

  if bridge_started_at ~= nil and os.time() - bridge_started_at >= BRIDGE_START_GRACE_SECONDS then
    -- Start it again the next time Rakuyomi is opened.
    bridge_started_at = nil
    logger.warn("Rakuyomi Bridge does not answer", BRIDGE_START_GRACE_SECONDS,
      "s after it was started")

    return nil, "unreachable"
  end

  if bridge_started_at == nil then
    logger.info("Rakuyomi Bridge does not answer at", BASE_URL, "- starting it")
    local android = require("android")
    android.openLink("rakuyomi_bridge://start")
    bridge_started_at = os.time()
  end

  return nil, "starting"
end

return AndroidPlatform
