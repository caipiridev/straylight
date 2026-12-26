/** Range inside which hostiles take notice, and inside which they are dangerous. */
export const HOSTILE_RANGE = 30_000
export const DANGER_RANGE = 20_000
/** More hostiles than this are dangerous even farther out. */
export const FEW = 4

/**
 * What to tell the pilot. `threats` comes from the game and is null when it gave no answer.
 * `hostiles` are the nearby contacts, each with a distance in metres.
 * `sensors` is false when every sensor is offline, so an empty list proves nothing.
 */
export function assessThreat(threats, hostiles, sensors) {
  const near = hostiles.filter(({ distance }) => distance < HOSTILE_RANGE)
  const nearest = near.reduce((least, { distance }) => Math.min(least, distance), Infinity)
  const range = near.length ? `Nearest ${(nearest / 1000).toFixed(1)} km. ` : ''
  const attackers = threats?.attacked_by.length ?? 0
  const lockers = threats?.locked_by.length ?? 0
  const ships = (count) => (count === 1 ? '1 ship' : count + ' ships')
  if (attackers) {
    return { level: 2, title: 'Under attack by ' + ships(attackers), text: range + 'Leave now.' }
  }
  const danger = nearest < DANGER_RANGE || near.length > FEW
  const text = range + (danger ? 'Better leave.' : 'Mostly harmless at this range. Keep watching.')
  if (lockers) {
    return { level: danger ? 2 : 1, title: `Locked by ${ships(lockers)}`, text: near.length ? text : 'Keep watching.' }
  }
  if (near.length) {
    return { level: danger ? 2 : 1, title: `${near.length} hostile${near.length === 1 ? '' : 's'} within 30 km`, text }
  }
  if (sensors === false) {
    return { level: 1, title: 'Sensors are off', text: 'Hostiles nearby may not show.' }
  }
  return {
    level: 0,
    title: 'No hostiles within 30 km',
    text: threats ? 'Nobody has you locked.' : 'The game gives no lock warnings right now.',
  }
}
