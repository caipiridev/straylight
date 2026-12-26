<script>
  import Engineering from './Engineering.svelte'
  import { readLocal, saveLocal, recordFuel } from './localFleet.mjs'
  let profiles = $state(readLocal('profiles', {}))
  function customize(id, profile) {
    const next = { ...profiles, [id]: profile }
    saveLocal('profiles', next)
    profiles = next
  }

  import Fleet from './Fleet.svelte'
  import Bridge from './Bridge.svelte'
  import { mass } from './cargo.mjs'
  import Equipment from './Equipment.svelte'
  import Cargo from './Cargo.svelte'
  import pubArt from './rusty-thruster.png'
  import { moved } from './cargo.mjs'
  import { transferCargo } from './wallet.mjs'
  const pubId =
    '0xeac3e1481432efdea03558fe2cab0d2baa25d7f9144dea8217cd79989f73e15c'
  import { getWallets } from '@wallet-standard/app'
  import { onMount, tick } from 'svelte'
  import { invoke, isTauri } from '@tauri-apps/api/core'
  import { dockingAccess,
    entityId,
    id as suiId,
    load,
    discover,
    estimate,
    characterNames,
  } from './chain.mjs'
  import Emblem from './Emblem.svelte'
  import Layout from './Layout.svelte'
  import Settings from './Settings.svelte'
  import { wallets, changeShop, changeStructure, submit, settled } from './wallet.mjs'
  import types from './types.json'
  import Freight from './Freight.svelte'
  import ShopSettings from './ShopSettings.svelte'
  import { eve, readOffers } from './shop.mjs'
  const snapshots =
    import.meta.env.MODE === 'wallet'
      ? {}
      : import.meta.glob('./snapshot.json', { eager: true, import: 'default' })
  const saved = snapshots['./snapshot.json']
  const native = isTauri()
  const startsSignedOut = preference('signed-out', '0') === '1'
  let signedOut = $state(startsSignedOut)
  let accountHeading = $state(null)
  const tabs = [
    'Storage',
    'Engineering',
    'Access',
    null, // Legacy Components links use slot 3.
    'Layout',
    'Settings',
    'Overview',
    'Activity',
    'Shop',
  ]
  // DaOpa's Modules Explorer maps EF type IDs to graphic IDs.
  const moduleArt = {
    99033: 36918,
    98849: 36357,
    98999: 36916,
    98662: 36958,
    97517: 36921,
    95302: 36896,
    98997: 36885,
    98996: 36899,
  }
  const art = new Set(
    '83839 98666 99483 99001 99388 99200 98667 98376 72244 77518 99221 98614 95326 98613 98692 98848 98308 97518 95320 98838 98511 96055 95323'.split(
      ' ',
    ),
  )
  const saveStages = {
    structure: ['Structure check', 'Checking the latest structure…'],
    ownership: ['Ownership check', 'Checking your wallet’s AccessCap…'],
    simulation: [
      'Simulation',
      'Simulating the metadata update on Sui testnet…',
    ],
    handoff: ['Wallet handoff', 'Preparing the transaction for EVE Vault…'],
    approval: [
      'EVE Vault',
      'Waiting for EVE Vault. Check Brave for the approval window.',
    ],
  }
  const fmt = (n, d = 2) =>
    Number(n).toLocaleString('en-US', { maximumFractionDigits: d })
  const volume = (x) => fmt(Number(x) / 1e9)
  const short = (x) => x.slice(0, 9) + '…' + x.slice(-6)
  function stack(b) {
    const d = Number(b.decimals),
      v = String(b.quantity).padStart(d + 1, '0')
    const integer = BigInt(d ? v.slice(0, -d) : v).toLocaleString('en-US')
    const fraction = d ? v.slice(-d).replace(/0+$/, '') : ''
    return integer + (fraction ? '.' + fraction : '') + (d === 9 ? ' kg' : '')
  }
  function initialShip() {
    if (native && saved) {
      try {
        const cached = JSON.parse(localStorage.getItem('ta:last:' + saved.id))
        if (cached?.id === saved.id && cached.seen > saved.seen)
          return { ...cached, snapshot: true }
      } catch {
        /* Fall back to the bundled snapshot. */
      }
    }
    return saved
  }
  let initialBay = $state(0)
  let ship = $state.raw(startsSignedOut ? null : initialShip()),
    fuel = $state({}),
    tab = $state(6),
    target = $state(startsSignedOut ? '' : saved?.gameId || saved?.id || '')
  let busy = $state(false),
    message = $state(''),
    saveStatus = $state(null),
    fleet = $state.raw([]),
    session = $state.raw(null),
    friend = $state(''),
    dialog,
    pending = $state.raw(null)
  let move = $derived(pending?.move)
  let metadata = $derived(
    ship?.components.find((c) => c.type === 'Metadata')?.data,
  )
  let powerDrafts = $state.raw({})
  let draft = $derived(powerDrafts[ship?.id] || {})
  function updatePowerDraft(data, next) {
    const changed = (data.grid?.modules.contents || [])
      .filter((m) =>
        typeof next[m.key] === 'boolean' && next[m.key] !== m.value.desired_online,
      )
      .map((m) => [m.key, next[m.key]])
    powerDrafts = { ...powerDrafts, [data.id]: Object.fromEntries(changed) }
    return changed.length
  }
  let grid = $derived(ship?.grid),
    roster = $derived(ship?.manifest)
  let depots = $derived(
    ship?.stores.filter((store) => String(store.type_id) === '98662') || [],
  )
  let used = $derived(ship?.stores.reduce((n, x) => n + Number(x.used), 0) || 0)
  let capacity = $derived(
    ship?.stores.reduce((n, x) => n + Number(x.capacity), 0) || 0,
  )
  let canEdit = $derived(
    !native && session && ship && !ship.submitted && !ship.snapshot && !busy,
  )
  function component(key) {
    return ship.components.find((c) => c.key === key)
  }
  function label(c) {
    return c?.label || types[c?.data?.type_id] || c?.type || 'Module'
  }
  async function calculate() {
    const current = grid
    if (!current) {
      fuel = {}
      return
    }
    const value = native
      ? await invoke('project_fuel', { grid: current })
      : estimate(current)
    if (current === grid) {
      fuel = value
      if (!ship.snapshot && !ship.submitted) {
        try {
          recordFuel(ship.id, value.rate)
        } catch {
          message = 'Fuel history storage unavailable.'
        }
      }
    }
  }
  async function run(fn, onError = (error) => (message = error)) {
    if (busy) return
    busy = true
    message = ''
    try {
      await fn()
    } catch (err) {
      onError(String(err?.message || err))
    } finally {
      busy = false
    }
  }
  async function open(id) {
    const data = await load(entityId(id.trim()))
    if (data.manifest?.members.length <= 50) {
      try {
        data.names = await characterNames(data.manifest.members)
      } catch {
        message = 'Character names unavailable.'
      }
    }
    updatePowerDraft(data, powerDrafts[data.id] || {})
    pending = null
    initialBay = 0
    ship = { ...data, seen: new Date().toISOString() }
    if (native && data.id === saved?.id) {
      try {
        localStorage.setItem('ta:last:' + data.id, JSON.stringify(ship))
      } catch {
        message = 'Live data loaded. Offline snapshot unavailable.'
      }
    }
    saveStatus = null
    fuel = {}
    friend = ''
    await calculate()
  }

  function preference(key, fallback) {
    try {
      return localStorage.getItem('ta:' + key) ?? fallback
    } catch {
      return fallback
    }
  }
  function remember(key, value) {
    try {
      localStorage.setItem('ta:' + key, value)
    } catch {
      message = 'Preferences unavailable on this device.'
    }
  }
  let fleetScreen = $state(true)
  let choosingAccount = $state(true)
  let fleetWallet = $state('')
  let savedWallet = $state(preference('fleet-wallet', '') || (native ? saved?.fleetWallet || '' : ''))
  let walletAddress = $state('')
  let editingWallet = $state(false)
  let accountError = $state('')
  let vaultWallet = $state.raw(null)
  let vaultAccounts = $state.raw([])
  let lookingUp = $state(false)
  let accountMenu = $state(false)
  let freight = $state(false)
  // Until an account or a structure is chosen there is nothing for the console tabs to show.
  const starting = $derived(fleetScreen && choosingAccount)
  const showing = $derived(fleetScreen || freight ? null : tab === 3 ? 1 : tab)
  const structures = $derived.by(() => {
    const names = new Map(fleet.map((entry) => [entry.id, profiles[entry.id]?.name || entry.title || short(entry.id)]))
    if (ship && !names.has(ship.id)) names.set(ship.id, profiles[ship.id]?.name || ship.title)
    return [...names]
  })
  function showFleet() {
    freight = false
    fleetScreen = true
    message = ''
    if (fleetWallet && !scanning) scan(fleetWallet)
  }
  let engineeringStatus = $derived(!fleetScreen && grid && (tab === 1 || tab === 3))
  let scanning = $state(false),
    scanError = $state(''),
    scanned = $state(false),
    fleetSeen = $state(null),
    fleetSaved = $state(false)
  const introDisabled = preference('skip-intro', '0') === '1'
  let skipIntro = $state(introDisabled)
  let boot = $state(
    !startsSignedOut &&
      !location.hash &&
      !introDisabled &&
      !matchMedia('(prefers-reduced-motion: reduce)').matches,
  )
  function finishBoot() {
    if (!boot) return
    boot = false
    tick().then(() => accountHeading?.focus({ preventScroll: true }))
  }
  let generation = 0
  async function scan(address) {
    try {
      address = suiId(address)
    } catch (error) {
      scanError = error.message
      return
    }
    const token = ++generation
    const cacheKey = 'fleet:' + address
    const savedFleet = fleetWallet === address && fleetSeen
      ? { records: fleet, seen: fleetSeen }
      : readLocal(cacheKey, null)
    fleetWallet = address
    scanning = true
    scanned = false
    scanError = ''
    fleet = savedFleet?.records || []
    fleetSeen = savedFleet?.seen || null
    fleetSaved = !!savedFleet
    try {
      const result = await discover(address, (rows) => {
        if (token === generation && !savedFleet) fleet = rows
      })
      if (token !== generation) return
      scanned = true
      if (result.missing) {
        scanError = savedFleet
          ? 'Scan incomplete. Showing your last complete scan.'
          : 'Scan incomplete. Some structures may be missing.'
        return
      }
      fleet = result.records
      fleetSeen = Date.now()
      fleetSaved = false
      try {
        saveLocal(cacheKey, { records: fleet, seen: fleetSeen })
        for (const entry of fleet) recordFuel(entry.id, entry.rate)
      } catch {
        message = 'Local fleet or fuel history could not be saved.'
      }
    } catch (error) {
      if (token === generation) scanError = error.message
    } finally {
      if (token === generation) scanning = false
    }
  }
  function selectShip(key, page = 6, power = '') {
    run(async () => {
      await open(key)
      if (power) {
        const requested = Object.fromEntries(
          power.split(',').map((entry) => {
            const [module, state] = entry.split('=')
            return [module, state === '1']
          }),
        )
        const count = updatePowerDraft(ship, requested)
        message = count
          ? `${count} staged power requests from desktop. Review them before signing.`
          : 'No staged requests differ from the current structure.'
        if (count < Object.keys(requested).length && count)
          message += ' Requests already applied or unavailable were skipped.'
        history.replaceState(history.state, '', '#' + ship.id + ':1')
      }
      tab = page
      fleetScreen = false
      enterConsole()
      target = ship.id
      if (native) remember('last-ship', ship.id)
    })
  }
  function useWallet(address, vaultSession = null, showFleet = false) {
    let normalized
    try {
      normalized = suiId(address.trim())
    } catch {
      accountError = 'Enter a valid Sui wallet address.'
      walletAddress = address
      editingWallet = true
      choosingAccount = true
      fleetScreen = true
      return
    }
    session = vaultSession
    accountError = ''
    editingWallet = false
    choosingAccount = false
    if (showFleet) fleetScreen = true
    enterConsole()
    savedWallet = normalized
    remember('fleet-wallet', normalized)
    if (fleetScreen || fleetWallet !== normalized) scan(normalized)
  }
  function chooseAccount() {
    fleetScreen = true
    choosingAccount = true
    editingWallet = false
    accountError = ''
    message = ''
    tick().then(() => accountHeading?.focus())
  }
  function openSavedStructure() {
    ship = initialShip()
    if (!ship) return
    tab = 6
    fleetScreen = false
    enterConsole()
    calculate().catch((error) => (message = error.message))
  }
  let vaultStatus = $state('Checking for EVE Vault…')
  function detectVault() {
    const vault = getWallets()
      .get()
      .find((w) => /eve.?vault/i.test(w.name))
    vaultStatus = !vault
      ? 'EVE Vault not detected'
      : !wallets().includes(vault)
        ? 'EVE Vault detected · unsupported signing interface'
        : 'EVE Vault detected · not connected'
    if (vaultWallet && !getWallets().get().includes(vaultWallet)) {
      session = null
      vaultWallet = null
      vaultAccounts = []
    }
  }
  function connect() {
    run(async () => {
      if (native) {
        await invoke('open_wallet', {
          entity: fleetScreen ? '' : ship?.id || '',
          tab: fleetScreen ? 6 : tab,
        })
        message = 'Continue with EVE Vault in Brave.'
        return
      }
      const wallet = wallets().find((w) => /eve.?vault/i.test(w.name))
      if (!wallet)
        throw Error('Enable and unlock EVE Vault in Brave, then reload.')
      const { accounts } = await wallet.features['standard:connect'].connect()
      const eligible = accounts.filter((a) => a.chains.includes('sui:testnet'))
      if (!eligible.length) throw Error('Select your Stillness account on Sui testnet.')
      const previous = eligible.find((a) => suiId(a.address) === savedWallet)
      vaultWallet = wallet
      vaultAccounts = eligible
      if (fleetScreen && choosingAccount && eligible.length > 1 && !previous) return
      const account = previous || eligible[0]
      useWallet(account.address, { wallet, account })
    })
  }
  async function logOut() {
    if (busy) return
    await run(async () => {
      // Ignore results from a fleet scan started before logout.
      generation++
      const disconnect = vaultWallet?.features['standard:disconnect']
      session = null
      vaultWallet = null
      vaultAccounts = []
      pending = null
      powerDrafts = {}
      saveStatus = null
      ship = null
      fuel = {}
      friend = ''
      initialBay = 0
      tab = 6
      target = ''
      fleetScreen = true
      choosingAccount = true
      editingWallet = false
      accountError = ''
      fleetWallet = ''
      fleet = []
      fleetSeen = null
      fleetSaved = false
      scanned = false
      scanning = false
      scanError = ''
      if (location.hash)
        history.replaceState(history.state, '', location.pathname + location.search)

      signedOut = true
      freight = false
      remember('signed-out', '1')
      if (!native) {
        detectVault()
        try {
          await disconnect?.disconnect()
        } catch {
          message = 'Logged out of Straylight. Open EVE Vault to review its connection.'
        }
      }
    })
    await tick()
    accountHeading?.focus()
  }
  function enterConsole() {
    if (signedOut) {
      signedOut = false
      remember('signed-out', '0')
    }
  }
  const docking = $derived(dockingAccess(ship?.policy))
  let canReviewPower = $derived(
    ship?.admin?.includes('set_desired_state') &&
      (canEdit || (native && !ship.snapshot && !busy)),
  )
  function review(action) {
    if (native && action.changes && canReviewPower) {
      run(async () => {
        const power = action.changes
          .map(({ key, on }) => key + '=' + Number(on))
          .join(',')
        await invoke('open_wallet', { entity: ship.id, tab: 1, power })
        message = 'Power draft opened in Brave. Review it there, then refresh here after settlement.'
      })
      return
    }
    if (native && (action.docking !== undefined || action.shop !== undefined)) {
      run(async () => {
        await invoke('open_wallet', { entity: ship.id, tab: action.docking === undefined ? 8 : 2 })
        message = 'Continue with EVE Vault in Brave, then refresh here.'
      })
      return
    }
    if (!canEdit) return
    if (action.edit) saveStatus = null
    pending = action
    dialog.showModal()
  }
  function shopMatches(found, { bay, selling }) {
    return found.length === selling.length && selling.every((offer) =>
      found.some((entry) => entry.type === offer.type && entry.price === offer.price && entry.bay === bay))
  }
  function execute() {
    const action = pending
    dialog.close()
    if (!action) return
    if (!canEdit) {
      if (action.edit)
        saveStatus = {
          error: true,
          text: 'Reconnect EVE Vault or refresh the structure before saving.',
        }
      return
    }
    if (action.edit) {
      let stage = 'structure'
      run(
        async () => {
          const digest = await changeStructure(
            session,
            ship,
            null,
            null,
            action.edit,
            (step) => {
              stage = step
              saveStatus = { text: saveStages[step][1] }
            },
          )
          saveStatus = {
            text: 'Checking transaction ' + digest,
          }
          ship = { ...ship, submitted: true }
          try {
            await settled(digest)
            await open(ship.id)
            const verified = Object.entries(action.edit).every(
              ([key, value]) => metadata?.[key] === value,
            )
            saveStatus = {
              text:
                (verified
                  ? 'Metadata verified on Sui'
                  : 'Settled. Current metadata differs from the request.') +
                ' · ' +
                digest,
            }
          } catch (error) {
            saveStatus = {
              error: true,
              text:
                'Check transaction ' +
                digest +
                ' · ' +
                error.message +
                ' Refresh to verify.',
            }
          }
        },
        (error) => {
          saveStatus = {
            error: true,
            text: saveStages[stage][0] + ' · ' + error,
          }
        },
      )
      return
    }
    run(async () => {
      const digest = action.move
        ? await transferCargo(session, ship, action.move)
        : action.shop
          ? await changeShop(session, ship, action.shop, (step) => { message = step === 'simulation' ? 'Simulating the change on Sui testnet…' : saveStages[step][1] })
        : action.key || action.changes || action.docking !== undefined
          ? await changeStructure(
              session,
              ship,
              action.changes || action.key,
              action.on,
              action.docking === undefined ? null : { docking: action.docking },
              (step) => {
                message = step === 'simulation'
                  ? 'Simulating the change on Sui testnet…'
                  : saveStages[step][1]
              },
            )
          : await submit(
              session,
              roster,
              action.who,
              action.add,
              ship.id === roster.id ? null : ship.id,
            )
      const manifestId = roster?.id
      const previous = ship
      ship = { ...ship, submitted: true }
      message = 'Checking transaction ' + digest
      try {
        await settled(digest)
        await open(previous.id)
        const matches = action.move
          ? action.move.moves.every((entry) => moved(ship, entry))
          : action.shop
            ? shopMatches(readOffers(ship.actions), action.shop)
          : action.docking !== undefined
            ? dockingAccess(ship.policy).rule === action.docking
          : action.key || action.changes
            ? (action.changes || [action]).every((change) =>
                ship.grid?.modules.contents.some(
                  (m) =>
                    m.key === change.key &&
                    m.value.desired_online === change.on,
                ),
              )
            : ship.manifest?.id === manifestId &&
              ship.manifest.members.includes(action.who) === action.add
        const update = action.move
          ? 'Cargo transfer'
          : action.shop
            ? action.shop.selling.length ? 'Shop' : 'Closed shop'
          : action.docking !== undefined
            ? action.docking ? 'Docking open to everyone' : 'Docking back to its default'
          : action.key || action.changes
            ? 'Power request'
            : action.add
              ? 'Character added'
              : 'Character removed'
        message =
          (matches
            ? update + ' verified on Sui'
            : 'Transaction settled. Current state differs from the request.') +
          ' · ' +
          digest
      } catch (error) {
        message =
          'Check transaction ' +
          digest +
          ' · ' +
          error.message +
          ' Refresh to verify.'
      }
    })
  }
  onMount(() => {
    const cleanups = []
    if (!native) {
      const registry = getWallets()
      cleanups.push(
        registry.on('register', detectVault),
        registry.on('unregister', detectVault),
      )
      detectVault()
    }
    const [requested, page, power, extra] = location.hash.slice(1).split(':')
    if (/^[0-8]$/.test(page)) tab = Number(page)
    if (!signedOut && /^0x[0-9a-f]{64}$/.test(requested)) {
      boot = false
      const validPower = page === '1' && !extra &&
        /^\d{1,20}=[01](,\d{1,20}=[01])*$/.test(power || '')
      selectShip(requested, tab, validPower ? power : '')
    } else {
      if (ship) calculate().catch((error) => (message = error.message))
    }
    const introTimer = setTimeout(finishBoot, 5600)
    cleanups.push(() => {
      clearTimeout(introTimer)
      generation++
    })
    const timer = setInterval(() => {
      if (!busy) calculate().catch((e) => (message = String(e)))
    }, 60000)
    return () => {
      clearInterval(timer)
      for (const off of cleanups) off()
    }
  })
