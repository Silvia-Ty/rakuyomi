--- The display order of the chapters of one list, as a `table.sort`
--- comparator: `chapterOrder(chapters)(a, b)` is `true` when chapter `a`
--- comes before `b`.
---
--- A comparator must be a consistent order over the whole list. A field
--- that only some chapters carry would break that (two chapters with a
--- volume are ordered by it, a chapter without one by its number, and the
--- three of them can each come before the other), so the volume only counts
--- when every chapter of the list has one.
---
--- @param chapters { volume_num: number|nil, chapter_num: number|nil, last_updated: number|nil }[]
--- @return fun(a: any, b: any): boolean
local function chapterOrder(chapters)
  local by_volume = #chapters > 0
  -- Last resort: the order the source returned. Source order is not reliable
  -- across sources (some return newest first, some oldest first), so it only
  -- breaks ties.
  local position = {}
  for i, chapter in ipairs(chapters) do
    position[chapter] = i
    if chapter.volume_num == nil then
      by_volume = false
    end
  end

  return function(a, b)
    if by_volume and a.volume_num ~= b.volume_num then
      return a.volume_num < b.volume_num
    end

    if a.chapter_num ~= nil and b.chapter_num ~= nil and a.chapter_num ~= b.chapter_num then
      return a.chapter_num < b.chapter_num
    end

    -- When both chapters carry a publish date, the newest chapter comes first.
    if a.last_updated ~= nil and b.last_updated ~= nil and a.last_updated ~= b.last_updated then
      return a.last_updated > b.last_updated
    end

    return position[a] < position[b]
  end
end

return chapterOrder
