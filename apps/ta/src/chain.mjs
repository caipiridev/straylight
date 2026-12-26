import { decodeSections } from './sections.mjs'
export const core =
  '0x69391a9f041505d76bca1377f013a71c3330512925a2ba8b66585cd459a63c68'
const endpoint = 'https://graphql.testnet.sui.io/graphql'
export function id(x) {
  if (!/^0x[0-9a-f]{64}$/i.test(x))
    throw Error('Use a full 0x Sui object ID or wallet address.')
  return x.toLowerCase()
}
async function query(q) {
  const res = await fetch(endpoint, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ query: '{chainIdentifier ' + q + '}' }),
    signal: AbortSignal.timeout(20000),
  })
  if (!res.ok) throw Error('Sui returned ' + res.status)
  const { data, errors } = await res.json()
  if (errors?.length) throw Error(errors[0].message)
  if (data.chainIdentifier !== '69WiPg3DAQiwdxfncX6wYQ2siKwAe6L9BZthQea3JNMD')
    throw Error('Unexpected Sui network')
  return data
}
async function pages(read) {
  let after = '',
    out = []
  for (let i = 0; i < 100; i++) {
    const r = await read(after)
    if (!r) throw Error('Object or table unavailable')
    out.push(...r.nodes)
    if (!r.pageInfo.hasNextPage) return out
    after = ',after:' + JSON.stringify(r.pageInfo.endCursor)
  }
  throw Error('Too many pages to verify')
}
export async function owned(addr) {
  const rows = await pages(
    async (a) =>
      (
        await query(
          'address(address:"' +
            id(addr) +
            '"){objects(first:25' +
            a +
            ' filter:{type:"' +
            core +
            '::access_cap::AccessCap"}){pageInfo{hasNextPage endCursor} nodes{contents{json}}}}',
        )
      ).address.objects,
  )
  return rows.map((x) => id(x.contents.json.entity))
}
export async function object(addr, { optional = false } = {}) {
  const r = (
    await query(
      'object(address:"' +
        id(addr) +
        '"){version digest owner{... on AddressOwner{address{address}}} asMoveObject{contents{json type{repr}}}}',
    )
  ).object
  if (!r?.asMoveObject) {
    if (optional) return null
    throw Error('No Move object at this ID on Sui testnet')
  }
  return {
    ...r.asMoveObject.contents.json,
    kind: r.asMoveObject.contents.type.repr,
    rev: r.version,
    digest: r.digest,
    ownerAddress: r.owner?.address?.address,
  }
}
async function fields(addr) {
  return pages(
    async (a) =>
      (
        await query(
          'address(address:"' +
            id(addr) +
            '"){dynamicFields(first:25' +
            a +
            '){pageInfo{hasNextPage endCursor} nodes{name{json type{repr}} value{... on MoveValue{json type{repr}}}}}}',
        )
      ).address?.dynamicFields,
  )
}
export async function roster(addr) {
  const m = await object(addr)
  if (m.kind !== core + '::manifest::Manifest')
    throw Error('Unrecognized manifest type')
  const rows = await fields(m.characters.id)
  const members = rows.map((r) => id(r.name.json))
  if (
    members.length !== Number(m.characters.size) ||
    new Set(members).size !== members.length
  )
    throw Error('Roster changed. Refresh.')
  return { ...m, members }
}
function readComponents(rows) {
  return rows
    .filter((r) => r.name.type.repr.endsWith('::ComponentKey'))
    .map((r) => ({
      key: r.name.json.pos0,
      type: r.value.type.repr.split('::').pop().replace(/>+$/, ''),
      label: r.value.json.name,
      data: r.value.json.inner,
    }))
}

function readPolicy(rows) {
  return rows.find((r) => r.name.type.repr.endsWith('::PolicyKey'))?.value.json
}

async function readBalances(store) {
  const table = store.items.balances
  const entries = await fields(table.id)
  if (entries.length !== Number(table.size)) throw Error('Balance count changed')
  return entries.map((r) => {
    const balance = r.value.json.value ?? r.value.json
    if (balance.quantity == null) throw Error('Unknown balance format')
    return { ...r.name.json, ...balance }
  })
}

