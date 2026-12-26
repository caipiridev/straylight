const inventory =
  '0x288461f0e286dd917213633966543fa2bf7fe0946e81807b3f1a192b982afe41'
const variant =
  '0xff08d0138afc5ca4eaae8f0b100bb917c8acc8aad81a62f8a96f1018997a1b17'

export function amountOf(store, item) {
  if (!store?.rows) throw Error('Refresh to load both inventories.')
  const row = store.rows.find(
    (r) =>
      r.tenant === item.tenant &&
      r.type_id === item.type_id &&
      r.variant_id === item.variant_id,
  )
  return BigInt(row?.quantity ?? 0)
}

export function planMove(ship, from, to, item, input) {
  const find = (key) =>
    ship.stores.find((s) => s.key === key && String(s.type_id) === '98662')
  const source = find(from),
    target = find(to)
  if (!source || !target || from === to) throw Error('Choose a different DES.')
  const decimals = Number(item.decimals)
  if (!/^\d+(\.\d+)?$/.test(input) || input.length > 100)
    throw Error('Enter a positive quantity using a decimal point if needed.')
  const [whole, fraction = ''] = input.split('.')
  if (fraction.length > decimals)
    throw Error('Allowed decimal places: ' + decimals)
  const scale = 10n ** BigInt(decimals)
  const quantity = BigInt(whole + fraction.padEnd(decimals, '0'))
  const before = amountOf(source, item),
    existing = amountOf(target, item)
  if (quantity <= 0n || quantity > before)
    throw Error('Enter a quantity within the available stack.')
  const volume = (n) => (n * BigInt(item.unit_volume) + scale - 1n) / scale
  const used =
    BigInt(target.used) + volume(existing + quantity) - volume(existing)
  if (used > BigInt(target.capacity))
    throw Error('Insufficient space in the destination DES.')
  return { from, to, item, input, quantity, before, existing, used }
}

export function moved(ship, move) {
  const balance = (key) =>
    amountOf(
      ship.stores.find((s) => s.key === key),
      move.item,
    )
  return (
    balance(move.from) === move.before - move.quantity &&
    balance(move.to) === move.existing + move.quantity
  )
}

// Scope both owner-only actions to this transaction. A failed step rolls back the move.
export function appendMove(t, entity, cap, move, pkg, powerPkg) {
  const call = (target, ...args) => t.moveCall({ target, arguments: args })
  const owner = (req) => call(pkg + '::entity::verify_owner', entity, req, cap)
  const complete = (req) =>
    call(pkg + '::entity::complete_request', entity, req)
  const { item, quantity } = move
  function leg(operation, moduleId, cargo) {
    const name = t.pure.string('ta_' + operation + '_' + moduleId)
    const requirement = call(
      inventory + '::inventory::' + operation + '_requirement',
      t.pure.u64(moduleId),
      ...[item.type_id, item.variant_id, quantity, quantity].map((v) =>
        t.pure.option('u64', BigInt(v)),
      ),
    )
    const requirements = t.makeMoveVec({
      type: pkg + '::requirement::Requirement',
      elements: [call(pkg + '::access_cap::owner_requirement'), requirement],
    })
    const action = call(pkg + '::action::new', requirements)
    const enable = call(pkg + '::entity::enable_action', entity, name, action)
    owner(enable)
    complete(enable)
    const req = call(pkg + '::entity::interact', entity, name)
    owner(req)
    let withdrawn
    if (operation === 'withdraw') {
      const key = call(
        variant + '::variant::new_key',
        t.pure.string(item.tenant),
        t.pure.u64(item.type_id),
        t.pure.u64(item.variant_id),
      )
      withdrawn = call(
        inventory + '::inventory::withdraw',
        entity,
        req,
        key,
        t.pure.u64(quantity),
      )
    } else {
      call(inventory + '::inventory::deposit', entity, req, cargo)
    }
    call(powerPkg + '::grid_load::assert_online', entity, req, t.object.clock())
    call(pkg + '::access::verify_owner', entity, req, cap)
    complete(req)
    const disable = call(pkg + '::entity::disable_action', entity, name)
    owner(disable)
    complete(disable)
    return withdrawn
  }
  leg('deposit', move.to, leg('withdraw', move.from))
}

export function stackVolume(item) {
  const scale = 10n ** BigInt(item.decimals)
  return (BigInt(item.quantity) * BigInt(item.unit_volume) + scale - 1n) / scale
}

export function planBatch(ship, from, to, drafts) {
  if (!drafts.length) throw Error('Select at least one stack.')
  const target = ship.stores.find((s) => s.key === to)
  const seen = new Set()
  const moves = drafts.map(({ item, input }) => {
    const key = [item.tenant, item.type_id, item.variant_id].join('/')
    if (seen.has(key)) throw Error('Duplicate stack in selection.')
    seen.add(key)
    return planMove(ship, from, to, item, input.trim())
  })
  const used = moves.reduce(
    (sum, m) => sum + m.used - BigInt(target.used),
    BigInt(target.used),
  )
  if (used > BigInt(target.capacity))
    throw Error(
      'The combined selection exceeds destination capacity. Reduce the quantities.',
    )
  return { from, to, moves, used }
}

export function mass(kg) {
  const [scale, unit] =
    kg >= 1e6 ? [1e6, 'kt'] : kg >= 1000 ? [1000, 't'] : [1, 'kg']
  if (kg > 0 && kg < 0.01) return '<0.01 kg'
  return (
    (kg / scale).toLocaleString('en-US', { maximumFractionDigits: 2 }) +
    ' ' +
    unit
  )
}
