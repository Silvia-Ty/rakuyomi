local logger = require("logger")
local ffiutil = require("ffi/util")
local time = require("ui/time")
local rapidjson = require("rapidjson")
---@diagnostic disable-next-line: different-requires
local util = require("util")

local Device = require("device")
local Platform = require("Platform")

local device_is_slow = Device:isKobo()

-- How many consecutive failed backend restarts a socket error may trigger
-- before the plugin stops respawning the server. Without this cap a backend
-- that cannot boot (broken source file, missing binary, no memory) is
-- restarted on every request, which floods the device with doomed processes
-- until KOReader itself is killed.
local MAX_BACKEND_RESTART_FAILURES = 3
local backend_restart_failures = 0

-- Why the last start did not open Rakuyomi; see Backend.getStartProblem.
---@type "starting"|"unreachable"|nil
local start_problem = nil

-- Seconds before we log a warning (slow devices) or kill the server (others)
local SERVER_STARTUP_TIMEOUT_SECONDS = tonumber(os.getenv('RAKUYOMI_SERVER_STARTUP_TIMEOUT') or
  (device_is_slow and 10 or 5))

-- Hard cap for slow devices; only used when device_is_slow
local SERVER_STARTUP_ABSOLUTE_TIMEOUT_SECONDS = tonumber(os.getenv('RAKUYOMI_SERVER_STARTUP_ABSOLUTE_TIMEOUT') or 180)

--- @class Backend
--- @field private server Server
local Backend = {}

-- Warnings and errors written by the plugin also go into the server's log
-- files (rakuyomi.log, and errors.log for errors), next to what the server
-- did; with the setting "Log level" above "Normal" also info and debug
-- lines.
-- They are collected here and sent with the next request that reaches the
-- server, so lines written while the server was down are not lost.
local MAX_PENDING_LOG_LINES = 200
local MAX_PENDING_LOG_LINES_DEBUG = 2000
local pending_log_lines = {}
local sending_log_lines = false

-- Whether the server logs everything (setting "Log level" is not "Normal");
-- read from the health check and from every answer of /settings.
local debug_logging = false

-- A request to the server waited for longer than this is logged as a warning.
local SLOW_REQUEST_MS = 1000

-- Every request gets a number (`p12`), sent to the server in the header
-- `X-Rakuyomi-Request`: the server's lines of the request carry the same
-- id, and so do the plugin's lines written while it runs.
local request_counter = 0
local current_request_id = nil

local function nowMs()
  if time.realtime then
    return time.to_ms(time.realtime())
  end
  return os.time() * 1000
end