export async function load(addr) {
  const e = await object(addr)
  if (e.kind === core + '::manifest::Manifest')
    return {
      id: addr,
      title: e.name,
      components: [],
      stores: [],
      manifest: await roster(addr),
    }
  if (e.kind !== core + '::entity::Entity' || e.key.tenant !== 'stillness')
    throw Error(
      'Expected a Stillness entity or manifest. Try wallet lookup instead.',
    )
  const rows = await fields(addr)
  const components = readComponents(rows)
  const get = (t) => components.find((c) => c.type === t)?.data
  const policy = readPolicy(rows)
  const result = {
    cap: e.access_cap_id,
    rev: e.rev,
    admin: rows
      .find((x) => x.name.type.repr.endsWith('::AdminActionsKey'))
      ?.value.json?.contents.map((a) => a.key),
    actions: rows.find((x) => x.name.type.repr.endsWith('::OwnerActionsKey'))
      ?.value.json,
    id: addr,
    title: get('Metadata')?.name || 'Entity ' + e.key.id,
    components,
    grid: get('PowerGrid'),
    policy,
    stores: [],
    warnings: [],
  }
  const layout = get('Layout')
  if (layout)
    try {
      result.sections = decodeSections(
        layout,
        await fields(layout.sections.id),
        components,
      )
    } catch (err) {
      result.warnings.push('Layout unavailable: ' + err.message)
    }
  for (const c of components.filter((c) => c.type === 'Inventory')) {
    const s = { ...c.data, key: c.key, label: c.label || 'Inventory ' + c.key }
    result.stores.push(s)
    try {
      s.rows = await readBalances(s)
    } catch (err) {
      result.warnings.push(s.label + ': ' + err.message)
    }
  }
  if (policy?.manifest)
    try {
      result.manifest = await roster(policy.manifest)
    } catch (err) {
      result.warnings.push(err.message)
    }
  if ((await object(addr)).rev !== e.rev)
    throw Error('Structure changed while loading. Refresh to retry.')
  return result
}
export async function readDockingExchange(addr) {
  const entity = await object(addr)
  if (entity.kind !== core + '::entity::Entity' || entity.key.tenant !== 'stillness')
    throw Error('Expected a Stillness structure.')
  const fieldsAtRead = await fields(addr)
  const components = readComponents(fieldsAtRead)
  const policy = readPolicy(fieldsAtRead)
  const loads = components.find((c) => c.type === 'PowerGrid')?.data.modules.contents
  const stores = components.filter((c) => c.type === 'Inventory' && String(c.data.type_id) === '98662')
  stores.sort((a, b) => String(a.key).localeCompare(String(b.key), 'en', { numeric: true }))
  const bays = await Promise.all(stores.map(async ({ key, data }) => {
    const load = loads?.find((module) => module.key === key)
    const powered = load ? Number(load.value.active_draw_at_last_settled) > 0 : null
    try {
      return { key, used: data.used, capacity: data.capacity, powered, rows: await readBalances(data) }
    } catch {
      return { key, used: data.used, capacity: data.capacity, powered, rows: null }
    }
  }))
  if ((await object(addr)).rev !== entity.rev)
    throw Error('Structure changed while loading. Refresh to retry.')
  const named = (key) => fieldsAtRead.find((r) => r.name.type.repr.endsWith('::' + key))?.value.json
  return { bays, access: visitorAccess(policy), actions: named('OwnerActionsKey'), docked: named('DockedEntitiesKey')?.contents ?? [] }
}

/**
 * Who may dock besides the owner: everyone, the main list, the owner alone, or a custom rule.
 * `rule` is true when an empty docking rule opens it, which `dockingTx` can set and clear.
 */
export function dockingAccess(policy) {
  if (!policy) return { who: 'unknown', rule: false }
  if (policy.status?.['@variant'] === 'Abandoned') return { who: 'everyone', rule: false }
  const rules = (policy.rules?.contents ?? []).filter(({ key }) => key.permission === core.slice(2) + '::docking::Dock')
  if (rules.length) {
    const open = rules.length === 1 && rules[0].key.action == null &&
      Array.isArray(rules[0].value) && rules[0].value.length === 0
    return { who: open ? 'everyone' : 'custom', rule: open }
  }
  return { who: policy.open ? 'everyone' : policy.manifest ? 'list' : 'owner', rule: false }
}

