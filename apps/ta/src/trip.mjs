const whole = new Intl.NumberFormat(undefined, { maximumFractionDigits: 0 })
const kg = (amount) => whole.format(amount) + ' kg'

/** The last trip as short lines, each with a title. */
export function tripLines({ seconds, gained, ore_left, hostiles, most, nearest, damage }) {
  const materials = Object.entries(gained ?? {}).sort((a, b) => b[1] - a[1])
  return [
    ['Time', seconds < 90 ? Math.round(seconds) + ' s' : Math.round(seconds / 60) + ' min'],
    gained && ['Gained', materials.length ? materials.map(([name, amount]) => name + ' ' + kg(amount)).join(', ') : 'Nothing refined'],
    ore_left > 0 && ['Ore left', kg(ore_left)],
    ['Hostiles', most
      ? `Up to ${most}, nearest ${(nearest / 1000).toFixed(0)} km · ${hostiles.join(', ')}`
      : 'None seen'],
    ['Hull', damage > 0 ? 'Damaged, up to ' + whole.format(damage) + ' points' : 'No damage'],
  ].filter(Boolean)
}
