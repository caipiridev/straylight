// Copy into the pinned builder-scaffold's examples/trading-post/scripts/src.
// Runs src/shop.mjs, the code the app uses, against a disposable local chain.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { copyFileSync } from 'node:fs'
import { join } from 'node:path'
import {
  completeRequest,
  deriveVariantId,
  eveCoinType,
  gameItemToChain,
  interact,
  registerVariant,
  undock,
  VALUE_SCALE,
  type VariantKeyInput,
  verifyOwner,
} from '@evefrontier/world-sdk'
import type { Signer } from '@mysten/sui/cryptography'
import { Transaction } from '@mysten/sui/transactions'
import {
  EXAMPLES, execute, executeSponsored, LOCAL_INVENTORY, LOCAL_TENANT, loadContext, localAccount, NETWORK, ROOT, simulateFailure,
} from './lib/context.js'
import {
  EVE, eveBalance, findAccessCap, itemBalances, type OwnedAssembly, ownerActionNames, withAssemblyCap,
} from './lib/world.js'

if (NETWORK !== 'localnet') throw Error('This fixture runs only on localnet.')
const { offers, stockShop, buy, priceOf, readOffers } = await import(process.env.SHOP_MODULE!)

const ctx = loadContext()
const { client, world, seller, buyer, outsider, post, buyerShip, outsiderShip } = ctx
assert.equal(new URL(ctx.rpcUrl).origin, 'http://127.0.0.1:9000')
assert(outsider && outsiderShip)
const admin = localAccount('ADMIN')
const sponsor = localAccount('SPONSOR')
const seat = seller.toSuiAddress()

// Publish the payment contract.
copyFileSync(join(EXAMPLES, 'vendor/world-contracts/Pub.localnet.toml'), join(ROOT, 'scripts/.state/Pub.shop.toml'))
const output = execFileSync('docker', ['exec', '-w', '/scaffold/trading-post/move/shop', 'straylight-shop', 'sh', '-c',
  `sui client switch --address ${seat} >/dev/null && sui client test-publish --build-env testnet ` +
  '--pubfile-path /scaffold/trading-post/scripts/.state/Pub.shop.toml --json; status=$?; ' +
  'sui client switch --address ADMIN >/dev/null; exit $status'], { encoding: 'utf8', maxBuffer: 1 << 26, stdio: ['ignore', 'pipe', 'ignore'] })
const payment = JSON.parse(output.slice(output.indexOf('{'))).objectChanges.find((c: { type: string }) => c.type === 'published').packageId

const pkg = world.packageOverrides!
const ids = {
  core: pkg.core, coreTypes: pkg.core, inventory: pkg.inventory, inventoryTypes: pkg.inventory,
  variant: pkg.variant, power: pkg.power, eve: eveCoinType(world), payment,
}
const [homeostatic, psyche, salve, fuel] = offers

// Stock the pub as the game would: two fuel variants and 30 of each product.
const item = (offer: { type: string }, variant = '0') => ({ tenant: LOCAL_TENANT, type_id: offer.type, variant_id: variant })
const key = (i: ReturnType<typeof item>): VariantKeyInput => ({ tenant: i.tenant, typeId: BigInt(i.type_id), variantId: BigInt(i.variant_id) })
const good = item(fuel, '48751')
const plain = item(fuel, '59926')
const stock: [ReturnType<typeof item>, bigint][] = [
  [item(homeostatic), 30n], [item(psyche), 30n], [item(salve), 30n], [good, 20_000n * fuel.base], [plain, 50n * fuel.base],
]
{
  const tx = new Transaction()
  for (const [i] of stock) registerVariant(tx, world, i.type_id === fuel.type
    ? { key: key(i), kind: 'mass', unitVolume: VALUE_SCALE / 1_000n, values: [
        { propertyId: 208, magnitude: 90n * VALUE_SCALE }, { propertyId: 209, magnitude: 0n },
        { propertyId: 210, magnitude: 14n * VALUE_SCALE }, { propertyId: 211, magnitude: 5n * VALUE_SCALE }] }
    : { key: key(i), kind: 'units', unitVolume: VALUE_SCALE / 100n, values: [] })
  await execute(ctx, tx, admin)
}
for (const [i, quantity] of stock) {
  const tx = new Transaction()
  await withAssemblyCap(tx, client, world, seat, post, (cap) => {
    const entity = tx.object(post.entity)
    const request = interact(tx, world, entity, `bridge_in_${LOCAL_INVENTORY}`)
    verifyOwner(tx, world, entity, request, cap)
    gameItemToChain(tx, world, entity, request, cap, { variant: deriveVariantId(world, key(i)), quantity })
    completeRequest(tx, world, entity, request)
  })
  await executeSponsored(ctx, tx, seller, sponsor)
}

