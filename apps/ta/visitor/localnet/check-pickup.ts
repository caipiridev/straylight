// Copy into the pinned builder-scaffold's examples/trading-post/scripts/src.
import assert from 'node:assert/strict'
import {
  addCharacters,
  attachManifest,
  completeRequest,
  deposit,
  enableAction,
  interact,
  MASS_UNIT,
  newManifest,
  removeCharacters,
  undock,
  verifyOwner,
  withdraw,
  withdrawRequirement,
} from '@evefrontier/world-sdk'
import { Transaction } from '@mysten/sui/transactions'
import {
  execute,
  loadContext,
  localAccount,
  NETWORK,
  simulateFailure,
} from './lib/context.js'
import { ensureShipReady, snapshot } from './lib/steps.js'
import {
  findAccessCap,
  hasOwnerAction,
  type OwnedAssembly,
  withAssemblyCap,
} from './lib/world.js'

if (NETWORK !== 'localnet') throw Error('This fixture runs only on localnet.')

const ctx = loadContext()
const rpc = new URL(ctx.rpcUrl)
assert.equal(
  rpc.origin,
  'http://127.0.0.1:9000',
  'Use the scaffold loopback Sui node.',
)
const {
  client,
  world,
  seller,
  buyer,
  outsider,
  post,
  buyerShip,
  outsiderShip,
} = ctx
assert(outsider && outsiderShip, 'The fixture needs both local riders.')

const action = 'straylight_local_pickup'
const key = ctx.items.fuel
const quantity = MASS_UNIT
const sellerAddress = seller.toSuiAddress()
const buyerAddress = buyer.toSuiAddress()
const outsiderAddress = outsider.toSuiAddress()
assert(
  !(await hasOwnerAction(client, world, sellerAddress, post.entity, action)),
  'Start with a fresh localnet fixture before running pickup again.',
)

const createList = new Transaction()
const manifestCap = newManifest(
  createList,
  world,
  'Rusty Thruster localnet fixture',
)
createList.transferObjects([manifestCap], sellerAddress)
const { created } = await execute(ctx, createList, seller)
const manifest = Object.entries(created).find(([kind]) =>
  kind.endsWith('::manifest::Manifest'),
)?.[1]
const cap = Object.entries(created).find(([kind]) =>
  kind.endsWith('::manifest::ManifestCap'),
)?.[1]
assert(manifest && cap, 'The local manifest and author cap must both exist.')
const manifestId = manifest

const setup = new Transaction()
addCharacters(setup, world, manifest, cap, [buyerShip.character])
await withAssemblyCap(setup, client, world, sellerAddress, post, (postCap) => {
  const pub = setup.object(post.entity)
  attachManifest(setup, world, pub, postCap, manifest, cap)
  enableAction(
    setup,
    world,
    pub,
    action,
    [
      withdrawRequirement(setup, world, post.inventory, {
        typeId: key.typeId,
        variantId: key.variantId,
        minQuantity: quantity,
        maxQuantity: quantity,
      }),
    ],
    postCap,
  )
})
await execute(ctx, setup, seller)
await ensureShipReady(ctx)
await ensureShipReady(ctx, outsider, outsiderShip)

async function pickup(
  address: string,
  ship: OwnedAssembly,
  amount = quantity,
  item = key,
) {
  const tx = new Transaction()
  const characterCap = await findAccessCap(
    client,
    world,
    address,
    ship.character,
  )
  await withAssemblyCap(tx, client, world, address, ship, (shipCap) => {
    const pub = tx.object(post.entity)
    const source = interact(tx, world, pub, action)
    const received = withdraw(
      tx,
      world,
      pub,
      source,
      {
        accessBy: 'member',
        manifest: manifestId,
        character: ship.character,
        characterCap: characterCap.objectId,
      },
      { key: item, quantity: amount },
    )
    completeRequest(tx, world, pub, source)

    const target = tx.object(ship.entity)
    const destination = interact(tx, world, target, 'ship_deposit')
    verifyOwner(tx, world, target, destination, shipCap)
    deposit(tx, world, target, destination, shipCap, received)
    completeRequest(tx, world, target, destination)
  })
  return tx
}

async function rejects(
  tx: Transaction,
  address: string,
  reason: RegExp,
  label: string,
) {
  const failure = await simulateFailure(ctx, tx, address)
  assert.match(failure ?? '', reason, label)
  console.log(`${label}: ${failure}`)
}

const before = await snapshot(ctx)
assert.equal(
  await simulateFailure(
    ctx,
    await pickup(buyerAddress, buyerShip),
    buyerAddress,
  ),
  undefined,
)
assert.deepEqual(
  await snapshot(ctx),
  before,
  'Unsigned simulation must leave balances unchanged.',
)
console.log('Listed, docked rider passed unsigned simulation.')
await rejects(
  await pickup(outsiderAddress, outsiderShip),
  outsiderAddress,
  /ENotListed|Character is not on the manifest/i,
  'Unlisted rider',
)
await rejects(
  await pickup(buyerAddress, buyerShip, 2n * quantity),
  buyerAddress,
  /EQuantityAboveMax|Quantity above the allowed maximum/i,
  'Oversized pickup',
)
await rejects(
  await pickup(buyerAddress, buyerShip, quantity, ctx.items.ore),
  buyerAddress,
  /EItemTypeNotAllowed|Item type not allowed/i,
  'Wrong item type',
)
await rejects(
  await pickup(buyerAddress, buyerShip, quantity, {
    ...key,
    variantId: key.variantId + 1n,
  }),
  buyerAddress,
  /EItemVariantNotAllowed|Item variant not allowed/i,
  'Wrong item variant',
)

await execute(ctx, await pickup(buyerAddress, buyerShip), buyer)
const after = await snapshot(ctx)
assert.deepEqual(after, {
  ...before,
  postFuel: before.postFuel - quantity,
  shipFuel: before.shipFuel + quantity,
})
console.log(
  'Local settlement moved exactly 1 kg from the pub DES to the rider DES. EVE balances were unchanged.',
)

const revoke = new Transaction()
removeCharacters(revoke, world, manifest, cap, [buyerShip.character])
await execute(ctx, revoke, seller)
await rejects(
  await pickup(buyerAddress, buyerShip),
  buyerAddress,
  /ENotListed|Character is not on the manifest/i,
  'Removed rider',
)

const restore = new Transaction()
addCharacters(restore, world, manifest, cap, [buyerShip.character])
await execute(ctx, restore, seller)
const undockFixture = new Transaction()
undock(
  undockFixture,
  world,
  undockFixture.object(post.entity),
  undockFixture.object(buyerShip.entity),
)
await execute(ctx, undockFixture, localAccount('ADMIN'))
await rejects(
  await pickup(buyerAddress, buyerShip),
  buyerAddress,
  /Dock/i,
  'Undocked rider',
)

assert.deepEqual(
  await snapshot(ctx),
  after,
  'Rejected simulations must leave both inventories unchanged.',
)