export function visitorAccess(policy) {
  if (dockingAccess(policy).rule)
    return { open: true, label: 'Open to everyone', detail: 'Any pilot can dock. Storage and controls stay with the crew.' }
  if (!policy)
    return { label: 'Policy unavailable', detail: 'Confirm docking access in-game.' }
  if (policy.rules?.contents.length || policy.status?.['@variant'] === 'Abandoned')
    return { label: 'Check in-game', detail: 'Access can vary by action under the current structure policy.' }
  if (policy.open === true)
    return { label: 'Public access policy', detail: 'Docking and exchanges still depend on in-game requirements.' }
  if (policy.open === false && policy.manifest)
    return { label: 'Character list required', detail: 'The pub uses a character manifest for visitor access. A listing does not confirm that an exchange can be completed.' }
  if (policy.open === false)
    return { label: 'Owner access policy', detail: 'The pub has public access turned off and no character manifest attached.' }
  return { label: 'Policy unavailable', detail: 'Confirm docking access in-game.' }
}

export function estimate(g) {
  if (!g) return {}
  const bays = g.bays.contents
    .map((x) => x.value)
    .filter((b) => b.online && Number(b.fuel.quantity) > 0)
  const gens = g.generators.contents.map((x) => x.value).filter((x) => x.online)
  const fuel = bays.reduce((s, b) => s + Number(b.fuel.quantity) / 1e9, 0)
  const draw = g.modules.contents.reduce(
    (s, m) => s + Number(m.value.active_draw_at_last_settled) / 1e9,
    0,
  )
  const r = { fuel, draw }
  if (
    !g.on_at_last_settled ||
    !fuel ||
    !draw ||
    gens.length !== 1 ||
    bays.some((b) => b.fuel.fuel_type !== gens[0].fuel_type)
  )
    return r
  const impulse = Math.min(
    Number(gens[0].impulse_limit) / 1e9,
    bays.reduce(
      (s, b) =>
        s + ((Number(b.fuel.quantity) / 1e9) * Number(b.fuel.impulse)) / 1e9,
      0,
    ) / fuel,
  )
  if (impulse > 0) {
    r.rate = draw / impulse
    r.seconds = Math.max(
      0,
      fuel / r.rate -
        Math.max(0, (Date.now() - Number(g.last_settled_ms)) / 1000),
    )
    r.remaining = r.seconds * r.rate
  }
  return r
}
import { bcs } from '@mysten/sui/bcs'
import { deriveObjectID } from '@mysten/sui/utils'
export function entityId(v) {
  if (!/^[1-9][0-9]{0,19}$/.test(v)) return id(v)
  const bytes = bcs
    .struct('EntityKey', { id: bcs.u64(), tenant: bcs.string() })
    .serialize({ id: BigInt(v), tenant: 'stillness' })
    .toBytes()
  return deriveObjectID(
    '0x38c29224449f6ddac6ea6c0d0680ebb318c4c373daeb25d6847e9c366f0e2ac8',
    core + '::entity_key::EntityKey',
    bytes,
  )
}
export async function characterNames(members) {
  const result = {}
  for (let start = 0; start < members.length; start += 5) {
    const group = members.slice(start, start + 5)
    const data = await query(
      group
        .map(
          (v, i) =>
            'm' +
            i +
            ':address(address:"' +
            id(v) +
            '"){dynamicFields(first:12){nodes{value{... on MoveValue{json type{repr}}}}}}',
        )
        .join(' '),
    )
    group.forEach((v, i) => {
      const meta = data['m' + i]?.dynamicFields.nodes.find((x) =>
        x.value?.type?.repr.endsWith('::Metadata>'),
      )
      if (meta?.value.json.inner.name) result[v] = meta.value.json.inner.name
    })
  }
  return result
}

export async function activity(address, before = null) {
  const cursor = before ? ',before:' + JSON.stringify(before) : ''
  const data = await query(
    'transactions(last:20' +
      cursor +
      ' filter:{affectedObject:"' +
      id(address) +
      '"}){pageInfo{hasPreviousPage startCursor} nodes{digest sender{address} effects{timestamp status events(first:20){pageInfo{hasNextPage} nodes{contents{type{repr} json}}}}}}',
  )
  return data.transactions
}