</script>

{#snippet icon(id)}
  {#if moduleArt[id] || art.has(String(id))}<img
      alt=""
      referrerpolicy="no-referrer"
      src={moduleArt[id]
        ? 'https://gamingwithdaopa.ellatha.com/media/evefrontier/icons/g' +
          moduleArt[id] +
          '.png?v=1.0.87'
        : 'https://public.trinary.exchange/v1/items/icons/' + id + '.png'}
      onerror={(e) => (e.currentTarget.hidden = true)}
    />{/if}
{/snippet}
<svelte:window
  onkeydown={(e) => {
    if (boot && ['Escape', 'Enter', ' '].includes(e.key)) {
      e.preventDefault()
      finishBoot()
    }
  }}
/>
{#if boot}
  <div class="boot">
    <svg
      width="164"
      height="150"
      viewBox="0 0 35 32"
      fill="none"
      stroke="currentColor"
      stroke-width="2"
      aria-hidden="true"
    >
      <path id="boot-mark" d="M2 3v15l15 11 15-11V3M9 2v12l8 6 8-6V2M17 0v12" />
    </svg>
    <h1>STRAYLIGHT</h1>
    <small>TA · Tessier-Ashpool Heavy Industries</small>
    <div class="scanline"></div>
    <small>Fleet console ready</small>
    <button onclick={finishBoot}>Skip · Esc</button>
  </div>
{/if}
<main inert={boot}>
  <header>
    <Emblem />
    <div>
      <b>STRAYLIGHT</b><small>TA · Tessier-Ashpool Heavy Industries</small>
    </div>
    <div class="tribe">TORC<small>The Outer Rim Coalition</small></div>
    <div class="header-actions">
      {#if native}
        <button disabled={busy} onclick={() => run(() => invoke('open_continuity'))}>
          Continuity ↗
        </button>
      {/if}
      {#if !starting}
        <details class="account-menu" bind:open={accountMenu}>
          <summary>Account{session ? ' · ' + short(session.account.address) : ''}</summary>
          <div>
            <button disabled={busy} onclick={() => { accountMenu = false; chooseAccount() }}>Change account</button>
            {#if native || !session}
              <button disabled={busy} onclick={() => { accountMenu = false; connect() }}>
                {native ? 'Open in Brave ↗' : 'Connect EVE Vault'}
              </button>
            {/if}
            {#if native || session}
              <button disabled={busy} onclick={() => { accountMenu = false; logOut() }}>Log out</button>
            {/if}
          </div>
        </details>
      {/if}
    </div>
    {#if !native}
      <small class="wallet-status">{session ? 'Connected · Sui testnet' : vaultStatus}</small>
    {/if}
  </header>
  {#if !starting}
    <nav class="console-tabs" aria-label="Console sections">
      <button class={{ active: fleetScreen && !freight }} aria-current={fleetScreen && !freight ? 'page' : undefined}
        disabled={busy} onclick={showFleet}>Fleet</button>
      {#if ship}
        {#if structures.length > 1}
          <select aria-label="Structure" disabled={busy} value={ship.id}
            onchange={(event) => {
              const id = event.currentTarget.value
              // The choice shows only once the structure has loaded.
              event.currentTarget.value = ship.id
              freight = false
              selectShip(id, fleetScreen ? 6 : tab)
            }}>
            {#each structures as [id, name] (id)}<option value={id}>{name}</option>{/each}
          </select>
        {/if}
        {#each [6, 0, 1, 2, 8, 4, 7, 5] as i (i)}
          <button class={{ active: showing === i }} aria-current={showing === i ? 'page' : undefined}
            onclick={() => { tab = i; fleetScreen = freight = false }}>{tabs[i]}</button>
        {/each}
      {/if}
      <button class={{ active: freight }} aria-current={freight ? 'page' : undefined}
        onclick={() => { freight = true }}>Freight</button>
    </nav>
  {/if}
  {#if freight && !starting}<Freight />{:else}{@render console()}{/if}
</main>

{#snippet console()}
  {#if fleetScreen && choosingAccount}
    <section class="account-start" aria-labelledby="account-heading">
      <h1 id="account-heading" tabindex="-1" bind:this={accountHeading}>Choose an account</h1>
      <div class="start-tabs" role="group" aria-label="How to start">
        <button aria-pressed={!lookingUp} onclick={() => { lookingUp = false }}>My fleet</button>
        <button aria-pressed={lookingUp} onclick={() => { lookingUp = true }}>One structure</button>
      </div>
      {#if lookingUp}
        {#if native && saved}
          <button class="wide primary" disabled={busy} onclick={openSavedStructure}>
            {saved.title}<small>Open the saved copy</small>
          </button>
        {/if}
        {@render lookup()}
      {:else}
        {#if savedWallet && !editingWallet}
          <button class="wide primary" disabled={busy} title={savedWallet}
            onclick={() => {
              const account = vaultAccounts.find((a) => suiId(a.address) === savedWallet)
              useWallet(savedWallet, account && vaultWallet ? { wallet: vaultWallet, account } : null, true)
            }}
          >Continue<small>{short(savedWallet)}</small></button>
        {/if}
        {#if vaultWallet && vaultAccounts.length}
          <label for="vault-account">EVE Vault account</label>
          <select id="vault-account" class="wide" value="" disabled={busy}
            onchange={(event) => {
              const account = vaultAccounts.find((a) => a.address === event.currentTarget.value)
              if (account) useWallet(account.address, { wallet: vaultWallet, account }, true)
            }}
          >
            <option value="" disabled>Select an account</option>
            {#each vaultAccounts as account (account.address)}
              <option value={account.address}>{account.label ? account.label + ' · ' : ''}{short(account.address)}</option>
            {/each}
          </select>
        {/if}
        <button class={['wide', { primary: !savedWallet && !native }]} disabled={busy} onclick={connect}>
          {native ? 'Open EVE Vault in Brave ↗' : 'Connect EVE Vault'}
        </button>
        {#if !savedWallet || editingWallet}
          <form class="account-form" onsubmit={(e) => { e.preventDefault(); useWallet(walletAddress, null, true) }}>
            <div>
              <label for="fleet-address">Public wallet address</label>
              <input id="fleet-address" bind:value={walletAddress} placeholder="0x…" required spellcheck="false" />
            </div>
            <button disabled={busy}>Load</button>
            {#if savedWallet}<button type="button" disabled={busy}
              onclick={() => { editingWallet = false; accountError = '' }}>Cancel</button>{/if}
          </form>
        {:else}
          <button class="quiet" disabled={busy} onclick={() => { walletAddress = ''; editingWallet = true }}>Use another address</button>
        {/if}
      {/if}
      {#if accountError}<p role="alert">{accountError}</p>{/if}
    </section>
  {/if}
  {#if fleetScreen && !choosingAccount}
    <details>
      <summary>Structure lookup</summary>
      {@render lookup()}
    </details>
  {/if}
  {#if !engineeringStatus && (busy || (message && (fleetScreen || !(tab === 0 && ship?.stores.length))))}<p
      role="status"
    >
      {message || 'Waiting for response…'}
    </p>{/if}
  {#if fleetScreen && !choosingAccount}
    <Fleet
      {profiles}
      {customize}
      {fleet}
      {fleetWallet}
      {fleetSeen}
      {fleetSaved}
      {scanning}
      {scanned}
      {scanError}
      {busy}
      {selectShip}
      {pubArt}
      {pubId}
      {volume}
      {short}
      {native}
      {skipIntro}
      last={native ? preference('last-ship', saved?.id) : ship?.id}
      rescan={() => scan(fleetWallet)}
      toggle={() => {
        skipIntro = !skipIntro
        remember('skip-intro', skipIntro ? '1' : '0')
      }}
    />
  {:else if !fleetScreen && ship}
    <div class="heading">
      {#if profiles[ship.id]?.art || ship.id === pubId}<img
          class="pub"
          src={profiles[ship.id]?.art || pubArt}
          alt=""
        />{/if}
      <div>
        <small class={ship.snapshot ? '' : 'live'}>
          {ship.snapshot ? 'SAVED COPY' : 'SUI TESTNET'} · {new Date(
            ship.seen,
          ).toLocaleString()}
        </small>
        <h1>{profiles[ship.id]?.name || ship.title}</h1>
        {#if profiles[ship.id]?.name}<small>{ship.title}</small>{/if}
        <code>{ship.id}</code>
      </div>
      <div class="row">
        {#if ship.id === pubId}
          {#if native}
            <button disabled={busy} onclick={() => run(() => invoke('open_visitor'))}>
              Open visitor dApp ↗
            </button>
          {:else}
            <a class="visitor-link" href="./visitor/" target="_blank" rel="noopener noreferrer">
              Open visitor dApp ↗
            </a>
          {/if}
        {/if}
        <button disabled={busy} onclick={() => run(() => open(ship.id))}>
          Refresh
        </button>
      </div>
    </div>
    {#each ship.warnings || [] as warning}<p>{warning}</p>{/each}
    {#if tab === 6}
    <div class="metrics">
      <article>
        <small>STORAGE</small><strong>
          {capacity ? fmt((used * 100) / capacity, 1) + '%' : '—'}
        </strong><small>{volume(used)} / {volume(capacity)} m³</small>
      </article>
      <article>
        <small>GRID AT SETTLEMENT</small><strong>
          {grid ? (grid.on_at_last_settled ? 'On' : 'Off') : '—'}
        </strong><small>{fmt(fuel.draw || 0, 4)} MW granted</small>
      </article>
      <article>
        <small>ONLINE BAY FUEL</small><strong>
          {fuel.fuel != null ? mass(fuel.remaining ?? fuel.fuel) : '—'}
        </strong><small>
          {fuel.rate ? fmt(fuel.rate * 3600) + ' kg/h' : 'At settlement'}
        </small>
      </article>
      <article>
        <small>EST. REMAINING</small><strong>
          {fuel.seconds != null ? fmt(fuel.seconds / 3600, 1) + ' h' : '—'}
        </strong><small>
          {fuel.seconds != null
            ? Math.floor(fuel.seconds / 86400) + ' days · steady load'
            : 'No supported estimate'}
        </small>
      </article>
    </div>
    {/if}
    {#if tab === 6 || tab === 7}
      {#key ship}<Bridge
          {ship}
          {fuel}
          {volume}
          {label}
          overview={tab === 6}
          navigate={(i, bay = 0) => {
            initialBay = bay
            tab = i
          }}
        />{/key}
    {:else if tab === 0}
      {#if depots.length > 1}{@render hint()}{/if}
      {#key ship}<Cargo
          {initialBay}
          {ship}
          {icon}
          {review}
          {canEdit}
          {busy}
          {volume}
          {stack}
          {message}
        />{/key}
    {:else if tab === 1 || tab === 3}
      {#key ship}
        <details class="inventory" open={tab === 3 || !grid}>
          <summary>Installed components · grouped by section</summary>
          <Equipment {ship} {icon} {label} />
        </details>
      {/key}
      {#if grid}
        {#key ship}<Engineering
            {ship}
            {fuel}
            {review}
            {canReviewPower}
            {native}
            {draft}
            setDraft={(next) => updatePowerDraft(ship, next)}
            {icon}
            {label}
            {hint}
            {message}
          />{/key}
      {:else}<p>No power grid found.</p>{/if}
    {:else if tab === 2}
      {#if depots.length}
        <section>
          <h2>Docking Exchange Storage</h2>
          {#each depots as depot}
            <div class="row">
              <div>
                DES {depot.key}<small>
                  {volume(depot.used)} / {volume(depot.capacity)} m³
                </small>
              </div>
              <span>{roster?.name || 'No roster loaded'}</span>
            </div>
          {/each}
          {#if roster}
            <p>
              {depots.length > 1
                ? 'These modules share the structure’s roster.'
                : 'Structure roster applies.'}
              {ship.policy?.open ? ' Public access is enabled.' : ''}
              {ship.policy?.rules?.contents?.length
                ? ' Additional rules apply. See Policy & actions.'
                : ''}
            </p>
          {/if}
          {#if message}<p role="status">{message}</p>{/if}
        </section>
      {/if}
      {#if ship.policy}
        <section>
          <h2>Docking</h2>
          <div class="row">
            <div>
              {{ everyone: 'Open to everyone', list: 'Only ' + (roster?.name || 'the main list'), owner: 'Only the owner', custom: 'Custom rule' }[docking.who]}
              <small>Opening it does not share storage or controls.</small>
            </div>
            {#if docking.rule || docking.who === 'list' || docking.who === 'owner'}
              <button disabled={native ? busy : !canEdit} onclick={() => review({ docking: !docking.rule })}>
                {docking.rule ? 'Close' : 'Open to everyone'}{native ? ' ↗' : ''}
              </button>
            {/if}
          </div>
          {#if !depots.length && message}<p role="status">{message}</p>{/if}
        </section>
      {/if}
      <section>
        <h2>
          {roster?.name || 'No main manifest'}
          {roster ? '· ' + roster.members.length : ''}
        </h2>
        {#if roster}<code>{roster.id}</code>
          <p>People here can dock, move cargo and switch modules. Changes affect every linked structure.</p>
          {@render hint()}
          <form
            onsubmit={(e) => {
              e.preventDefault()
              try {
                review({ who: entityId(friend.trim()), add: true })
              } catch (err) {
                message = String(err)
              }
            }}
          >
            <input
              aria-label="Character ID"
              placeholder="Character entity or in-game ID"
              bind:value={friend}
              required
            /><button disabled={!canEdit}>Review addition</button>
          </form>
          {#each roster.members as who}<div class="row">
              <div>{ship.names?.[who] || 'Character'}<small>{who}</small></div>
              <button
                disabled={!canEdit}
                onclick={() => review({ who, add: false })}
              >
                Remove
              </button>
            </div>{/each}{/if}
        <details>
          <summary>Policy & actions</summary>
          <pre>{JSON.stringify([ship.policy, ship.actions], null, 2)}</pre>
        </details>
      </section>
    {:else if tab === 8}
      {#if depots.length}
        {#key ship}<ShopSettings {ship} {depots} {docking} {review} {canEdit} {native} {busy} {message} />{/key}
      {:else}<p>A shop needs Docking Exchange Storage on the structure.</p>{/if}
      {@render hint()}
    {:else if tab === 4}
      {#if ship.sections?.length}
        {#key ship.id}<Layout
            {ship}
            {canEdit}
            {icon}
            {hint}
            {label}
            {review}
          />{/key}
      {:else}<p>No section data available. Refresh to try again.</p>{/if}
    {:else if tab === 5}
      {#if metadata}
        {#key ship}<Settings
            {ship}
            {metadata}
            {canEdit}
            {review}
            {session}
            {native}
            {connect}
            {busy}
            {saveStatus}
          />{/key}
      {:else}<p>No metadata component on this object.</p>{/if}
    {/if}
  {/if}
  <footer>
    Stillness · {native ? 'Desktop / Rust' : 'Browser / EVE Vault'} · Public reads
    via Sui · Item artwork via Trinary Exchange and DaOpa
  </footer>
{/snippet}
{#snippet lookup()}
    <form
      onsubmit={(e) => {
        e.preventDefault()
        selectShip(target)
      }}
    >
      <input
        aria-label="Structure ID"
        bind:value={target}
        placeholder="In-game ID or Sui object ID"
        required
      />
      <button class="primary" disabled={busy}>Load</button>
    </form>
{/snippet}
{#snippet hint()}
  {#if !canEdit && !busy}<p>
      {native
        ? 'Open in Brave to authorize changes with EVE Vault.'
        : ship.snapshot || ship.submitted
          ? 'Refresh before editing.'
          : 'Connect your owner account in EVE Vault.'}
    </p>{/if}
{/snippet}
<dialog bind:this={dialog}>
  {#if pending}
    {#if pending.move}
      <h2>
        Move {move.moves.length}
        {move.moves.length === 1 ? 'stack' : 'stacks'}?
      </h2>
      {#each move.moves as entry}
        <p>
          {entry.input}{Number(entry.item.decimals) === 9 ? ' kg' : ' ×'}
          {types[entry.item.type_id] || entry.item.type_id} · Variant {entry
            .item.variant_id}
        </p>
      {/each}
      <p>DES {move.from} → DES {move.to}</p>
      <p>
        Destination after transfer · {volume(move.used)} / {volume(
          depots.find((d) => d.key === move.to).capacity,
        )} m³
      </p>
      <p>
        This transaction creates and removes temporary owner-only actions on {ship.title}.
      </p>
    {:else if pending.shop}
      <h2>{pending.shop.selling.length ? 'Open the shop with these offers?' : 'Close the shop?'}</h2>
      <p>{ship.title} · DES {pending.shop.bay}</p>
      {#each pending.shop.selling as offer}
        <div class="row">
          <span style="margin: 0">{offer.name}<small>{offer.stock} for sale</small></span>
          <b>{eve(offer.price)} EVE {offer.base === 1n ? 'each' : 'per kg'}</b>
        </div>
      {:else}<p>Visitors can no longer buy. The goods stay in the DES.</p>{/each}
      {#if pending.shop.selling.length}<p>Any docked pilot can buy all of it. EVE goes to the wallet that signs.</p>{/if}
    {:else if pending.docking !== undefined}
      <h2>{pending.docking ? 'Open docking to everyone?' : 'Close docking to the public?'}</h2>
      <p>{ship.title}</p>
      <p>
        {pending.docking
          ? 'Any pilot can dock. Individual pilots cannot be blocked. Storage and controls are not shared, and you can close it again.'
          : roster
            ? 'Only the owner and ' + roster.name + ' can dock after this.'
            : 'Only the owner can dock after this.'}
      </p>
    {:else if pending.edit}
      <h2>Publish structure metadata?</h2>
      <code>{ship.id}</code>
      {#each ['name', 'description', 'url'] as field}
        {#if pending.before[field] !== pending.edit[field]}
          <p>{field}</p>
          <pre>{pending.before[field] || 'Empty'} → {pending.edit[field] ||
              'Empty'}</pre>
        {/if}
      {/each}
      <p>These changes are public and remain in transaction history.</p>
    {:else if pending.changes}
      <h2>Request power changes · {ship.title}</h2>
      <p>
        {pending.projected} planned · {pending.hours == null
          ? 'Endurance unknown'
          : Math.floor(pending.hours) + ' h estimated'}
      </p>
      {#each pending.changes as change}<div class="row">
          {change.title} · {change.key}<b>{change.on ? 'On' : 'Off'}</b>
        </div>{/each}
      <p>
        Changing demand can interrupt services. Check all requests before
        signing.
      </p>
    {:else}<h2>
        {pending.key
          ? (pending.on ? 'Turn on ' : 'Turn off ') + pending.title
          : pending.add
            ? 'Add character'
            : 'Remove character'}?
      </h2>
      <code>{pending.key || pending.who}</code>
      <p>
        {pending.key
          ? 'Changing demand can trip the grid or interrupt services.'
          : 'This affects all structures using ' + roster.name + '.'}
      </p>
      {#if pending.who && depots.length}
        <p>Linked storage on {ship.title}</p>
        {#each depots as depot}<div>DES {depot.key}</div>{/each}
      {/if}
      <small>{pending.key ? ship.id : roster.id}</small>
    {/if}
    <p>Verify the Sui testnet transaction and gas in EVE Vault.</p>
    <button onclick={() => dialog.close()}>Cancel</button>
    <button class="primary" onclick={execute}>Continue to wallet</button>{/if}
</dialog>
