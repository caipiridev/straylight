import { appendMove, planBatch } from './cargo.mjs'
import { SuiGraphQLClient } from '@mysten/sui/graphql'
import { Transaction } from '@mysten/sui/transactions'
import { getWallets } from '@wallet-standard/app'
import { id, core, dockingAccess, object, roster, load } from './chain.mjs'
import { buy, live, paymentPackage, stockShop } from './shop.mjs'
const pkg = '0x229a60f49a128e566b5a9b38de03cb5509a7affac5a4807854f0555e5f0c421f'
export function wallets() {
  return getWallets()
    .get()
    .filter(
      (w) =>
        w.features['standard:connect'] &&
        w.features['sui:signAndExecuteTransaction'],
    )
}
export function build(m, who, add) {
  const t = new Transaction()
  t.moveCall({
    target:
      pkg + '::manifest::' + (add ? 'add_characters' : 'remove_characters'),
    arguments: [
      t.object(id(m.id)),
      t.object(id(m.cap_id)),
      t.pure.vector('address', [id(who)]),
    ],
  })
  return t
}
export async function prepareRoster(session, m, who, add, entity) {
  const { account } = session
  if (!account.chains.includes('sui:testnet'))
    throw Error('Choose a Sui testnet account.')
  const fresh = await roster(m.id)
  if (
    fresh.rev !== m.rev ||
    fresh.cap_id !== m.cap_id ||
    fresh.members.includes(who) === add
  )
    throw Error('Roster changed. Reload first.')
  if (entity && (await load(entity)).policy?.manifest !== m.id)
    throw Error('Policy changed. Reload first.')
  const cap = await object(m.cap_id)
  if (
    cap.kind !== core + '::manifest::ManifestCap' ||
    cap.manifest_id !== m.id ||
    cap.ownerAddress !== account.address
  )
    throw Error('This wallet does not directly hold the matching ManifestCap.')
  if (add) {
    const char = await load(who)
    if (!char.components.some((c) => c.type === 'Identity'))
      throw Error('Use a Stillness character entity ID, not a wallet.')
    if (fresh.members.length >= 1000) throw Error('Roster full')
  }
  const transaction = build(m, who, add)
  transaction.setSender(account.address)
  await simulate(transaction)
  return transaction
}

export async function submit(session, m, who, add, entity) {
  const transaction = await prepareRoster(session, m, who, add, entity)
  return sign(session, transaction)
}

const client = new SuiGraphQLClient({
  url: 'https://graphql.testnet.sui.io/graphql',
  network: 'testnet',
})

export async function settled(digest) {
  const result = await client.waitForTransaction({ digest, timeout: 20000 })
  if (result.FailedTransaction)
    throw Error(
      result.FailedTransaction.status.error?.message || 'Transaction failed.',
    )
  if (!result.Transaction?.status.success)
    throw Error('Settlement unconfirmed.')
}

const powerPkg =
  '0xca40c5f12024dc2e0328888a2ab45d5ebfe613299d34cad15d8e52449ccefda9'
// Structures can hold their AccessCap under another entity, such as a character.
// Borrow it with that entity's AccessCap and return it in the same transaction.
function borrowStructureAccess(t, s, access) {
  if (!access) return { cap: t.object(id(s.cap)) }
  const holder = t.object(id(access.holder))
  const [cap, receipt] = t.moveCall({
    target: pkg + '::entity::borrow_access',
    arguments: [
      holder,
      t.object(id(access.holderCap)),
      t.receivingRef(access.structureCap),
    ],
  })
  return { cap, holder, receipt }
}

function completeStructureRequest(t, entity, req, access) {
  t.moveCall({
    target: pkg + '::entity::complete_request',
    arguments: [entity, req],
  })
  returnAccess(t, access)
}

function returnAccess(t, access) {
  if (access.holder)
    t.moveCall({
      target: pkg + '::entity::return_access',
      arguments: [access.holder, access.cap, access.receipt],
    })
}