local function formatLogMessage(...)
  local parts = {}
  for i = 1, select("#", ...) do
    local value = select(i, ...)
    if type(value) == "table" then
      local ok, dumped = pcall(require("dump"), value, 4)
      parts[#parts + 1] = ok and dumped or tostring(value)
    else
      parts[#parts + 1] = tostring(value)
    end
  end
  return table.concat(parts, " ")
end

local function keepPendingLogLine(line)
  local limit = debug_logging and MAX_PENDING_LOG_LINES_DEBUG or MAX_PENDING_LOG_LINES
  while #pending_log_lines >= limit do
    table.remove(pending_log_lines, 1)
  end
  pending_log_lines[#pending_log_lines + 1] = line
end

--- Collects a line for the server's log.
local function collectLogLine(level, message)
  local written_ms = nowMs()
  keepPendingLogLine({
    level = level,
    message = message,
    time = math.floor(written_ms / 1000),
    time_ms = written_ms,
    context = current_request_id,
  })
end

--- Lets `logger.warn` and `logger.err` calls made from the plugin's own files
--- also collect the line for the server's log, when the server logs
--- everything also
--- `logger.info` and `logger.dbg`. Calls from the rest of KOReader are left
--- alone.
local function capturePluginLogLines()
  -- The original functions are kept on the logger, so loading this module
  -- again does not wrap them twice.
  local originals = rawget(logger, "_rakuyomi_originals")
  if originals == nil then
    originals = {}
    rawset(logger, "_rakuyomi_originals", originals)
  end

  local levels = { warn = "warn", err = "error", info = "info", dbg = "debug" }
  local always = { warn = true, err = true }
  for name, level in pairs(levels) do
    if originals[name] == nil then
      originals[name] = logger[name]
    end
    local original = originals[name]
    logger[name] = function(...)
      if not sending_log_lines and (always[name] or debug_logging) then
        local caller = debug.getinfo(2, "S")
        if caller and caller.source and caller.source:find("rakuyomi.koplugin", 1, true) then
          collectLogLine(level, formatLogMessage(...))
        end
      end
      return original(...)
    end
  end
end

--- Which code of the plugin made the request: up to four functions of the
--- plugin's files outside this one, innermost first, e.g.
--- `MangaSearchResults.lua:310 cycleViewMode < Button.lua:...`.
local function describeCaller()
  local parts = {}
  local level = 3
  while #parts < 4 do
    local info = debug.getinfo(level, "Sln")
    if info == nil then
      break
    end
    local source = info.source or ""
    if source:find("rakuyomi.koplugin", 1, true) and not source:find("Backend.lua", 1, true) then
      local file = source:match("([^/\\]+)$") or source
      parts[#parts + 1] = file .. ":" .. tostring(info.currentline) .. " " .. (info.name or "?")
    end
    level = level + 1
  end
  if #parts == 0 then
    return "unknown"
  end
  return table.concat(parts, " < ")
end

capturePluginLogLines()

--- Sends the collected log lines to the server. Lines stay collected only
--- when the server could not be reached at all.
local function sendPendingLogLines()
  if #pending_log_lines == 0 or sending_log_lines or Backend.server == nil then
    return
  end

  sending_log_lines = true
  local lines = pending_log_lines
  pending_log_lines = {}
  local body = rapidjson.encode({ lines = lines })
  local ok, response = pcall(Backend.server.request, Backend.server, {
    path = "/system/plugin-log",
    method = "POST",
    headers = {
      ["Content-Type"] = "application/json",
      ["Content-Length"] = tostring(body:len()),
    },
    body = body,
    timeout_seconds = 5,
  })
  if not ok or response.type == 'ERROR' then
    for _, line in ipairs(lines) do
      keepPendingLogLine(line)
    end
  end
  sending_log_lines = false
end

local function replaceRapidJsonNullWithNilRecursively(maybeTable)
  if type(maybeTable) ~= "table" then
    return maybeTable
  end

  local t = maybeTable

  for key, value in pairs(t) do
    if value == rapidjson.null then
      t[key] = nil
    else
      t[key] = replaceRapidJsonNullWithNilRecursively(value)
    end
  end

  return t
end

--- @class RequestParameters
--- @field path string The path of the request
--- @field method string? The request method to be used
--- @field body unknown? The request body to be sent. Must be encodable as JSON.
--- @field query_params table<string, string|number|nil>? The query parameters to be sent on request.
--- @field timeout number? The timeout used for this request. If unset, the default value for the platform will be used (usually 60 seconds).

--- @class SuccessfulResponse<T>: { type: 'SUCCESS', body: T }
--- @class ErrorResponse: { type: 'ERROR', status: number, message: string }

--- Performs a HTTP request, using JSON to encode the request body and to decode the response body.
--- @private
--- @param request RequestParameters The parameters used for this request.
--- @generic T: any
--- @nodiscard
--- @return SuccessfulResponse<T>|ErrorResponse # The parsed JSON response or nil, if there was an error.
function Backend.requestJson(request)
  assert(Backend.server ~= nil, "backend wasn't initialized!")
  local url = require("socket.url")

  -- FIXME naming
  local query_params = request.query_params or {}
  local parts = {}
  for name, value in pairs(query_params) do
    table.insert(parts, name .. "=" .. url.escape(value))
  end
  local built_query_params = table.concat(parts, "&")

  local path_and_query = request.path
  if built_query_params ~= "" then
    path_and_query = path_and_query .. "?" .. built_query_params
  end

  request_counter = request_counter + 1
  local request_id = "p" .. request_counter
  local method = request.method or "GET"
  local headers = { ["X-Rakuyomi-Request"] = request_id }
  local serialized_body = nil
  if request.body ~= nil then
    serialized_body = rapidjson.encode(request.body)
    headers["Content-Type"] = "application/json"
    headers["Content-Length"] = tostring(serialized_body:len())
  end

  local previous_request_id = current_request_id
  current_request_id = request_id
  local caller = describeCaller()
  logger.info("request", request_id, method, path_and_query, "from", caller)

  local started = time.now()
  local response = Backend.server:request(
    {
      path = path_and_query,
      method = method,
      headers = headers,
      body = serialized_body,
      timeout_seconds = request.timeout,
    }
  )
  local waited_ms = time.to_ms(time.since(started))
  if waited_ms >= SLOW_REQUEST_MS then
    logger.warn("request", request_id, method, path_and_query, "kept KOReader waiting",
      waited_ms, "ms; made by", caller)
  else
    logger.dbg("request", request_id, "answered after", waited_ms, "ms")
  end
  current_request_id = previous_request_id

  if response.type == 'ERROR' then
    -- A connection-level error means the backend process may have died
    -- (e.g. OOM-killed). Detect it, log the real cause, and restart once
    -- transparently instead of degrading into silent failures.
    local msg = response.message or ""
    -- "closed" / "connection refused" are what LuaSocket reports over TCP
    -- (Android bridge) when the server died during or before the request.
    local is_socket_error = msg:find("^connect%(%:)") ~= nil
        or msg:find("^socket%(%:)") ~= nil
        or msg == "closed"
        or msg == "connection refused"

    -- `_no_restart` is set by the startup health-check probes: restarting the
    -- backend from inside the startup wait would recurse (initialize ->
    -- health-check -> restart -> initialize -> ...) and spin up an endless
    -- stream of doomed server processes.
    if is_socket_error and not request._backend_retried and not request._no_restart then
      if backend_restart_failures >= MAX_BACKEND_RESTART_FAILURES then
        logger.err("backend keeps failing to start, not restarting it again:",
          path_and_query, msg)

        return response
      end

      logger.warn("backend request failed (socket error), restarting backend:",
        path_and_query, msg)
      Backend.cleanup()
      local ok = Backend.initialize()
      if ok then
        local retry_request = {}
        for k, v in pairs(request) do
          retry_request[k] = v
        end
        retry_request._backend_retried = true
        return Backend.requestJson(retry_request)
      end

      backend_restart_failures = backend_restart_failures + 1
    end

    logger.err("backend request failed", path_and_query, msg)
    return response
  end

  -- The server is reachable: hand over what the plugin logged meanwhile.
  sendPendingLogLines()

  -- Under normal conditions, we should always have a request body, even when the status code
  -- is not 2xx. Should that ever change (e.g. a rejection body produced by the HTTP
  -- framework itself), surface it as an ERROR response instead of raising and crashing
  -- KOReader.
  local parsed_body, err = rapidjson.decode(response.body)
  if err then
    logger.err("Request returned a non-JSON body with status code", response.status, "and body",
      response.body)

    return {
      type = 'ERROR',
      status = response.status,
      message = tostring(response.body),
    }
  end

  if not (response.status and response.status >= 200 and response.status <= 299) then
    logger.err("Request failed with status code", response.status, "and body", parsed_body)
    local error_message = parsed_body.message
    if error_message == nil then
      error_message = (parsed_body.error or "Request failed (status: ") .. response.status .. ")"
    end

    return { type = 'ERROR', status = response.status, message = error_message }
  end

  if request.path == "/settings" and type(parsed_body) == "table" and type(parsed_body.log_level) == "string" then
    debug_logging = parsed_body.log_level ~= "normal"
  end

  return { type = 'SUCCESS', body = replaceRapidJsonNullWithNilRecursively(parsed_body) }
end

---@return boolean ready
---@return table|nil health The health-check answer; nil from servers that send none.
local function waitUntilHttpServerIsReady()
  local start_time = os.time()
  local patience_warned = false

  while true do
    local ok, response = pcall(function()
      return Backend.requestJson({
        path = '/health-check',
        timeout = 1,
        _no_restart = true,
      })
    end)

    if ok and response.type == 'SUCCESS' then
      return true, type(response.body) == 'table' and response.body or nil
    end

    local elapsed = os.time() - start_time
    local deadline = device_is_slow and SERVER_STARTUP_ABSOLUTE_TIMEOUT_SECONDS
        or SERVER_STARTUP_TIMEOUT_SECONDS

    if elapsed >= deadline then
      return false
    end

    if device_is_slow
        and not patience_warned
        and elapsed >= SERVER_STARTUP_TIMEOUT_SECONDS then
      patience_warned = true
      logger.warn("Backend not ready after", SERVER_STARTUP_TIMEOUT_SECONDS,
        "s; continuing to wait (max", SERVER_STARTUP_ABSOLUTE_TIMEOUT_SECONDS, "s)")
    end

    ffiutil.sleep(1)
  end
end

---@return boolean success Whether the backend was initialized successfully.
---@return string|nil logs On error, the last logs written by the server.
function Backend.initialize()
  start_problem = nil

  if not Backend.running() then
    -- Starting the server forks the binary: a missing / broken binary or a
    -- failed spawn raises, and letting that escape would take KOReader down
    -- with it. Surface it as a normal startup failure instead.
    local spawn_ok, server, problem = pcall(Platform.startServer, Platform)
    if not spawn_ok then
      logger.err("failed to start the rakuyomi backend:", server)
      Backend.server = nil

      return false, "failed to start the rakuyomi backend: " .. tostring(server)
    end

    Backend.server = server

    if server == nil then
      -- The server runs on its own (Android: the Bridge app) and does not
      -- answer yet. Waiting for it here would block KOReader.
      start_problem = problem or "unreachable"
      logger.warn("the rakuyomi server does not answer (" .. start_problem .. "), not opening Rakuyomi")

      return false, "the rakuyomi server does not answer"
    end
  end

  local server = Backend.server
  local ready, health = waitUntilHttpServerIsReady()
  if health ~= nil and type(health.debug_logging) == "boolean" then
    debug_logging = health.debug_logging
  end
  if not ready then
    local logBuffer = server:getLogBuffer()
    server:stop()
    Backend.server = nil

    return false, table.concat(logBuffer, "\n")
  end

  -- The server answers at once and loads its sources in the background;
  -- requests that need sources would wait for that and block KOReader.
  if health ~= nil and health.sources == "loading" then
    start_problem = "starting"
    logger.info("the rakuyomi server is still loading its sources, not opening Rakuyomi")

    return false, "the rakuyomi server is still loading its sources"
  end

  backend_restart_failures = 0

  return true, nil
end

---@return boolean, string|nil
local backendInitialized, logs
function Backend.getBackend()
  if backendInitialized and Backend.running() then return true, nil end
  backendInitialized, logs = Backend.initialize()
  if backendInitialized then
    local messages = Backend.drainStartupLog()
    if #messages > 0 then
      local UIManager = require('ui/uimanager')
      local InfoMessage = require('ui/widget/infomessage')

      UIManager:show(InfoMessage:new {
        text = table.concat(messages, "\n\n"),
      })
    end
  end
end

function Backend.getLogs()
  return logs or ""
end

function Backend.getInitialized()
  return backendInitialized
end

--- Why the last start did not open Rakuyomi, when the server runs on its own
--- (Android: the Bridge app): "starting" while it starts or loads its
--- sources, "unreachable" when it does not answer at all. nil otherwise.
---@return "starting"|"unreachable"|nil
function Backend.getStartProblem()
  return start_problem
end

--- Drain any startup warnings from the server.
---@return string[] messages
function Backend.drainStartupLog()
  local response = Backend.requestJson({
    path = '/system/startup-log',
    timeout = 5,
  })
  if response.type == 'SUCCESS' then
    ---@diagnostic disable-next-line: undefined-field
    return response.body.messages or {}
  end
  return {}
end

---@return boolean
function Backend.running()
  return Backend.server ~= nil and Backend.server:isAlive()
end

--- @class SourceInformation
--- @field id string The ID of the source.
--- @field name string The name of the source.
--- @field version string|number The version of the source, as published by the source: a number for Aidoku sources, a string for LNReader sources.
--- @field languages string[] The languages of the source: language codes for Aidoku sources, language names for LNReader sources. Empty when the source list publishes no language information.
--- @field source_of_source string|nil The domain source load source.
--- @field language_categories LanguageCategories|nil Filter categories; only set for available sources.
--- @field content_type "manga"|"novel"|"unknown"|nil What the source serves; only set for available sources.
--- @field nsfw boolean|nil Whether the catalog marks the source as certainly NSFW; only set for available sources.

--- @class Manga
--- @field id string The ID of the manga.
--- @field source SourceInformation The source information for this manga.
--- @field title string The title of this manga.
--- @field manga_cover string|nil The cover of this manga.
--- @field unread_chapters_count number|nil The number of unread chapters for this manga, or `nil` if we do not know how many chapters this manga has.
--- @field last_read number|nil The timestamp (in seconds since epoch) of when this manga was last read, or `nil` if we don't know.
--- @field in_library boolean Whether this manga is in the user's library.
--- @field viewer MangaViewer The preferred viewer mode from the source ("DefaultViewer", "Rtl", "Ltr", "Vertical", "Scroll").
--- @field state_viewer boolean The viewer mode set by user?
--- @field description string|nil Only in search results, when known: sent by the source with its results or taken from details opened before.

--- @class Chapter
--- @field id string The ID of this chapter.
--- @field source_id string The ID of the source for this chapter.
--- @field manga_id string The ID of the manga that this chapter belongs to.
--- @field scanlator string? The scanlation group that worked on this chapter.
--- @field chapter_num number? The chapter number.
--- @field volume_num number? The volume that this chapter belongs to, if known.
--- @field last_updated number? The timestamp (in seconds since epoch) of when this chapter was published by the source, if known.
--- @field read boolean If this chapter was read to its end.
--- @field last_read number? The timestamp (in seconds since epoch) of when this chapter was last read to its end.
--- @field downloaded boolean If this chapter was already downloaded to the storage.
--- @field title string? The title of this chapter, if any.
--- @field locked boolean The locked
--- @field lang string? The language code
--- @field on_tmpfs boolean? The chapter is stored in tmpfs.
--- @field file string? The file path of the chapter (only use in frontend).

--- @class SourceMangaSearchResults
--- @field source_information SourceInformation Information about the source that generated those results.
--- @field mangas Manga[] Found mangas.

--- @class FileSummary
--- @field filenames string[] The names
--- @field total_size number The total size
--- @field total_text string The total size text format kb, mb...

--- @class CpuInfo
--- @field model string CPU model name.
--- @field cores number Number of CPU cores.
--- @field usage_percent number Overall CPU usage percentage.

--- @class MemoryInfo
--- @field total_bytes number Total physical memory in bytes.
--- @field available_bytes number Available memory in bytes.
--- @field used_bytes number Used memory in bytes.

--- @class FilesystemInfo
--- @field path string Mount point path.
--- @field total_bytes number Total size in bytes.
--- @field used_bytes number Used size in bytes.
--- @field free_bytes number Free size in bytes.

--- @class ProcessInfo
--- @field memory_rss_bytes number Resident set size of the server process in bytes.
--- @field memory_virtual_bytes number Virtual memory size of the server process in bytes.

--- @class SystemStats
--- @field cpu CpuInfo CPU information.
--- @field memory MemoryInfo System memory information.
--- @field tmpfs FilesystemInfo|nil Tmpfs filesystem information, if available.
--- @field tmpfs_mount_error string|nil Error message if tmpfs mount failed.
--- @field storage FilesystemInfo Data storage filesystem information.
--- @field process ProcessInfo Server process memory usage.

--- Publishing status of a manga.
---
--- @enum PublishingStatus
PublishingStatus = {
  Unknown      = 'Unknown',       -- Status cannot be determined from the source
  Ongoing      = 'Ongoing',       -- Still releasing new chapters
  Completed    = 'Completed',     -- Fully published and finished
  Cancelled    = 'Cancelled',     -- Publication ended prematurely
  Hiatus       = 'Hiatus',        -- Temporarily stopped by author/publisher
  NotPublished = 'Not Published', -- Announced but not yet started
}

--- Content rating for a manga, used to decide filtering and NSFW handling.
---
--- @enum MangaContentRating
MangaContentRating = {
  Safe       = 'Safe',       -- No adult content
  Suggestive = 'Suggestive', -- Mildly sexual themes or suggestive content
  Nsfw       = 'NSFW',       -- Explicit adult content
}

--- Preferred reading mode for a manga.
--- This determines how pages should be displayed in the reader UI.
---
--- @enum MangaViewer
MangaViewer = {
  DefaultViewer = 0, -- Use the source's default or the app's default setting
  Rtl           = 1, -- Right-to-left page navigation (typical for Japanese manga)
  Ltr           = 2, -- Left-to-right navigation (Western comics / manhwa translations)
  Vertical      = 3, -- Vertical strip reading (webtoons, long-strip manga)
  Scroll        = 4, -- Free scrolling mode (continuous scroll)
}
--- Reverse map: numeric viewer id -> name string.
local MangaViewerName = {}
for name, id in pairs(MangaViewer) do
  MangaViewerName[id] = name
end
Backend.MangaViewerName = MangaViewerName

--- Represents a manga entry returned by a source or stored locally.
--- This table contains all metadata used to describe a manga.
---
--- @class MManga
--- @field source_id string                -- Unique ID of the source (e.g. "mangadex", "asurascans")
--- @field id string                       -- Manga ID inside the source. Usually short.
--- @field title string|nil                -- Manga title, may be missing if source doesn't provide it
--- @field author string|nil               -- Name of the author
--- @field artist string|nil               -- Name of the artist
--- @field description string|nil          -- Summary or description text
--- @field tags string[]|nil               -- List of genre / tags (e.g. {"Action", "Romance"})
--- @field cover_url string|nil            -- URL to the cover image
--- @field url string|nil                  -- URL to the manga page on the source website
---
--- @field status PublishingStatus         -- Current publication status (e.g. ONGOING, COMPLETED)
--- @field nsfw MangaContentRating         -- NSFW rating (e.g. SAFE, SUGGESTIVE, EXPLICIT)
--- @field viewer MangaViewer              -- Suggested reading mode (e.g. paged, long-strip)
---
--- @field last_updated string|nil         -- Timestamp of latest metadata update (ISO8601)
--- @field last_opened string|nil          -- When the user last opened this manga
--- @field last_read string|nil            -- When the user last read a chapter
--- @field date_added string|nil           -- When this manga was added to the library
---
--- Notes:
--- - Some fields are optional because many sources do not provide full metadata.
--- - All timestamps are expected to be ISO8601 strings.
--- - `status`, `nsfw`, and `viewer` are enums defined elsewhere in the system.


--- Lists mangas added to the user's library.
--- @return SuccessfulResponse<Manga[]>|ErrorResponse
function Backend.getMangasInLibrary()
  return Backend.requestJson({
    path = "/library",
  })
end

--- @class StorageStats
--- @field total_bytes number The total number of bytes used by downloaded chapters.

--- Gets the total size of downloaded chapters. Served from an in-memory
--- counter on the backend, so this is cheap to call.
--- @return SuccessfulResponse<StorageStats>|ErrorResponse
function Backend.getStorageStats()
  return Backend.requestJson({
    path = "/storage-stats",
  })
end

--- Lists path files invalidate
--- @param mode "normal"|"library"|"all"
--- @return SuccessfulResponse<FileSummary>|ErrorResponse
function Backend.findOrphanOrReadFiles(mode)
  return Backend.requestJson({
    path = "/find-orphan-or-read-files",
    query_params = {
      mode = mode,
      -- Older backends only know `invalid` and ignore `mode`.
      invalid = mode == "library" and "false" or "true",
    },
    -- The backend only answers once the whole scan is done, which can take a
    -- while on large libraries and slow storage.
    timeout = 300,
  })
end

--- Delete file
--- @param filename string The name of the file to delete.
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.removeFile(filename)
  return Backend.requestJson({
    path = "/delete-file",
    body = filename,
    method = "POST"
  })
end

--- Delete several files in one request.
--- @param filenames string[] The names of the files to delete.
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.removeFiles(filenames)
  return Backend.requestJson({
    path = "/delete-files",
    body = filenames,
    method = "POST"
  })
end

--- Get system resource statistics.
--- @return SuccessfulResponse<SystemStats>|ErrorResponse
function Backend.getSystemStats()
  return Backend.requestJson({
    path = "/system/stats",
    method = "GET"
  })
end

--- Sync database
--- @param accept_migrate_local boolean Flag if true allow migrate database local from WebDAV
--- @param accept_replace_remote boolean Flag if true allow replace database remote from local
--- @return SuccessfulResponse<string>|ErrorResponse
function Backend.syncDatabase(accept_migrate_local, accept_replace_remote)
  return Backend.requestJson({
    path = "/sync-database",
    body = { accept_migrate_local, accept_replace_remote },
    method = "POST"
  })
end

--- Adds a manga to the user's library.
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.addMangaToLibrary(source_id, manga_id)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/add-to-library",
    method = "POST"
  })
end

--- Removes a manga from the user's library.
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.removeMangaFromLibrary(source_id, manga_id)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/remove-from-library",
    method = "POST"
  })
