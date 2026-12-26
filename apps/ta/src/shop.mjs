import { bcs } from '@mysten/sui/bcs'
import { coinWithBalance } from '@mysten/sui/transactions'
import { fromBase64 } from '@mysten/sui/utils'

const EVE = 1_000_000_000n
const KG = 1_000_000_000n

/**
 * What the pub sells. `price` is for one piece or 1 kg, and `base` is that amount in chain units.
 * The payment contract takes a fixed price for a fixed amount, so each lot is an offer of its own.
 */
export const offers = [
  { type: '95339', name: 'Homeostatic Inoculation', price: 20n * EVE, base: 1n, lots: [1, 10] },
  { type: '95341', name: 'Psyche Inoculation', price: 20n * EVE, base: 1n, lots: [1, 10] },
  { type: '95340', name: 'Thermal Salve', price: 20n * EVE, base: 1n, lots: [1, 10] },
  { type: '98666', name: 'C-Fuel', price: EVE / 5n, base: KG, lots: [1, 10, 100, 1000] },
]

/** More lots than this do not fit in one transaction. */
export const MAX_LOTS = 40

export const actionName = (offer, lot) => 'rusty_sell_' + offer.type + '_' + lot

/** The payment contract on Stillness, built from contracts/shop. */
export const paymentPackage =
  '0x9a2bfee5952730061306d2107276627895b71457de82642f7505f695cdf99ded'

/** Package IDs on Stillness. Types keep the ID of the package that first held them. */
export const live = {
  core: '0x229a60f49a128e566b5a9b38de03cb5509a7affac5a4807854f0555e5f0c421f',
  coreTypes: '0x69391a9f041505d76bca1377f013a71c3330512925a2ba8b66585cd459a63c68',
  inventory: '0x288461f0e286dd917213633966543fa2bf7fe0946e81807b3f1a192b982afe41',
  inventoryTypes: '0x08f6ccd3c9759f6982d9275d4300315f4d3daf58db106435efb344498b5da53d',
  variant: '0xff08d0138afc5ca4eaae8f0b100bb917c8acc8aad81a62f8a96f1018997a1b17',
  power: '0xca40c5f12024dc2e0328888a2ab45d5ebfe613299d34cad15d8e52449ccefda9',
  eve: '0x6650288590f434ffcd4d12b00486980cfd686d70da31c72e115847b199dea363::EVE::EVE',
}

const Payment = bcs.struct('Payment', { amount: bcs.u64(), recipient: bcs.Address, coin: bcs.string() })
const amount = bcs.option(bcs.u64())
const Withdrawal = bcs.struct('Withdrawal', { type: amount, variant: amount, min: amount, max: amount })

/**
 * Reads what a structure sells from its actions, so prices always come from the chain. Anything
 * that differs from what `stockShop` writes is left out.
 */
export function readOffers(actions, ids = live) {
  const found = new Map()
  for (const { key, value } of actions?.contents ?? []) {
    const [, type, lot] = /^rusty_sell_(\d+)_(\d+)$/.exec(key) ?? []
    const offer = offers.find((entry) => entry.type === type)
    // The chain stores requirements last to first.
    const [take, pay, more] = value.requirements
    if (!offer || !offer.lots.includes(Number(lot)) || !pay || more) continue
    const [payment, module, name] = pay.type_name.split('::')
    if (module !== 'payment' || name !== 'Payment' ||
        '0x' + take.type_name !== ids.inventoryTypes + '::inventory::Withdrawal') continue
    const price = Payment.parse(fromBase64(pay.data))
    const goods = Withdrawal.parse(fromBase64(take.data))
    const quantity = String(BigInt(lot) * offer.base)
    if ('0x' + price.coin !== ids.eve || goods.type !== type || goods.variant !== null ||
        goods.min !== quantity || goods.max !== quantity || BigInt(price.amount) % BigInt(lot)) continue
    const entry = { ...offer, price: BigInt(price.amount) / BigInt(lot), lots: [Number(lot)],
      bay: String(take.component_id), recipient: price.recipient, payment: '0x' + payment }
    const known = found.get(type)
    if (!known) found.set(type, entry)
    else if (['price', 'bay', 'recipient', 'payment'].every((field) => known[field] === entry[field]))
      known.lots.push(Number(lot))
  }
  // Without the smallest lot, some amounts could not be bought.
  return [...found.values()].filter((offer) => offer.lots.includes(1))
}

/** Reads a price in EVE. Contracts count whole billionths. */
export function parsePrice(text) {
  const [, whole, part = ''] = /^(\d{1,9})(?:[.,](\d{1,9}))?$/.exec(text.trim()) ?? []
  const price = whole && BigInt(whole) * EVE + BigInt(part.padEnd(9, '0'))
  if (!price) throw Error('Enter a price above 0, such as 20 or 0.2.')
  return price
}

const eveDigits = new Intl.NumberFormat('en-US', { maximumFractionDigits: 9 })
export const eve = (price) => eveDigits.format(Number(price) / 1e9)

/** Splits a whole amount into the fewest lots, largest first. */
export function splitLots(offer, amount) {
  if (!Number.isSafeInteger(amount) || amount < 1) throw Error('Choose a whole amount.')
  const parts = []
  let left = amount
  for (const lot of offer.lots.toSorted((a, b) => b - a)) {
    const count = Math.floor(left / lot)
    if (parts.length + count > MAX_LOTS) throw Error('That is too much for one purchase.')
    for (let i = 0; i < count; i++) parts.push(lot)
    left -= count * lot
  }
  return parts
}

