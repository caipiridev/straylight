/** One button's worth of modules: its state, a short label and which ones are on and off. */
export function moduleGroup(modules, name, key = 'online') {
  const members = modules.filter((module) => module.group === name)
  if (!members.length) return null
  const on = members.filter((module) => module[key])
  const state = !on.length ? 'off' : on.length === members.length ? 'on' : 'mixed'
  const list = (title, some) => {
    const counts = new Map()
    for (const { name } of some) counts.set(name, (counts.get(name) ?? 0) + 1)
    return some.length ? title + ': ' + [...counts].map(([name, count]) => count > 1 ? `${name} ×${count}` : name).join(', ') : ''
  }
  return {
    name, state,
    label: { on: 'On', off: 'Off', mixed: `${on.length} of ${members.length}` }[state],
    detail: [list('On', on), list('Off', members.filter((module) => !module[key]))].filter(Boolean).join('\n'),
  }
}
