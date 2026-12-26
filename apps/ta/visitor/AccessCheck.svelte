<script>
  import { onMount } from 'svelte'
  import { getWallets } from '@wallet-standard/app'
  import { checkDockingList } from '../src/chain.mjs'

  let { structure } = $props()
  const registry = getWallets()
  const filePreview = location.protocol === 'file:'
  let vault = $state.raw(null)
  let session = $state.raw(null)
  let accounts = $state.raw([])
  let selected = $state('')
  let connecting = $state(false)
  let checking = $state(false)
  let result = $state.raw(null)
  let error = $state('')
  let lookup = 0
  let stopChanges

  function detect() {
    const wallets = registry.get()
    vault = wallets.find((wallet) =>
      /eve.?vault/i.test(wallet.name) && wallet.features['standard:connect'],
    )
    if (session && !wallets.includes(session)) clearSession()
  }

  function clearSession() {
    stopChanges?.()
    stopChanges = undefined
    lookup++
    session = null
    accounts = []
    selected = ''
    result = null
    error = ''
    checking = false
  }

  async function check() {
    const token = ++lookup
    result = null
    error = ''
    checking = Boolean(selected)
    if (!selected) return
    try {
      const reading = await checkDockingList(structure, selected)
      if (token === lookup) result = reading
    } catch (err) {
      if (token === lookup) error = 'Could not verify the access list. Try Check again.'
      console.error('Stillness access read failed', err)
    } finally {
      if (token === lookup) checking = false
    }
  }

  function setAccounts(next) {
    accounts = next.filter((account) => account.chains.includes('sui:testnet'))
    selected = accounts.some((account) => account.address === selected)
      ? selected
      : accounts[0]?.address || ''
    if (selected) return check()
    lookup++
    checking = false
    result = null
    error = 'Choose a Stillness account on Sui testnet in EVE Vault.'
  }

  async function connect() {
    if (!vault || connecting) return
    const wallet = vault
    connecting = true
    error = ''
    try {
      const response = await wallet.features['standard:connect'].connect()
      if (!registry.get().includes(wallet)) throw Error('EVE Vault disconnected.')
      session = wallet
      stopChanges = wallet.features['standard:events']?.on('change', (event) => {
        if (event.accounts) void setAccounts(event.accounts)
      })
      void setAccounts(response.accounts)
    } catch (err) {
      error = 'EVE Vault connection did not complete. Open the extension and try again.'
      console.error('EVE Vault connect failed', err)
    } finally {
      connecting = false
    }
  }

  async function disconnect() {
    const wallet = session
    clearSession()
    try {
      await wallet?.features['standard:disconnect']?.disconnect()
    } catch (err) {
      console.error('EVE Vault disconnect failed', err)
    }
  }

  onMount(() => {
    detect()
    const offRegister = registry.on('register', detect)
    const offUnregister = registry.on('unregister', detect)
    return () => {
      offRegister()
      offUnregister()
      stopChanges?.()
      lookup++
    }
  })
</script>

<div>
  <div class="eyebrow">VISITOR ACCESS</div>
  <strong>Check your character</strong>
  {#if session}
    <div class="access-controls">
      {#if accounts.length > 1}
        <label>
          <span class="sr-only">Stillness wallet account</span>
          <select aria-label="Stillness wallet account" bind:value={selected} onchange={() => void check()}>
            {#each accounts as account (account.address)}
              <option value={account.address}>{account.label || account.address.slice(0, 10) + '…' + account.address.slice(-6)}</option>
            {/each}
          </select>
        </label>
      {/if}
      <button onclick={check} disabled={checking || !selected}>Check again</button>
      <button onclick={disconnect}>Disconnect</button>
    </div>
    {#if checking}
      <p role="status">Checking Stillness characters and the pub’s list…</p>
    {:else if result}
      <div role="status">
        {#if !result.hasManifest}
          <p>The pub currently has no character list attached.</p>
        {:else if result.characters.length}
          <ul class="characters">
            {#each result.characters as character (character.id)}
              <li><span>{character.name} <small>#{character.gameId}</small></span><b class={{ listed: character.listed }}>{character.listed ? 'On the list' : 'Not on the list'}</b></li>
            {/each}
          </ul>
          <p>List membership alone doesn’t confirm docking or transfer eligibility.</p>
        {:else}
          <p>No Stillness characters were found under this account.</p>
        {/if}
      </div>
    {/if}
  {:else}
    <p>Connect EVE Vault to check the pub’s list. Inventory browsing is open to everyone.</p>
    {#if vault}
      <div class="access-controls"><button onclick={connect} disabled={connecting}>{connecting ? 'Connecting…' : 'Connect EVE Vault'}</button></div>
    {:else if filePreview}
      <p class="wallet-help">Open the localhost version in Brave to use the extension.</p>
    {:else}
      <p class="wallet-help">EVE Vault hasn’t been detected. Enable it for this site and reload.</p>
    {/if}
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</div>
