// This is the limit that every trip checks before it leaves.
export const MAX_KELVIN = 400

export const rowKey = (row) => row.site_id + ':' + (row.rock ?? '')
export const tooHot = (row) => row.kelvin != null && row.kelvin >= MAX_KELVIN
export const area = (row) => row.site + ' · ' + row.belt

/** More than four hostiles is the pilot's own mark for a dangerous group. */
export function risk(hostiles) {
  if (hostiles == null) return ''
  return hostiles > 4 ? 'Guarded' : hostiles > 0 ? 'Watch' : 'Quiet'
}

/** Known asteroids first, then places to scout. Unscouted sites that are too hot are left out. */
export function filterSurvey(rows, { belt = '', material = '', name = '' } = {}) {
  const term = name.trim().toLowerCase()
  return rows
    .filter((row) => row.rock || !tooHot(row))
    .filter((row) => (!belt || row.belt === belt) &&
      (!material || !!row.materials?.includes(material)) &&
      (!term || [row.rock, row.site].some((text) => text?.toLowerCase().includes(term))))
    .sort((a, b) => Number(tooHot(a)) - Number(tooHot(b)) || Number(!a.rock) - Number(!b.rock))
}

export const choices = (rows, read) => [...new Set(rows.flatMap(read).filter(Boolean))].sort()
