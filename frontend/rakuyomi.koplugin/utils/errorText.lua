local logger = require("logger")
local _ = require("gettext+")

--- Turns messages of the backend and of sources into words for the reader.
--- The full message goes to the log.
local ErrorText = {}

--- Parts of a message that mean nothing came back from a site.
local NO_ANSWER = {
  "timed out", "timeout", "dns error", "client error (connect)",
  "error sending request", "connection refused", "http error 0", "http 0",
}

--- Parts of a message that mean a source failed.
local FROM_SOURCE = { "source error", "keiyoushi", "extension", "plugin" }

local function contains(text, parts)
  for __, part in ipairs(parts) do
    if text:find(part, 1, true) then return true end
  end
  return false
end

--- The words for an error of a source.
--- @param raw string
--- @return string
function ErrorText.reason(raw)
  logger.warn("rakuyomi:", raw)
  local text = tostring(raw):lower()
  if text:find("cloudflare", 1, true) then return _("Cloudflare check needed") end
  if contains(text, { "http error 404", "404 not found" }) then return _("The page was not found.") end
  if contains(text, NO_ANSWER) then return _("The source does not answer.") end
  return _("Error in the source.")
end

--- A message to show: what the backend added to it in its own words is
--- replaced, everything else stays.
--- @param message string
--- @return string
function ErrorText.format(message)
  if type(message) ~= "string" then return message end

  local start, stop = message:find("Something went wrong: ", 1, true)
  if start then
    local raw = message:sub(stop + 1)
    local text = raw:lower()
    local words
    if contains(text, FROM_SOURCE) or contains(text, NO_ANSWER) then
      words = ErrorText.reason(raw)
    else
      logger.warn("rakuyomi:", raw)
      words = _("Something went wrong.")
    end
    return message:sub(1, start - 1) .. words
  end

  start = message:find("There was a network error", 1, true)
  if start then
    logger.warn("rakuyomi:", message)
    return message:sub(1, start - 1) .. _("There was a network error. Check your connection and try again.")
  end

  return message
end

return ErrorText