end

--- @class SearchError
--- @field source_id string
--- @field source_name string
--- @field reason string "timeout" or the message of the source

--- @class SearchProgress
--- @field state 'RUNNING'|'FINISHED'|'CANCELLED'
--- @field done number Sources done so far.
--- @field total number Sources to search.
--- @field since number Index of the first manga in `mangas` within all results.
--- @field mangas Manga[] The mangas from `since` on.
--- @field errors SearchError[]
--- @field more_sources string[] Ids of the sources that have another page.
--- @field skipped SourceInformation[] Sources left out because nothing about them works.

--- Starts a search over the installed sources as a job (see `jobs/SearchJob`).
--- A search still running is cancelled and deleted by the server.
--- @param search_text string
--- @param page number
--- @param exclude string[]|nil Sources not to search.
--- @param only string[]|nil Only search these sources.
--- @return SuccessfulResponse<string>|ErrorResponse
function Backend.startSearchJob(search_text, page, exclude, only)
  return Backend.requestJson({
    path = "/jobs/search",
    method = "POST",
    body = {
      q = search_text,
      page = page,
      -- An empty Lua table would be sent as a JSON object, not a list.
      exclude = exclude and #exclude > 0 and exclude or nil,
      only = only and #only > 0 and only or nil,
    },
  })
