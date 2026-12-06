--- Decides which repository a source is installed from when several
--- repositories publish the same source id. Pure Lua without KOReader
--- dependencies, so it can be checked on a computer.
---
--- The rule, the same for every user and every repository:
--- 1. A source that is installed stays with its repository: it is skipped.
--- 2. Otherwise the candidate from the highest repository in the user's
---    repository order wins (the order of the source lists in the settings,
---    by default the order they were added in).
--- 3. The same id twice in one repository is merged into one entry (with
---    the same name and version they are the same; otherwise the higher
---    version is kept).
--- Only the entries passed in take part: a repository filtered out of the
--- listing is not a candidate.
local DuplicateRule = {}

--- Compares two source versions. Versions may be numbers (Aidoku) or
--- strings (LNReader). When both sides are numeric the comparison is
--- numeric; otherwise the numeric parts are compared segment by segment,
--- so that e.g. "2.10.0" sorts after "2.9.0".
--- @param a string|number
--- @param b string|number
--- @return boolean true when `a` is older than `b`
function DuplicateRule.versionLess(a, b)
  local na, nb = tonumber(a), tonumber(b)
  if na ~= nil and nb ~= nil then
    return na < nb
  end

  local function parts(value)
    local result = {}
    for part in tostring(value):gmatch("%d+") do
      result[#result + 1] = tonumber(part)
    end
    return result
  end

  local pa, pb = parts(a), parts(b)
  for i = 1, math.max(#pa, #pb) do
    local x, y = pa[i] or 0, pb[i] or 0
    if x ~= y then
      return x < y
    end
  end
  return false
end

--- Merges entries a repository lists twice (same id, same repository)
--- into one, by rule 3: the higher version is kept, at the position of
--- the first entry. Entries of different repositories stay apart.
--- @param sources SourceInformation[]
--- @return SourceInformation[] merged
--- @return integer dropped how many entries were merged away
function DuplicateRule.mergeSameRepo(sources)
  local merged = {}
  local index_of = {}
  for __, source in ipairs(sources) do
    local key = source.id .. "@" .. (source.source_of_source or "")
    local index = index_of[key]
    if not index then
      merged[#merged + 1] = source
      index_of[key] = #merged
    elseif DuplicateRule.versionLess(merged[index].version, source.version) then
      merged[index] = source
    end
  end
  return merged, #sources - #merged
end

--- @class DuplicateGroup
--- @field id string the source id
--- @field candidates SourceInformation[] one per repository, by repository order
--- @field winner SourceInformation|nil the candidate to install; nil when installed
--- @field installed boolean the id is installed already (from any repository)
--- @field same_repo_duplicates integer entries dropped because their repository listed the id twice

--- Groups sources by id and applies the rule.
--- @param sources SourceInformation[] the entries taking part (the shown ones)
--- @param installed_sources SourceInformation[]
--- @param repo_order string[] repository keys, highest first
--- @return DuplicateGroup[] groups in the order their id first appears
function DuplicateRule.resolve(sources, installed_sources, repo_order)
  local rank = {}
  for index, repo in ipairs(repo_order) do
    if rank[repo] == nil then
      rank[repo] = index
    end
  end
  local function rank_of(source)
    return rank[source.source_of_source or ""] or math.huge
  end

  local installed = {}
  for __, source in ipairs(installed_sources) do
    installed[source.id] = true
  end

  local order = {}
  local by_id = {}
  for __, source in ipairs(sources) do
    local group = by_id[source.id]
    if not group then
      group = { id = source.id, by_repo = {}, same_repo_duplicates = 0 }
      by_id[source.id] = group
      order[#order + 1] = group
    end
    local repo = source.source_of_source or ""
    local current = group.by_repo[repo]
    if current then
      group.same_repo_duplicates = group.same_repo_duplicates + 1
      if DuplicateRule.versionLess(current.version, source.version) then
        group.by_repo[repo] = source
      end
    else
      group.by_repo[repo] = source
    end
  end

  local groups = {}
  for __, group in ipairs(order) do
    local candidates = {}
    for __, source in pairs(group.by_repo) do
      candidates[#candidates + 1] = source
    end
    table.sort(candidates, function(a, b)
      local ra, rb = rank_of(a), rank_of(b)
      if ra ~= rb then
        return ra < rb
      end
      -- Repositories outside the order: alphabetical, so the result does
      -- not depend on the catalog order.
      return (a.source_of_source or "") < (b.source_of_source or "")
    end)

    local is_installed = installed[group.id] == true
    groups[#groups + 1] = {
      id = group.id,
      candidates = candidates,
      winner = not is_installed and candidates[1] or nil,
      installed = is_installed,
      same_repo_duplicates = group.same_repo_duplicates,
    }
  end
  return groups
end

return DuplicateRule
