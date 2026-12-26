export function targetKind(target) {
  const category = Number(target.category_id)
  const type = [target.category_name, target.group_name, target.type_name]
    .filter(Boolean)
    .join(' ')
    .toLowerCase()
  if (category === 25 || /\basteroids?\b/.test(type)) return 'Asteroid'
  if (target.lootable || /\b(containers?|wrecks?|salvage|cargo debris|loot)\b/.test(type)) return 'Loot'
  if (category === 11 || target.is_npc || target.npc || target.is_hostile || target.hostile || /\b(npc|feral|hostile)\b/.test(type))
    return 'NPC / threat'
  if (target.is_assembly || /\b(assembly|assemblies|structures?|stations?)\b/i.test(target.type_name ?? ''))
    return 'Assembly'
  if (target.is_player || target.is_ship || /\b(ships?|corvettes?|frigates?|destroyers?|cruisers?|battleships?)\b/.test(type))
    return 'Ship / player'
  if (/\b(assembl(?:y|ies)|modular|structures?|stations?)\b/.test(type))
    return 'Assembly'
  if (category === 6) return 'Ship / player'
  return 'Object'
}

export function targetPinKey(target) {
  const item = String(target.item_id ?? '')
  return /^\d+$/.test(item) && !/^0+$/.test(item) ? 'item:' + item : 'ball:' + target.ball_id
}

export function defaultGap(target) {
  const kind = targetKind(target)
  if (kind === 'NPC / threat') return 30_000
  if (kind === 'Asteroid' || kind === 'Loot') return 2_000
  return 500
}

const isVector = (value) => Array.isArray(value) && value.length === 3 && value.every(Number.isFinite)

export function targetGeometry(target, gap) {
  const bearing = target?.bearing
  if (!isVector(bearing?.direction) ||
      !Number.isFinite(bearing.centre_distance) ||
      !Number.isFinite(bearing.distance)) return null
  const norm = Math.hypot(...bearing.direction)
  if (norm === 0) return null
  const along = (metres) => bearing.direction.map((axis) => axis * metres / norm)
  return {
    centre: along(bearing.centre_distance),
    stop: Number.isFinite(gap) && gap >= 1 ? along(bearing.distance - gap) : null,
  }
}

export function relativePoint(world, ship) {
  if (!isVector(world) || !isVector(ship)) return null
  return world.map((axis, index) => axis - ship[index])
}

/** Contacts that share a marker when they are close: hostiles, and structures of one owner. */
function clusterKey(object) {
  const kind = targetKind(object)
  if (kind === 'NPC / threat') return kind
  return kind === 'Assembly' && object.owner_id != null ? 'owner:' + object.owner_id : null
}

export function clusterMarkers(markers) {
  const grouped = []
  for (const marker of markers) {
    const key = clusterKey(marker.object)
    // Keep each group's members within 7.5 km of its first contact, in world space.
    const group = key && grouped.find((other) => other.key === key &&
      Math.hypot(...other.position.map((axis, i) => axis - marker.position[i])) <= 7_500)
    if (group) group.members.push(marker.object)
    else grouped.push({ ...marker, key, members: key ? [marker.object] : [] })
  }
  return grouped
}

/** The name beside a marker. Structures go by their owner, apart from the pilot's own. */
export function markerName(object, members = []) {
  const kind = targetKind(object)
  const name = object.name?.trim() || object.type_name
  if (kind === 'Asteroid' || kind === 'NPC / threat') return name
  if (kind !== 'Assembly') return ''
  return object.owned === true && members.length < 2 ? name : object.owner_name?.trim() || ''
}

/**
 * The game gives bearings for only some contacts in each scan. Structures stay put, so this keeps
 * their positions in `places` and fills in the bearings that a scan left out.
 */
export function fillBearings(objects, places, ship) {
  if (!isVector(ship)) return objects
  return objects.map((object) => {
    if (targetKind(object) !== 'Assembly') return object
    const centre = targetGeometry(object)?.centre
    if (centre) {
      const { centre_distance, distance } = object.bearing
      places.set(object.ball_id, { at: centre.map((axis, i) => axis + ship[i]), size: centre_distance - distance })
      return object
    }
    const place = places.get(object.ball_id)
    if (!place) return object
    const direction = place.at.map((axis, i) => axis - ship[i])
    const range = Math.hypot(...direction)
    // The scan's own range shows whether the contact has moved since.
    if (!(range > 0) || Math.abs(range - place.size - object.distance) > 2_000) {
      places.delete(object.ball_id)
      return object
    }
    return { ...object, bearing: { direction, centre_distance: range, distance: range - place.size } }
  })
}

export function mapExtent(points) {
  const farthest = points.reduce((furthest, point) => (
    point ? Math.max(furthest, Math.abs(point[0]), Math.abs(point[2])) : furthest
  ), 0)
  return [2_000, 5_000, 10_000, 20_000, 50_000, 100_000, 200_000]
    .find((extent) => farthest <= extent * .91) ?? Math.ceil(farthest / .91 / 50_000) * 50_000
}