export function powerTx(s, key, on, parentAccess = null) {
  const changes = Array.isArray(key) ? key : [{ key, on }]
  if (
    !changes.length ||
    !s.admin?.includes('set_desired_state') ||
    changes.some(
      (change) =>
        !s.grid?.modules.contents.some(
          (m) => m.key === change.key && m.value.desired_online === !change.on,
        ),
    )
  )
    throw Error('Module unavailable or already set.')
  const t = new Transaction()
  const entity = t.object(id(s.id))
  const access = borrowStructureAccess(t, s, parentAccess)
  for (const state of [false, true]) {
    const keys = changes.filter((c) => c.on === state).map((c) => BigInt(c.key))
    if (!keys.length) continue
    const req = t.moveCall({
      target: pkg + '::entity::interact',
      arguments: [entity, t.pure.string('set_desired_state')],
    })
    t.moveCall({
      target: powerPkg + '::grid_load::set_desired_states',
      arguments: [
        entity,
        req,
        t.pure.vector('u64', keys),
        t.pure.bool(state),
        t.object.clock(),
      ],
    })
    t.moveCall({
      target: pkg + '::access::verify_owner',
      arguments: [entity, req, access.cap],
    })
    t.moveCall({
      target: pkg + '::entity::complete_request',
      arguments: [entity, req],
    })
  }
  returnAccess(t, access)
  return t
}
export function metadataTx(s, edit, parentAccess = null) {
  if (!s.admin?.includes('edit_metadata'))
    throw Error('Metadata editing unavailable')
  const t = new Transaction(),
    entity = t.object(id(s.id))
  const access = borrowStructureAccess(t, s, parentAccess)
  const req = t.moveCall({
    target: pkg + '::entity::interact',
    arguments: [entity, t.pure.string('edit_metadata')],
  })
  t.moveCall({
    target: pkg + '::entity::verify_owner',
    arguments: [entity, req, access.cap],
  })
  t.moveCall({
    target:
      '0x06fef82b2ea3805244db8d36345bc765aa77dbd5929b556b42b29abba6a91c17::metadata::edit',
    arguments: [
      entity,
      req,
      t.pure.string(edit.name),
      t.pure.string(edit.description),
      t.pure.string(edit.url),
    ],
  })
  completeStructureRequest(t, entity, req, access)
  return t
}
/** Opens docking to everyone with an empty rule, or removes that rule. Nothing else is shared. */
export function dockingTx(s, open, parentAccess = null) {
  const { who, rule } = dockingAccess(s.policy)
  if (open ? !['list', 'owner'].includes(who) : !rule)
    throw Error('Docking access has changed. Refresh first.')
  const t = new Transaction()
  const entity = t.object(id(s.id))
  const access = borrowStructureAccess(t, s, parentAccess)
  const everyAction = t.pure.option('string', null)
  // Docking was added in an upgrade, so its type is named with the upgraded package.
  const typeArguments = [pkg + '::docking::Dock']
  const req = open
    ? t.moveCall({
        target: pkg + '::access::set_rule',
        typeArguments,
        arguments: [
          entity,
          everyAction,
          t.makeMoveVec({ type: core + '::requirement::Requirement', elements: [] }),
        ],
      })
    : t.moveCall({
        target: pkg + '::access::clear_rule',
        typeArguments,
        arguments: [entity, everyAction],
      })
  t.moveCall({
    target: pkg + '::entity::verify_owner',
    arguments: [entity, req, access.cap],
  })
  completeStructureRequest(t, entity, req, access)
  return t
}
async function structureAccess(s, address) {
  const cap = await object(s.cap)
  const capType = core + '::access_cap::AccessCap'
  if (cap.kind !== capType || cap.entity !== s.id)
    throw Error(
      'Could not verify this structure’s AccessCap. Refresh and retry.',
    )
  if (!cap.ownerAddress)
    throw Error('This structure’s AccessCap has an unsupported owner.')
  if (cap.ownerAddress === address) return null

  const holder = await object(cap.ownerAddress, { optional: true })
  if (!holder)
    throw Error(
      'Connect the wallet that holds this structure’s AccessCap (' +
        cap.ownerAddress +
        ').',
    )
  if (
    holder.kind !== core + '::entity::Entity' ||
    holder.key?.tenant !== 'stillness'
  )
    throw Error('This structure’s AccessCap is held by an unsupported object.')

  const holderCap = await object(holder.access_cap_id)
  if (holderCap.kind !== capType || holderCap.entity !== cap.ownerAddress)
    throw Error(
      'Could not verify the entity that holds this structure’s AccessCap.',
    )
  if (holderCap.ownerAddress !== address)
    throw Error(
      'Connect the wallet that controls the entity holding this structure’s AccessCap.',
    )

  return {
    holder: cap.ownerAddress,
    holderCap: holder.access_cap_id,
    structureCap: {
      objectId: s.cap,
      version: String(cap.rev),
      digest: cap.digest,
    },
  }
}

