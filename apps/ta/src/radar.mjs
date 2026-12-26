const MARKS = [1, 3]

/** Screen distance from the ship for a range. Logarithmic keeps near and far contacts apart. */
export function radarRadius(metres, extent, size, logarithmic) {
  if (!logarithmic) return (size * metres) / extent
  return (size * Math.log1p((300 * metres) / extent)) / Math.log1p(300)
}

/** Rings out to the corners of the map, so the outer ones are partly cut off. */
export function radarRings(extent, size, corner, logarithmic) {
  const rings = []
  if (!logarithmic) {
    for (let i = 1; (size * i) / 4 < corner; i++) rings.push((extent * i) / 4)
    return rings
  }
  for (let power = 1; power < 9; power++) {
    for (const mark of MARKS) {
      const metres = mark * 10 ** power
      const radius = radarRadius(metres, extent, size, true)
      if (radius >= corner) return rings
      if (radius >= 16) rings.push(metres)
    }
  }
  return rings
}

/** Turns a point around the ship. A pitch of 90 degrees looks straight down. */
export function turn([x, y, z], yaw, pitch) {
  const across = x * Math.cos(yaw) + z * Math.sin(yaw)
  const away = z * Math.cos(yaw) - x * Math.sin(yaw)
  return [across, away * Math.sin(pitch) - y * Math.cos(pitch)]
}

/** Keeps the labels that do not cover one another. Earlier ones win. */
export function placeLabels(labels, width, height = 11) {
  const placed = []
  for (const label of labels) {
    const left = label.x + label.width > width - 3 ? label.x - label.width - 2 * label.gap : label.x
    const box = { ...label, x: left }
    const free = left >= 2 && placed.every((other) =>
      box.x > other.x + other.width || other.x > box.x + box.width || Math.abs(box.y - other.y) >= height)
    if (free) placed.push(box)
  }
  return placed
}