end

--- Lists chapters from a given manga that are already cached into the database.
--- @return SuccessfulResponse<Chapter[]>|ErrorResponse
function Backend.listCachedChapters(source_id, manga_id)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/chapters",
  })
end

--- Refreshes the chapters of a given manga on the database.
--- @param cancel_id number
--- @param source_id string
--- @param manga_id string
--- @return SuccessfulResponse<{}>|ErrorResponse
function Backend.refreshChapters(cancel_id, source_id, manga_id)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/refresh-chapters",
    method = "POST",
    body = cancel_id,
  })
end

--- Gets the cached details of a given manga from the database.
--- @return SuccessfulResponse<[MManga, number]>|ErrorResponse
function Backend.cachedMangaDetails(cancel_id, source_id, manga_id)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/details",
    query_params = { cancel_id = cancel_id }
  })
end

--- Refreshes the details of a given manga on the database.
--- @param cancel_id number
--- @param source_id string
--- @param manga_id string
--- @return SuccessfulResponse<{}>|ErrorResponse
function Backend.refreshMangaDetails(cancel_id, source_id, manga_id)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/refresh-details",
    method = "POST",
    body = cancel_id,
  })
end

--- Refreshes the details of a given manga on the database.
--- @return SuccessfulResponse<number|nil>|ErrorResponse
function Backend.markChaptersAsRead(source_id, manga_id, range, state)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/mark-as-read",
    method = "POST",
    body = {
      range = range,
      state = state
    }
  })
end

--- Begins downloading all chapters from a given manga to the storage.
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.downloadAllChapters(source_id, manga_id)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/chapters/download-all",
    method = "POST",
  })
end

--- @alias DownloadAllChaptersProgress { type: 'INITIALIZING' }|{ type: 'PROGRESSING', downloaded: number, total: number }|{ type: 'FINISHED' }|{ type: 'CANCELLED' }