// Fetch only entity headers and component values until a fleet member is opened.
async function summaries(ids) {
  const data = await query(
    ids
      .map(
        (addr, i) =>
          'e' +
          i +
          ':object(address:"' +
          id(addr) +
          '"){asMoveObject{contents{type{repr} json}} dynamicFields(first:50){pageInfo{hasNextPage} nodes{name{type{repr}} value{...on MoveValue{json type{repr}}}}}}',
      )
      .join(' '),
  )
  return Promise.all(
    ids.map(async (addr, i) => {
      const entry = data['e' + i]
      const entity = entry?.asMoveObject?.contents
      if (!entity) return null
      if (
        entity.type.repr !== core + '::entity::Entity' ||
        entity.json.key.tenant !== 'stillness'
      )
        return null
      const rows = entry.dynamicFields.pageInfo.hasNextPage
        ? await fields(addr)
        : entry.dynamicFields.nodes
      const components = rows
        .filter((r) => r.name.type.repr.endsWith('::ComponentKey'))
        .map((r) => ({
          type: r.value.type.repr.split('::').pop().replace(/>+$/, ''),
          data: r.value.json.inner,
        }))
      const get = (type) => components.find((c) => c.type === type)?.data
      const grid = get('PowerGrid')
      const stores = components
        .filter((c) => c.type === 'Inventory')
        .map((c) => c.data)
      const projection = estimate(grid)
      const character = !!get('Identity')
      if (!character && !grid && !stores.length && !get('Layout')) return null
      return {
        id: addr,
        gameId: entity.json.key.id,
        title: get('Metadata')?.name || 'Entity ' + entity.json.key.id,
        character,
        equipment: [
          ...new Set(components.map((c) => c.data.type_id).filter(Boolean)),
        ],
        online: grid?.on_at_last_settled,
        seconds: projection.seconds,
        rate: projection.rate,
        empty: !!grid?.on_at_last_settled && projection.fuel === 0,
        used: stores.reduce((n, x) => n + Number(x.used), 0),
        capacity: stores.reduce((n, x) => n + Number(x.capacity), 0),
      }
    }),
  )
}

export async function checkDockingList(structure, wallet) {
  const entity = await object(structure)
  if (entity.kind !== core + '::entity::Entity' || entity.key.tenant !== 'stillness')
    throw Error('Expected a Stillness structure.')
  const policy = readPolicy(await fields(structure))
  const manifestId = policy?.manifest
  if (!policy) throw Error('Docking policy unavailable.')
  if (!manifestId) return { hasManifest: false, characters: [] }

  const [capEntities, manifest] = await Promise.all([owned(wallet), roster(manifestId)])
  const found = []
  for (let start = 0; start < capEntities.length; start += 4) {
    const entries = await summaries(capEntities.slice(start, start + 4))
    found.push(...entries.filter((entry) => entry?.character))
  }
  const [currentEntity, currentManifest] = await Promise.all([object(structure), object(manifestId)])
  if (currentEntity.rev !== entity.rev || currentManifest.rev !== manifest.rev)
    throw Error('Docking policy or list changed. Check again.')

  const members = new Set(manifest.members)
  return {
    hasManifest: true,
    characters: found.map(({ id, gameId, title }) => ({
      id, gameId, name: title, listed: members.has(id),
    })),
  }
}

/** Finds a docked ship that the wallet controls, directly or through its characters. */
export async function dockedShip(docked, wallet) {
  const here = new Set(docked)
  const holders = await owned(wallet)
  const direct = holders.find((entity) => here.has(entity))
  if (direct) return load(direct)
  for (const holder of holders) {
    const ship = (await owned(holder)).find((entity) => here.has(entity))
    if (ship) return load(ship)
  }
  return null
}

export async function discover(wallet, report) {
  const seen = new Set()
  const records = []
  const characters = []
  let missing = 0
  async function scan(owner, via) {
    const ids = (await owned(owner)).filter((key) => {
      if (seen.has(key)) return false
      seen.add(key)
      return true
    })
    for (let i = 0; i < ids.length; i += 4) {
      const group = ids.slice(i, i + 4)
      let entries
      try {
        entries = await summaries(group)
      } catch (error) {
        if (group.length === 1) {
          missing++
          continue
        }
        const results = await Promise.allSettled(
          group.map((key) => summaries([key])),
        )
        entries = results.flatMap((r) =>
          r.status === 'fulfilled' ? r.value : [],
        )
        missing += group.length - entries.length
      }
      for (const entry of entries) {
        if (!entry) continue
        if (entry.character) {
          if (!via) characters.push(entry)
        } else records.push({ ...entry, via: via || 'Direct' })
      }
      report([...records])
    }
  }
  await scan(id(wallet))
  for (const character of characters) {
    try {
      await scan(character.id, character.title)
    } catch {
      missing++
    }
  }
  return { records, missing }
}