export const priceOf = (offer, amount) => offer.price * BigInt(amount)

/** Calls bound to one transaction, one entity and the cap of its owner. */
function handlers(t, ids, entity, cap) {
  const call = (target, args, typeArguments) => t.moveCall({ target, arguments: args, typeArguments })
  const core = (name, args, types) => call(ids.core + '::' + name, args, types)
  const complete = (request) => core('entity::complete_request', [entity, request])
  // Changes to actions and rules need the owner.
  const owned = (request) => {
    core('entity::verify_owner', [entity, request, cap])
    complete(request)
  }
  const enable = (name, requirements) => owned(core('entity::enable_action', [entity, t.pure.string(name),
    core('action::new', [t.makeMoveVec({ type: ids.coreTypes + '::requirement::Requirement', elements: requirements })])]))
  const disable = (name) => owned(core('entity::disable_action', [entity, t.pure.string(name)]))
  const online = (request) => call(ids.power + '::grid_load::assert_online', [entity, request, t.object.clock()])
  return { call, core, complete, owned, enable, disable, online }
}

/** Runs `body` with an assembly's cap, borrowed from its owner's character when that holds it. */
function withCap(t, ids, access, body) {
  if (!access.holder) return body(t.object(access.cap))
  const holder = t.object(access.holder)
  const [cap, receipt] = t.moveCall({
    target: ids.core + '::entity::borrow_access',
    arguments: [holder, t.object(access.holderCap), t.receivingRef(access.structureCap)],
  })
  body(cap)
  t.moveCall({ target: ids.core + '::entity::return_access', arguments: [holder, cap, receipt] })
}

/**
 * Owner: puts the offers on sale from one storage bay, or takes them off when `selling` is empty.
 * `existing` names the actions the structure has now. Only this shop's actions are touched.
 */
export function stockShop(t, ids, { entity: address, bay, access, recipient, existing = [] }, selling = offers) {
  withCap(t, ids, access, (cap) => {
    const entity = t.object(address)
    const { call, core, owned, enable, disable } = handlers(t, ids, entity, cap)
    const cargoOut = [ids.inventoryTypes + '::inventory::CargoOut']
    const named = (name) => t.pure.option('string', name)
    const kept = new Set(selling.flatMap((offer) => offer.lots.map((lot) => actionName(offer, lot))))
    for (const name of existing.filter((name) => name.startsWith('rusty_sell_'))) {
      disable(name)
      if (!kept.has(name)) owned(core('access::clear_rule', [entity, named(name)], cargoOut))
    }
    for (const offer of selling) {
      for (const lot of offer.lots) {
        const name = actionName(offer, lot)
        const quantity = BigInt(lot) * offer.base
        enable(name, [
          // The payment comes first, so nothing leaves the bay unpaid.
          call(ids.payment + '::payment::payment_requirement',
            [t.pure.u64(priceOf(offer, lot)), t.pure.address(recipient)], [ids.eve]),
          call(ids.inventory + '::inventory::withdraw_requirement', [
            t.pure.u64(bay), t.pure.option('u64', offer.type), t.pure.option('u64', null),
            t.pure.option('u64', quantity), t.pure.option('u64', quantity),
          ]),
        ])
        // Anyone may take cargo out through this one action, once its price is paid.
        owned(core('access::set_rule', [entity, named(name),
          t.makeMoveVec({ type: ids.coreTypes + '::requirement::Requirement', elements: [] })], cargoOut))
      }
    }
  })
}

/**
 * Buyer: pays, takes the goods and puts them into the docked ship, all in one transaction.
 * The ship's deposit action exists only inside this transaction.
 */
export function buy(t, ids, { shop, ship, offer, amount, item }) {
  const lots = splitLots(offer, amount)
  withCap(t, ids, ship.access, (cap) => {
    const pub = t.object(shop)
    const sale = handlers(t, ids, pub)
    const goods = lots.map((lot) => {
      const request = sale.core('entity::interact', [pub, t.pure.string(actionName(offer, lot))])
      sale.call(ids.payment + '::payment::pay',
        [request, coinWithBalance({ type: ids.eve, balance: priceOf(offer, lot) })], [ids.eve])
      const key = sale.call(ids.variant + '::variant::new_key',
        [t.pure.string(item.tenant), t.pure.u64(item.type_id), t.pure.u64(item.variant_id)])
      const taken = sale.call(ids.inventory + '::inventory::withdraw',
        [pub, request, key, t.pure.u64(BigInt(lot) * offer.base)])
      sale.online(request)
      sale.core('access::resolve', [pub, request])
      sale.complete(request)
      return taken
    })

    const vessel = t.object(ship.entity)
    const hold = handlers(t, ids, vessel, cap)
    const none = t.pure.option('u64', null)
    hold.enable('rusty_receive', [
      hold.core('access_cap::owner_requirement', []),
      hold.call(ids.inventory + '::inventory::deposit_requirement', [t.pure.u64(ship.bay), none, none, none, none]),
    ])
    const request = hold.core('entity::interact', [vessel, t.pure.string('rusty_receive')])
    hold.core('entity::verify_owner', [vessel, request, cap])
    hold.call(ids.inventory + '::inventory::deposit_batch', [vessel, request,
      t.makeMoveVec({ type: ids.inventoryTypes + '::item::Item', elements: goods })])
    hold.online(request)
    hold.core('access::verify_owner', [vessel, request, cap])
    hold.complete(request)
    hold.disable('rusty_receive')
  })
  return { lots, price: priceOf(offer, amount) }
}