async function access(owner: Signer, assembly: OwnedAssembly) {
  return {
    holder: assembly.character,
    holderCap: (await findAccessCap(client, world, owner.toSuiAddress(), assembly.character)).objectId,
    structureCap: await findAccessCap(client, world, assembly.character, assembly.entity),
  }
}
async function restock(selling?: unknown[]) {
  const tx = new Transaction()
  stockShop(tx, ids, {
    entity: post.entity, bay: post.inventory, access: await access(seller, post), recipient: seat,
    existing: await ownerActionNames(client, world, seat, post.entity),
  }, selling)
  await execute(ctx, tx, seller)
}
async function purchase(who: Signer, ship: OwnedAssembly, order: object) {
  const tx = new Transaction()
  buy(tx, ids, { shop: post.entity, ship: { entity: ship.entity, bay: ship.inventory, access: await access(who, ship) }, ...order })
  return tx
}
const keys = [...stock.map(([i]) => key(i)), ctx.items.fuel, ctx.items.ore]
const bay = (a: OwnedAssembly) => itemBalances(client, world, seat, a.entity, a.inventory, keys)
const state = async () => ({
  pub: await bay(post), ship: await bay(buyerShip),
  seller: await eveBalance(client, world, seat), buyer: await eveBalance(client, world, buyer.toSuiAddress()),
})
async function rejects(label: string, reason: RegExp, order: object, who: Signer = buyer, ship = buyerShip) {
  let failure: string | undefined
  try {
    failure = await simulateFailure(ctx, await purchase(who, ship, order), who.toSuiAddress())
  } catch (error) {
    failure = String((error as Error).message)
  }
  assert.match(failure ?? 'It passed.', reason, label)
  console.log(`refused: ${label} · ${failure!.match(/'E\w+'/)?.[0] ?? failure!.slice(0, 90)}`)
}

await rejects('buying before the shop is open', /action/i, { offer: salve, amount: 1, item: item(salve) })
await restock()
console.log('shop open:', (await ownerActionNames(client, world, seat, post.entity)).join(', '))

{
  // The index follows the chain with a short delay.
  let actions: { contents: unknown[] } = { contents: [] }
  for (let tries = 0; tries < 40 && !actions.contents.length; tries++) {
    await new Promise((done) => setTimeout(done, 500))
    const response = await fetch('http://127.0.0.1:9125/graphql', { method: 'POST', headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ query: `{address(address:"${post.entity}"){dynamicFields(first:50){nodes{name{type{repr}} value{... on MoveValue{json}}}}}}` }) })
    const { data } = await response.json()
    actions = data.address.dynamicFields.nodes.find((n: { name: { type: { repr: string } } }) => n.name.type.repr.endsWith('::OwnerActionsKey')).value.json
  }
  // The SDK names the coin by its registry name, and the chain by its package.
  const read = readOffers(actions, { ...ids, eve: `${pkg.currency}::EVE::EVE` })
  assert.deepEqual(read.map(({ type, price, lots }: typeof fuel) => ({ type, price, lots: lots.toSorted((a: number, b: number) => a - b) })).toSorted((a: typeof fuel, b: typeof fuel) => a.type.localeCompare(b.type)),
    offers.map(({ type, price, lots }: typeof fuel) => ({ type, price, lots })).toSorted((a: typeof fuel, b: typeof fuel) => a.type.localeCompare(b.type)))
  assert(read.every((offer: { recipient: string; payment: string }) => offer.recipient === seat && offer.payment === payment))
  console.log('prices read back from the chain match')
}