--- Checks the status of a "download all chapters" operation.
--- @return SuccessfulResponse<DownloadAllChaptersProgress>|ErrorResponse
function Backend.getDownloadAllChaptersProgress(source_id, manga_id)
  return Backend.requestJson({
    path = "/mangas/" ..
        source_id .. "/" .. util.urlEncode(manga_id) .. "/chapters/download-all-progress",
  })
end

--- Requests cancellation of a "download all chapters" operation. This can only be called
--- when the operation status is `PROGRESSING`.
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.cancelDownloadAllChapters(source_id, manga_id)
  return Backend.requestJson({
    path = "/mangas/" ..
        source_id .. "/" .. util.urlEncode(manga_id) .. "/chapters/cancel-download-all",
    method = "POST",
  })
end

--- @class DownloadError
--- @field page_index number
--- @field url string
--- @field reason string
--- @field attempts number

--- Downloads the given chapter to the storage.
--- @param cancel_id number
--- @param source_id string
--- @param manga_id string
--- @param chapter_id string
--- @param chapter_num string
--- @return SuccessfulResponse<string>|ErrorResponse
function Backend.downloadChapter(cancel_id, source_id, manga_id, chapter_id, chapter_num)
  local query_params = {}

  if chapter_num ~= nil then
    query_params.chapter_num = chapter_num
  end

  return Backend.requestJson({
    path = "/mangas/" ..
        source_id .. "/" .. util.urlEncode(manga_id) .. "/chapters/" .. util.urlEncode(chapter_id) .. "/download",
    query_params = query_params,
    body = cancel_id,
    method = "POST",
  })
end

--- @param source_id string
--- @param manga_id string
--- @param chapter_id string
--- @param use_ram boolean|nil
--- @return SuccessfulResponse<boolean>|ErrorResponse
function Backend.revokeChapter(source_id, manga_id, chapter_id, use_ram)
  local query_params = {}

  if use_ram ~= nil then
    query_params.use_ram = use_ram and "true" or "false"
  end

  return Backend.requestJson({
    path = "/mangas/" ..
        source_id .. "/" .. util.urlEncode(manga_id) .. "/chapters/" .. util.urlEncode(chapter_id) .. "/revoke",
    query_params = query_params,
    method = "POST",
  })
end

--- Updates the last read position for the chapter.
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.updateLastReadChapter(source_id, manga_id, chapter_id)
  return Backend.requestJson({
    path = "/mangas/" ..
        source_id .. "/" .. util.urlEncode(manga_id) .. "/chapters/" .. util.urlEncode(chapter_id) .. "/update-last-read",
    method = "POST",
  })
end

--- Gets the ComicInfo metadata of a downloaded chapter.
---@param source_id string
---@param manga_id string
---@param chapter_id string
---@return SuccessfulResponse<ChapterMetadata>|ErrorResponse
function Backend.getChapterMetadata(source_id, manga_id, chapter_id)
  return Backend.requestJson({
    path = "/mangas/" ..
        source_id .. "/" .. util.urlEncode(manga_id) .. "/chapters/" .. util.urlEncode(chapter_id) .. "/metadata",
    method = "GET",
  })
end

--- Marks the chapter as read.
--- @param value boolean|nil
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.markChapterAsRead(source_id, manga_id, chapter_id, value)
  return Backend.requestJson({
    path = "/mangas/" ..
        source_id .. "/" .. util.urlEncode(manga_id) .. "/chapters/" .. util.urlEncode(chapter_id) .. "/mark-as-read",
    body = { state = value },
    method = "POST",
  })
end

--- Lists information about the installed sources.
--- @return SuccessfulResponse<SourceInformation[]>|ErrorResponse
function Backend.listInstalledSources()
  return Backend.requestJson({
    path = "/installed-sources",
  })
end

--- @class SourceScore
--- @field requests number How many of its last requests are recorded (at most 20).
--- @field failures number How many of them failed.
--- @field last_success_at number|nil When a request last succeeded (Unix seconds).
--- @field last_error string|nil The cause of the last failed request.
--- @field library boolean
--- @field playlist boolean A manga of the source is in a playlist.
--- @field favorite boolean Marked as favorite by hand.
--- @field details boolean
--- @field read boolean
--- @field skipped boolean Its last 5 requests failed: the search skips it.
--- @field rank number The order of the search, highest first.

--- The record of every source something is known about, by source id; any
--- other source has an empty record.
--- @return SuccessfulResponse<table<string, SourceScore>>|ErrorResponse
function Backend.getSourceScores()
  return Backend.requestJson({
    path = "/installed-sources/scores",
  })
end

--- Marks a source as favorite by hand, or takes the mark away.
--- @param source_id string
--- @param favorite boolean
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.setSourceFavorite(source_id, favorite)
  return Backend.requestJson({
    path = "/installed-sources/" .. source_id .. "/favorite",
    method = "POST",
    body = { favorite = favorite },
  })
end

--- Clears the request record (failures, last success, last error) of
--- every source.
function Backend.resetSourceRecords()
  return Backend.requestJson({
    path = "/installed-sources/scores/reset",
    method = "POST"
  })
end

--- Lists information about sources available via our source lists.
--- @return SuccessfulResponse<SourceInformation[]>|ErrorResponse
function Backend.listAvailableSources()
  return Backend.requestJson({
    path = "/available-sources",
  })
end

--- @class LanguageCategories
--- @field languages string[] Language codes of the backend's language table the source belongs to.
--- @field multiple boolean The source marks several languages without listing them (`all`).
--- @field unknown boolean A language value of the source is unknown, or it has none.

--- @class LanguageInformation
--- @field code string Language code, e.g. `de`, `es-419`, `zh-Hant`.
--- @field base string|nil Base language of a script or region variant.
--- @field en string English name.
--- @field de string|nil German name.
--- @field native string|nil Name in the language itself.

--- Lists every language the catalog filter knows, with its names.
--- @return SuccessfulResponse<LanguageInformation[]>|ErrorResponse
function Backend.listLanguages()
  return Backend.requestJson({
    path = "/languages",
  })
end

--- How many anime sources the last available-sources listing hid.
--- @return SuccessfulResponse<integer>|ErrorResponse
function Backend.getHiddenAnimeCount()
  return Backend.requestJson({
    path = "/available-sources/hidden-anime",
  })
end

--- @class InstallOutcomeInstalled: { type: 'installed' }
--- @class InstallOutcomeSelectionRequired: { type: 'selection_required', name: string, languages: string[] }
--- @class InstallOutcomeInstalledLanguages: { type: 'installed_languages', languages: string[] }
--- @class InstallOutcomeSkipped: { type: 'skipped', reason: string }
--- @alias InstallOutcome InstallOutcomeInstalled|InstallOutcomeSelectionRequired|InstallOutcomeInstalledLanguages|InstallOutcomeSkipped

