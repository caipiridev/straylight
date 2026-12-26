<script>
  import { invoke } from '@tauri-apps/api/core'

  let { error, onretry } = $props()
  let setup = $state.raw(null)
  let action = $state('')
  let feedback = $state('')
  let checkId = 0

  const help = {
    missing: 'Open the launcher and install or update Stillness. Then launch the game.',
    offline: 'Start the game and log in. Allow external programs under Settings → Ghost Protocol.',
    login: 'Log in as the character under Connection details.',
    access: 'In the game, allow external programs under Settings → Ghost Protocol.',
    pair: 'Pair Straylight, then approve it in the game.',
    ready: 'Ghost Protocol is connected. Waiting for ship telemetry.',
    update: 'Update the Stillness client from the EVE Frontier launcher.',
  }

  async function check() {
    const id = ++checkId
    try {
      const reading = await invoke('ghost_protocol_setup')
      if (id === checkId) setup = reading
    } catch {
      if (id === checkId) setup = null
    }
  }

  $effect(() => {
    if (error) void check()
  })

  async function run(kind) {
    if (action) return
    action = kind
    feedback = ''
    try {
      if (kind === 'open') {
        await invoke('open_eve_frontier')
        feedback = 'Launcher opened. Start Stillness and log in.'
      } else {
        if (kind === 'pair') await invoke('pair_ghost_protocol')
        await onretry()
      }
      await check()
    } catch (reason) {
      feedback = String(reason)
    } finally {
      action = ''
    }
  }
</script>

<section aria-label="Connect Ghost Protocol">
  <div class="actions">
    {#if setup?.state === 'pair'}
      <button class="primary" disabled={!!action} onclick={() => run('pair')}>Pair Straylight</button>
    {:else if setup?.state !== 'ready'}
      <button class="primary" disabled={!!action} onclick={() => run('open')}>Open EVE Frontier ↗</button>
    {/if}
    <button disabled={!!action} onclick={() => run('retry')}>Check connection</button>
  </div>
  <p>{help[setup?.state] || 'Start the game and log in.'}</p>
  {#if action === 'pair'}
    <p role="status">Approve the pairing in EVE Frontier.</p>
  {:else if feedback}
    <p role="status">{feedback}</p>
  {/if}
  <details>
    <summary>Connection details</summary>
    {#if setup?.character}<p>Character · {setup.character}</p>{/if}
    <p>{setup?.detail || error}</p>
  </details>
</section>

<style>
  section { margin-block: 10px; padding: 11px; }
  p { margin: 6px 0; font-size: 13px; }
  button { min-height: 36px; padding: 6px 10px; font-size: 13px; }
  details { color: var(--muted); font-size: 12px; }
  summary { margin-top: 10px; }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; margin-bottom: 8px; }
</style>