// Real purchases, with exact amounts checked on both sides.
for (const [offer, amount, i, index] of [
  [homeostatic, 1, item(homeostatic), 0], [psyche, 12, item(psyche), 1], [salve, 3, item(salve), 2], [fuel, 1234, good, 3],
] as const) {
  const before = await state()
  const tx = await purchase(buyer, buyerShip, { offer, amount, item: i })
  await execute(ctx, tx, buyer)
  const after = await state()
  const quantity = BigInt(amount) * offer.base
  const price = priceOf(offer, amount)
  assert.equal(after.pub[index], before.pub[index] - quantity)
  assert.equal(after.ship[index], before.ship[index] + quantity)
  assert.equal(after.seller, before.seller + price)
  assert.equal(after.buyer, before.buyer - price)
  before.pub.forEach((n, at) => at === index || assert.equal(after.pub[at], n))
  console.log(`bought ${amount} ${offer.name} for ${Number(price) / Number(EVE)} EVE`)
}

const before = await state()
const one = { offer: salve, amount: 1, item: item(salve) }
await rejects('paying 19 EVE instead of 20', /EWrongAmount|not the required amount/i, { ...one, offer: { ...salve, price: 19n * EVE } })
await rejects('taking 2 for the price of 1', /Quantity above/i, { ...one, offer: { ...salve, base: 2n } })
await rejects('taking fuel through the salve offer', /EItemTypeNotAllowed/, { ...one, item: good })
await rejects('taking other cargo through the fuel offer', /EItemTypeNotAllowed/, { offer: fuel, amount: 1, item: { tenant: LOCAL_TENANT, type_id: '7', variant_id: '1' } })
await rejects('more than is in stock', /./, { offer: fuel, amount: 60, item: plain })
await rejects('more than the buyer can pay', /insufficient.*(balance|coin)|not enough/i, { offer: salve, amount: 27, item: item(salve) })
await rejects('using the ship of someone else', /./, {
  ...one, ship: { entity: buyerShip.entity, bay: buyerShip.inventory, access: await access(outsider, outsiderShip) },
}, outsider, outsiderShip)
{
  // The offer without its payment step.
  const tx = new Transaction()
  const request = interact(tx, world, tx.object(post.entity), 'rusty_sell_95340_1')
  tx.moveCall({ target: `${ids.core}::entity::complete_request`, arguments: [tx.object(post.entity), request] })
  assert.match(await simulateFailure(ctx, tx, buyer.toSuiAddress()) ?? 'It passed.', /requirement|complete/i)
  console.log('refused: skipping the payment')
}
assert.equal(await simulateFailure(ctx, await purchase(outsider, outsiderShip, one), outsider.toSuiAddress()), undefined)
console.log('allowed: a docked stranger on no list can buy')

// The owner changes a price, then takes one product off sale.
await restock([{ ...salve, price: 25n * EVE }, fuel])
await rejects('the old price after a change', /EWrongAmount|not the required amount/i, one)
assert.equal(await simulateFailure(ctx, await purchase(buyer, buyerShip, { ...one, offer: { ...salve, price: 25n * EVE } }), buyer.toSuiAddress()), undefined)
// The largest purchase: 40 lots, at a test price the buyer can afford.
await restock([{ ...fuel, price: EVE / 1000n }])
assert.equal(await simulateFailure(ctx, await purchase(buyer, buyerShip, { offer: { ...fuel, price: EVE / 1000n }, amount: 13_999, item: good }), buyer.toSuiAddress()), undefined)
console.log('allowed: 13,999 kg in 40 lots, the most lots for one purchase')
await rejects('a product taken off sale', /action/i, { offer: psyche, amount: 1, item: item(psyche) })
await restock([])
assert.deepEqual((await ownerActionNames(client, world, seat, post.entity)).filter((name) => name.startsWith('rusty_')), [])
await rejects('buying after the shop is closed', /action/i, one)
await restock()
assert(!(await ownerActionNames(client, world, seat, buyerShip.entity)).includes('rusty_receive'))
{
  const tx = new Transaction()
  undock(tx, world, tx.object(post.entity), tx.object(buyerShip.entity))
  await execute(ctx, tx, admin)
}
await rejects('buying while undocked', /dock/i, one)
assert.deepEqual(await state(), before)
console.log('Balances did not change during any refused attempt. All shop checks passed.')