--- Installs a source. `languages` (keiyoushi multi-source APKs) restricts
--- which bundled languages are installed; when omitted, a multi-source APK
--- answers `selection_required` instead of installing. `language_filter`
--- (mass install) instead picks the bundled languages in these filter
--- categories (empty: all); none matching answers `skipped`.
--- @param source_id string
--- @param source_of_source string
--- @param languages string[]|nil
--- @param language_filter string[]|nil
--- @return SuccessfulResponse<InstallOutcome>|ErrorResponse
function Backend.installSource(source_id, source_of_source, languages, language_filter)
  local body = {
    source_of_source = source_of_source,
  }
  if languages ~= nil then
    body.languages = languages
  end
  if language_filter ~= nil then
    -- An empty Lua table would be encoded as an object, not an array.
    body.language_filter = rapidjson.array(language_filter)
  end
  return Backend.requestJson({
    path = "/available-sources/" .. source_id .. "/install",
    method = "POST",
    body = body,
  })
end

--- @class PreviewOutcomePreviewed: { type: 'previewed', source_ids: string[] }
--- @alias PreviewOutcome PreviewOutcomePreviewed|InstallOutcomeSelectionRequired

--- Loads a source to look at it before installing it. Installing it, adding
--- one of its mangas to the library or downloading its chapters keeps it;
--- otherwise `Backend.discardPreview` or the next start removes it.
--- @param source_id string
--- @param source_of_source string
--- @param languages string[]|nil
--- @return SuccessfulResponse<PreviewOutcome>|ErrorResponse
function Backend.previewSource(source_id, source_of_source, languages)
  local body = {
    source_of_source = source_of_source,
  }
  if languages ~= nil then
    body.languages = languages
  end
  return Backend.requestJson({
    path = "/available-sources/" .. source_id .. "/preview",
    method = "POST",
    body = body,
  })
end

--- Removes the source loaded by `Backend.previewSource`, if it was not kept.
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.discardPreview()
  return Backend.requestJson({
    path = "/preview-source",
    method = "DELETE",
  })
end

--- Uninstalls a source.
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.uninstallSource(source_id)
  return Backend.requestJson({
    path = "/installed-sources/" .. source_id,
    method = "DELETE",
  })
end

--- @class GroupSettingDefinition: { type: 'group', title: string|nil, items: SettingDefinition[], footer: string|nil }
--- @class SwitchSettingDefinition: { type: 'switch', title: string, key: string, default: boolean }
--- @class SelectSettingDefinition: { type: 'select', title: string, key: string, values: string[], titles: string[]|nil, default: string  }
--- @class MultiSelectSettingDefinition: { type: 'multi-select', title: string, key: string, values: string[], titles: string[]|nil, default: string[]  }
--- @class LoginSettingDefinition: { type: 'login', title: string, key: string, values: string[], titles: string[]|nil, default: string[]  }
--- @class ButtonSettingDefinition: { type: 'button', title: string, key: string, confirmTitle: string|nil, confirmMessage: string|nil  }
--- @class EditableListSettingDefinition: { type: 'editable-list', title: string, key: string, values: string[], titles: string[]|nil, default: string[]  }
--- @class TextSettingDefinition: { type: 'text', placeholder: string|nil, key: string, default: string|nil }
--- @class LinkSettingDefinition: { type: 'link', title: string, url: string }

--- @alias SettingDefinition GroupSettingDefinition|SwitchSettingDefinition|SelectSettingDefinition|MultiSelectSettingDefinition|LoginSettingDefinition|ButtonSettingDefinition|EditableListSettingDefinition|TextSettingDefinition|LinkSettingDefinition

--- Lists the setting definitions for a given source.
--- @return SuccessfulResponse<SettingDefinition[]>|ErrorResponse
function Backend.getSourceSettingDefinitions(source_id)
  return Backend.requestJson({
    path = "/installed-sources/" .. source_id .. "/setting-definitions",
  })
end

--- Finds the stored settings for a given source.
--- @return SuccessfulResponse<table<string, string|boolean>>|ErrorResponse
function Backend.getSourceStoredSettings(source_id)
  return Backend.requestJson({
    path = "/installed-sources/" .. source_id .. "/stored-settings",
  })
end

function Backend.setSourceStoredSettings(source_id, stored_settings)
  return Backend.requestJson({
    path = "/installed-sources/" .. source_id .. "/stored-settings",
    method = 'POST',
    body = stored_settings,
  })
end

--- @class SourceUsage: { invokes: integer, total_duration_ms: integer, last_duration_ms: integer, peak_wasm_memory_bytes: integer, last_error: string|nil, disk_bytes: integer }

--- Gets the runtime resource usage of every installed source, keyed by source id.
--- @return SuccessfulResponse<table<string, SourceUsage>>|ErrorResponse
function Backend.getSourceUsages()
  return Backend.requestJson({
    path = "/installed-sources/usage",
  })
end

--- Gets the preferred scanlator for a manga.
--- @return SuccessfulResponse<string|nil>|ErrorResponse
function Backend.getPreferredScanlator(source_id, manga_id)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/preferred-scanlator",
    method = "GET"
  })
end

--- Sets the preferred scanlator for a manga.
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.setPreferredScanlator(source_id, manga_id, preferred_scanlator)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/preferred-scanlator",
    method = "POST",
    body = {
      preferred_scanlator = preferred_scanlator
    }
  })
end

--- @class TrackingBinding
--- @field service string
--- @field remote_media_id number
--- @field remote_title string
--- @field remote_url string|nil
--- @field total_chapters number|nil
--- @field total_volumes number|nil
--- @field last_synced_progress number|nil
--- @field last_synced_at number|nil

--- @class TrackingCandidate
--- @field service string
--- @field remote_media_id number
--- @field title string
--- @field url string|nil
--- @field total_chapters number|nil
--- @field total_volumes number|nil

--- @class TrackingSyncResult
--- @field service string
--- @field direction string
--- @field local_progress number|nil
--- @field remote_progress number|nil
--- @field message string

--- @return SuccessfulResponse<TrackingBinding[]>|ErrorResponse
function Backend.getTrackingBindings(source_id, manga_id)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/tracking",
    method = "GET"
  })
end

--- @return SuccessfulResponse<TrackingCandidate[]>|ErrorResponse
function Backend.searchTrackingCandidates(source_id, manga_id, service, query)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/tracking/search",
    method = "POST",
    body = {
      service = service,
      query = query,
    }
  })
end

--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.linkTrackingBinding(source_id, manga_id, candidate)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/tracking/link",
    method = "POST",
    body = candidate,
  })
end

--- @return SuccessfulResponse<TrackingSyncResult[]>|ErrorResponse
function Backend.syncTrackingBindings(source_id, manga_id, service, direction)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/tracking/sync",
    method = "POST",
    body = {
      service = service,
      direction = direction,
    }
  })
end

--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.unlinkTrackingBinding(source_id, manga_id, service)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/tracking/" .. service,
    method = "DELETE",
  })
end

--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.validateTrackingSettings(service)
  return Backend.requestJson({
    path = "/settings/tracking/validate",
    method = "POST",
    body = {
      service = service,
    }
  })
end

--- @param service string
--- @return SuccessfulResponse<{username: string?}>|ErrorResponse
function Backend.getTrackingUser(service)
  return Backend.requestJson({
    path = "/settings/tracking/user/" .. service,
    method = "GET",
  })
end

--- Sets reading start/completion dates for a tracking binding.
---@param source_id string
---@param manga_id string
---@param service string
---@param started_at number|nil Unix timestamp in seconds
---@param completed_at number|nil Unix timestamp in seconds
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.setTrackingDates(source_id, manga_id, service, started_at, completed_at)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/tracking/" .. service .. "/dates",
    method = "PATCH",
    body = {
      started_at = started_at,
      completed_at = completed_at,
    }
  })
