--- Formats a byte count into a human-readable string (e.g. "1.5 KB").
--- Uses decimal units (1 MB = 1000 * 1000 bytes), the same as the storage size
--- limit, so the two numbers in the settings can be compared directly.
--- @param bytes number|nil
--- @return string
local function formatBytes(bytes)
  local KB = 1000
  local MB = KB * 1000
  local GB = MB * 1000

  if not bytes or bytes < KB then
    return (bytes or 0) .. " B"
  elseif bytes < MB then
    return string.format("%.1f KB", bytes / KB)
  elseif bytes < GB then
    return string.format("%.1f MB", bytes / MB)
  else
    return string.format("%.1f GB", bytes / GB)
  end
end

return formatBytes
