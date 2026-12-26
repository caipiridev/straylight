export function decodeSections(layout, rows, components) {
  const expected = layout.section_ids.contents
  const byId = new Map(
    rows.map((r) => [r.name.json, r.value.json.module_ids.contents]),
  )
  const modules = new Set(components.map((c) => c.key)),
    used = new Set()
  if (
    expected.length !== rows.length ||
    byId.size !== expected.length ||
    Number(layout.sections.size) !== rows.length
  )
    throw Error('Section count changed')
  const sections = expected.map((id) => {
    const keys = byId.get(id)
    if (!keys) throw Error('Missing section ' + id)
    for (const key of keys) {
      if (!modules.has(key) || used.has(key))
        throw Error('Inconsistent module assignment')
      used.add(key)
    }
    return { id, keys }
  })
  if (used.size !== Number(layout.module_to_section.size))
    throw Error('Incomplete module assignments')
  return sections
}
export function summarize(ship) {
  const components = new Map(ship.components.map((c) => [c.key, c]))
  const grid = ship.grid
  const states = new Map()
  for (const m of grid?.modules?.contents || []) {
    const v = m.value,
      draw = Number(v.active_draw_at_last_settled) / 1e9
    const state = !v.desired_online
      ? 'Off'
      : draw > 0
        ? 'Granted'
        : Number(v.module_spec?.power_req) > 0
          ? 'No grant'
          : 'Requested on'
    states.set(m.key, { state, draw, toggle: true, on: v.desired_online })
  }
  for (const m of [
    ...(grid?.bays?.contents || []),
    ...(grid?.generators?.contents || []),
  ])
    states.set(m.key, { state: m.value.online ? 'Online' : 'Off', draw: 0 })
  let depot = 0
  return (ship.sections || []).map(({ id, keys }, i) => {
    const modules = keys.map((key) => ({
      ...components.get(key),
      ...states.get(key),
      store: ship.stores.find((t) => t.key === key),
    }))
    const has = (type) => modules.some((m) => String(m.data.type_id) === type)
    const title = has('95323')
      ? 'Command & Engineering'
      : has('98662')
        ? 'Storage ' + (++depot <= 26 ? String.fromCharCode(64 + depot) : depot)
        : has('98511') || has('97517')
          ? 'Industry'
          : has('96055')
            ? 'Storage & Energy'
            : 'Section ' + (i + 1)
    return {
      id,
      title,
      modules,
      draw: modules.reduce((n, m) => n + (m.draw || 0), 0),
      off: modules.filter((m) => m.state === 'Off' || m.state === 'No grant')
        .length,
    }
  })
}