end

--- Sets the viewer override for a manga.
---@param source_id string
---@param manga_id string
---@param viewer MangaViewer
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.setViewer(source_id, manga_id, viewer)
  return Backend.requestJson({
    path = "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id) .. "/viewer",
    method = "POST",
    body = {
      viewer = viewer
    }
  })
end

--- @alias ChapterSortingMode 'chapter_ascending'|'chapter_descending'
--- @alias LibraryViewMode 'base' | 'cover' | 'grid'
--- @alias SearchViewMode 'base' | 'cover' | 'grid'
--- @alias ChapterTitleFormat 'title' | 'series_title' | 'series_chapter_number'
--- @class TrackingServiceSettings
--- @field client_id string|nil
--- @field client_secret string|nil
--- @field access_token string|nil
--- @field refresh_token string|nil
--- @field api_key string|nil
--- @field url string|nil
--- @field username string|nil

--- @class SourceList
--- @field url string The URL of the list.
--- @field type ("aidoku"|"lnreader"|"mangayomi"|"keiyoushi") The kind of index the URL points to. Defaults to "aidoku".

--- @class Settings
--- @field chapter_sorting_mode ChapterSortingMode
--- @field preload_chapters number
--- @field library_view_mode LibraryViewMode
--- @field search_view_mode SearchViewMode
--- @field chapter_title_format ChapterTitleFormat
--- @field source_lists SourceList[]
--- @field languages string[]
--- @field storage_size_limit string
--- @field storage_path string|nil
--- @field source_settings table
--- @field library_sorting_mode string
--- @field tracking_auto_sync boolean
--- @field anilist TrackingServiceSettings
--- @field myanimelist TrackingServiceSettings
--- @field shikimori TrackingServiceSettings
--- @field kavita TrackingServiceSettings
--- @field bangumi TrackingServiceSettings
--- @field mangabaka TrackingServiceSettings
--- @field komga TrackingServiceSettings
--- @field suwayomi TrackingServiceSettings
--- @field optimize_image boolean
--- @field ram_storage_enabled boolean
--- @field ram_storage_size_mb number

--- Reads the application settings.
--- @return SuccessfulResponse<Settings>|ErrorResponse
function Backend.getSettings()
  return Backend.requestJson({
    path = "/settings"
  })
end

--- Updates the application settings.
--- @return SuccessfulResponse<Settings>|ErrorResponse
function Backend.setSettings(settings)
  return Backend.requestJson({
    path = "/settings",
    method = 'PUT',
    body = settings
  })
end

--- @class TestProxyResponse: { ok: boolean, message: string }
--- Tests whether a proxy URL is reachable.
--- @param proxy_url string
--- @return SuccessfulResponse<TestProxyResponse>|ErrorResponse
function Backend.testProxy(proxy_url)
  return Backend.requestJson({
    path = "/settings/test-proxy",
    method = 'POST',
    body = { proxy_url = proxy_url },
    timeout = 20,
  })
end

--- @class MountTmpFSConfig
--- @field enabled boolean
--- @field ram_storage_size_mb number
--- @param config MountTmpFSConfig
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.mountFS(config)
  return Backend.requestJson({
    path = "/settings/mount-tmpfs",
    method = 'POST',
    body = config
  })
end

--- Creates a new download chapter job. Returns the job's UUID.
--- @return SuccessfulResponse<string>|ErrorResponse
function Backend.createDownloadChapterJob(source_id, manga_id, chapter_id, chapter_num, current_chapter_id)
  return Backend.requestJson({
    path = "/jobs/download-chapter",
    method = 'POST',
    body = {
      source_id = source_id,
      manga_id = manga_id,
      chapter_id = chapter_id,
      chapter_num = chapter_num,
      current_chapter_id = current_chapter_id,
    }
  })
end

--- Creates a new download unread chapters job. Returns the job's UUID.
--- @return SuccessfulResponse<string>|ErrorResponse
function Backend.createDownloadUnreadChaptersJob(source_id, manga_id, amount, langs)
  return Backend.requestJson({
    path = "/jobs/download-unread-chapters",
    method = 'POST',
    body = {
      source_id = source_id,
      manga_id = manga_id,
      amount = amount,
      langs = #langs > 0 and langs or nil,
    }
  })
end

--- Creates a new download specific chapters job (chapter ranges like "1-4, 10, 12").
--- @param source_id string The ID of the source.
--- @param manga_id string The ID of the manga.
--- @param chapter_ranges string The chapter selector, e.g. "1-4, 10, 12".
--- @param langs string[] The languages to download. Empty selects all languages.
--- @return SuccessfulResponse<string>|ErrorResponse
function Backend.createDownloadSpecificChaptersJob(source_id, manga_id, chapter_ranges, langs)
  return Backend.requestJson({
    path = "/jobs/download-specific-chapters",
    method = 'POST',
    body = {
      source_id = source_id,
      manga_id = manga_id,
      chapter_ranges = chapter_ranges,
      langs = #langs > 0 and langs or nil,
    }
  })
end

--- Creates a new download scanlator chapters job. Returns the job's UUID.
--- @return SuccessfulResponse<string>|ErrorResponse
function Backend.createDownloadScanlatorChaptersJob(source_id, manga_id, scanlator, amount, langs)
  local body = {
    source_id = source_id,
    manga_id = manga_id,
    scanlator = scanlator,
    amount = amount,
    langs = #langs > 0 and langs or nil,
  }

  return Backend.requestJson({
    path = "/jobs/download-scanlator-chapters",
    method = 'POST',
    body = body
  })
end

--- Creates a new refresh library chapters job. Returns the job's UUID.
--- @return SuccessfulResponse<string>|ErrorResponse
function Backend.refreshLibraryChaptersJob()
  return Backend.requestJson({
    path = "/jobs/refresh-library-chapters",
    method = 'POST',
  })
end

--- Creates a new refresh library details job. Returns the job's UUID.
--- @return SuccessfulResponse<string>|ErrorResponse
function Backend.refreshLibraryDetailsJob()
  return Backend.requestJson({
    path = "/jobs/refresh-library-details",
    method = 'POST',
  })
end

--- @class DownloadProgress: { type: 'INITIALIZING' }|{ type: 'DOWNLOADING', processed: number, total: number }

--- @class PendingJob<T>: { type: 'PENDING', data: T }
--- @class CompletedJob<T>: { type: 'COMPLETED', data: T }
--- @class ErroredJob: { type: 'ERROR', data: ErrorResponse }

--- @alias DownloadChapterJobCompleted [string, DownloadError[], boolean]
--- @alias DownloadChapterJobDetails PendingJob<DownloadProgress|nil>|CompletedJob<DownloadChapterJobCompleted> |ErroredJob

--- Gets details about a job.
--- @param query_params table|nil e.g. `{ since = 20 }` for a search
--- @return SuccessfulResponse<DownloadChapterJobDetails>|ErrorResponse
function Backend.getJobDetails(id, query_params)
  if id == nil then
    return { type = 'ERROR', message = 'job id is nil' }
  end
  return Backend.requestJson({
    path = "/jobs/" .. id,
    method = 'GET',
    query_params = query_params,
  })