export async function preview(
  s,
  key,
  on,
  address,
  edit = null,
  onStage = () => {},
) {
  onStage('ownership')
  const access = await structureAccess(s, address)
  onStage('simulation')
  const t = typeof edit?.docking === 'boolean'
    ? dockingTx(s, edit.docking, access)
    : edit
      ? metadataTx(s, edit, access)
      : powerTx(s, key, on, access)
  t.setSender(address)
  await simulate(t)
  return t
}

async function simulate(t) {
  const sim = await client.simulateTransaction({
    transaction: t,
    signal: AbortSignal.timeout(25000),
  })
  if (!sim.Transaction?.status?.success)
    throw Error(
      'Simulation failed: ' +
        (sim.FailedTransaction?.status?.error?.message ||
          'check permissions and network'),
    )
}
export async function changeStructure(
  session,
  s,
  key,
  on,
  edit = null,
  onStage = () => {},
) {
  const { account } = session
  onStage('structure')
  if (!account.chains.includes('sui:testnet'))
    throw Error('Select Sui testnet in EVE Vault.')
  const fresh = await load(s.id)
  if (fresh.rev !== s.rev || fresh.cap !== s.cap)
    throw Error('Structure changed. Refresh first.')
  const transaction = await preview(
    fresh,
    key,
    on,
    account.address,
    edit,
    onStage,
  )

  return sign(session, transaction, onStage)
}

async function sign({ wallet, account }, transaction, onStage = () => {}) {
  onStage('handoff')
  const json = await transaction.toJSON()
  const currentAccount = wallet.accounts.find(
    (a) => a.address === account.address && a.chains.includes('sui:testnet'),
  )
  const signing = wallet.features['sui:signAndExecuteTransaction']
  if (!getWallets().get().includes(wallet) || !currentAccount || !signing)
    throw Error('Reconnect the selected wallet.')

  onStage('approval')
  const result = await signing.signAndExecuteTransaction({
    transaction: { toJSON: async () => json },
    account: currentAccount,
    chain: 'sui:testnet',
  })
  if (!result?.digest)
    throw Error(
      'EVE Vault returned no transaction digest. Refresh to check the chain before retrying.',
    )
  return result.digest
}

/** Owner: sets what the structure sells from one bay. An empty list closes the shop. */
export async function changeShop(session, s, { bay, selling }, onStage = () => {}) {
  const address = session.account.address
  onStage('structure')
  const fresh = await load(s.id)
  if (fresh.rev !== s.rev || fresh.cap !== s.cap)
    throw Error('Structure changed. Refresh first.')
  onStage('ownership')
  const access = (await structureAccess(fresh, address)) ?? { cap: fresh.cap }
  const t = new Transaction()
  t.setSender(address)
  stockShop(t, { ...live, payment: paymentPackage }, {
    entity: fresh.id,
    bay,
    access,
    recipient: address,
    existing: fresh.actions?.contents.map((action) => action.key),
  }, selling)
  onStage('simulation')
  await simulate(t)
  return sign(session, t, onStage)
}

/** Visitor: buys goods into the bay of a docked ship. */
export async function purchase(session, shop, { ship, bay, offer, amount, item }, onStage = () => {}) {
  const address = session.account.address
  onStage('ownership')
  const access = (await structureAccess(ship, address)) ?? { cap: ship.cap }
  const t = new Transaction()
  t.setSender(address)
  buy(t, { ...live, payment: offer.payment }, {
    shop, offer, amount, item, ship: { entity: ship.id, bay, access },
  })
  onStage('simulation')
  await simulate(t)
  // Picks the EVE coins, which the wallet cannot do by itself.
  await t.prepareForSerialization({ client })
  return sign(session, t, onStage)
}

export async function transferCargo(session, ship, move) {
  const address = session.account.address
  const fresh = await load(ship.id)
  const moves = move.moves ?? [move]
  const checked = planBatch(fresh, move.from, move.to, moves)
  if (
    fresh.rev !== ship.rev ||
    fresh.cap !== ship.cap ||
    checked.used !== move.used ||
    checked.moves.some(
      (m, i) =>
        m.before !== moves[i].before || m.existing !== moves[i].existing,
    )
  )
    throw Error('Inventory changed. Refresh and review again.')
  const parent = await structureAccess(fresh, address)
  const t = new Transaction()
  t.setSender(address)
  const entity = t.object(id(ship.id))
  const access = borrowStructureAccess(t, fresh, parent)
  for (const entry of checked.moves)
    appendMove(t, entity, access.cap, entry, pkg, powerPkg)
  returnAccess(t, access)
  await simulate(t)
  return sign(session, t)
}