end

--- Requests for a job to be cancelled.
--- @return SuccessfulResponse<DownloadChapterJobDetails>|ErrorResponse
function Backend.requestJobCancellation(id)
  return Backend.requestJson({
    path = "/jobs/" .. id,
    method = 'DELETE'
  })
end

--- @class UpdateInfo
--- @field public available boolean Whether an update is available
--- @field public current_version string The current version of rakuyomi
--- @field public latest_version string The latest available version
--- @field public release_url string URL to the release page
--- @field public auto_installable boolean Whether the update can be automatically installed
--- @field public bridge BridgeUpdateInfo|nil Set when a newer Rakuyomi Bridge release exists

--- @class BridgeUpdateInfo
--- @field public current_version string The installed Bridge version
--- @field public latest_version string The latest Bridge release

--- Checks if there is an update available for rakuyomi
--- @return SuccessfulResponse<UpdateInfo>|ErrorResponse
function Backend.checkForUpdates()
  return Backend.requestJson({
    path = "/update/check",
    method = "GET"
  })
end

--- Returns the installed Rakuyomi Bridge version, or nil outside the Bridge
--- or when it is unknown. Does not need a network connection.
--- @return string|nil
function Backend.getBridgeVersion()
  local response = Backend.requestJson({
    path = "/update/bridge-version",
    method = "GET"
  })
  if response.type == "ERROR" or type(response.body) ~= "string" then
    return nil
  end
  return response.body
end

--- Updates the plugin to the given version.
--- @param version string
function Backend.installUpdate(version)
  return Backend.requestJson({
    path = "/update/install",
    method = "POST",
    body = {
      version = version,
    },
    timeout = 120,
  })
end

function Backend.cleanup()
  if Backend.server ~= nil then
    -- The process may already be gone (OOM-killed, crashed); stopping a dead
    -- child raises, so never let it escape into the caller.
    pcall(function()
      Backend.server:stop()
    end)
    Backend.server = nil
    backendInitialized, logs = nil, nil
  end
end

--- @return SuccessfulResponse<number>|ErrorResponse
function Backend.getCountNotification()
  return Backend.requestJson({
    path = "/count-notifications",
    method = 'GET'
  })
end

--- @class MangaId
--- @field source_id string
--- @field manga_id string

--- @class ChapterId
--- @field manga_id MangaId
--- @field chapter_id string

--- @class Notification
--- @field id number
--- @field chapter_id ChapterId
--- @field manga_title string
--- @field manga_cover string|nil
--- @field manga_status number|nil
--- @field chapter_title string|nil
--- @field chapter_number number
--- @field created_at number

--- @return SuccessfulResponse<Notification[]>|ErrorResponse
function Backend.getNotifications()
  return Backend.requestJson({
    path = "/notifications",
    method = 'GET'
  })
end

--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.removeNotification(id)
  return Backend.requestJson({
    path = "/notifications/" .. id,
    method = 'DELETE'
  })
end

--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.clearNotifications()
  return Backend.requestJson({
    path = "/clear-notifications",
    method = 'POST'
  })
end

local idx = 0
function Backend.createCancelId()
  idx = idx + 1
  return idx
end

--- @param cancel_id number
--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.cancel(cancel_id)
  return Backend.requestJson({
    path = "/cancel-request",
    method = 'POST',
    body = cancel_id,
  })
end

--- @return SuccessfulResponse<nil>|ErrorResponse
--- @param cancel_id number
--- @param source_id string
---@param key string
function Backend.handleSourceNotification(cancel_id, source_id, key)
  return Backend.requestJson({
    path         = "/" .. source_id .. "/handle-source-notification/" .. key,
    query_params = { cancel_id = cancel_id },
    method       = 'POST'
  })
end

--- @class Playlist
--- @field id number
--- @field name string

--- @return SuccessfulResponse<Playlist[]>|ErrorResponse
function Backend.getPlaylists()
  return Backend.requestJson({
    path = "/playlists",
  })
end

--- @return SuccessfulResponse<Playlist>|ErrorResponse
function Backend.createPlaylist(name)
  return Backend.requestJson({
    path = "/playlists",
    method = 'POST',
    body = { name = name },
  })
end

--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.deletePlaylist(id)
  return Backend.requestJson({
    path = "/playlists/" .. id,
    method = 'DELETE',
  })
end

--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.renamePlaylist(id, name)
  return Backend.requestJson({
    path = "/playlists/" .. id,
    method = 'PUT',
    body = { name = name },
  })
end

--- @return SuccessfulResponse<Manga[]>|ErrorResponse
function Backend.getMangasInPlaylist(id)
  return Backend.requestJson({
    path = "/playlists/" .. id .. "/mangas",
  })
end

--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.addMangaToPlaylist(playlist_id, source_id, manga_id)
  return Backend.requestJson({
    path = "/playlists/" .. playlist_id .. "/mangas",
    method = 'POST',
    body = {
      source_id = source_id,
      manga_id = manga_id,
    },
  })
end

--- @return SuccessfulResponse<nil>|ErrorResponse
function Backend.removeMangaFromPlaylist(playlist_id, source_id, manga_id)
  return Backend.requestJson({
    path = "/playlists/" .. playlist_id .. "/mangas/" .. source_id .. "/" .. util.urlEncode(manga_id),
    method = 'DELETE',
  })
end

--- @alias OAuthServiceName 'anilist' | 'myanimelist' | 'shikimori' | 'bangumi' | 'mangabaka'

--- @class StartOAuthSessionResponse
--- @field session_id string
--- @field bridge_url string

--- @param service OAuthServiceName
--- @return SuccessfulResponse<StartOAuthSessionResponse>|ErrorResponse
function Backend.startOAuthSession(service)
  return Backend.requestJson({
    path = "/settings/oauth/start",
    method = "POST",
    body = { service = service },
    timeout = 15,
  })
end

--- @class OAuthTokens
--- @field access_token string|nil
--- @field refresh_token string|nil
--- @field client_id string|nil

--- @alias OAuthPollResponse
--- | { status: 'pending', service: OAuthServiceName }
--- | { status: 'completed', service: OAuthServiceName, tokens: OAuthTokens|nil }
--- | { status: 'error', service: OAuthServiceName, message: string }

--- @param session_id string
--- @return SuccessfulResponse<OAuthPollResponse>|ErrorResponse
function Backend.pollOAuthStatus(session_id)
  return Backend.requestJson({
    path = "/settings/oauth/status/" .. session_id,
    method = "GET",
    timeout = 10,
  })
end

-- we can't really rely upon Koreader informing us it has terminated because
-- the plugin lifecycle is really obscure, so use the garbage collector to
-- detect we're done and cleanup
if _VERSION == "Lua 5.1" then
  logger.info("setting up __gc proxy")
  ---@diagnostic disable-next-line: deprecated
  local proxy = newproxy(true)
  local proxyMeta = getmetatable(proxy)

  proxyMeta.__gc = function()
    Backend.cleanup()
  end

  rawset(Backend, '__proxy', proxy)
else
  setmetatable(Backend, {
    __gc = function()
      Backend.cleanup()
    end
  })
end

return Backend
