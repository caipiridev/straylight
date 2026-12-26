<script>
  import { invoke } from '@tauri-apps/api/core'
  import { onMount } from 'svelte'

  let { site, homeReady, available, stopping, phase, ontakeover, running = $bindable(false), report = $bindable(null) } = $props()
  const exercises = [
    ['practice', 'Practice leg', 'Flies one 2 km leg from here on normal thrust, then stops. No cast.'],
    ['approach', 'Approach', 'Casts to the site, flies up to 20 km toward its structure with one Leap if there is room, then casts Home.'],
    ['circuit', 'Circuit', 'Leaps once around the structures near the ship, at least 10 km from each. No cast.'],
    ['mine', 'Mine', 'Casts to the site, flies to the nearest asteroid, mines, scoops and refines for 5 minutes, then casts Home.'],
    ['loop', 'Full loop', 'Flies the approach, then up to four 5 km legs beside the structure, then casts Home.'],
  ]
  let exercise = $state('practice')
  let issue = $state('')
  let starting = $state(false)
  const away = $derived(['approach', 'loop', 'mine'].includes(exercise))

  async function refresh() {
    try {
      report = await invoke('continuity_training_status')
      running = report.running
    } catch (error) { issue = String(error) }
  }

  async function start() {
    starting = true
    issue = ''
    try {
      await invoke('continuity_start_training', { exercise, targetId: away ? site.id : null })
    } catch (error) { issue = String(error) }
    await refresh()
    starting = false
  }

  onMount(() => {
    void refresh()
    const timer = setInterval(refresh, 1000)
    return () => clearInterval(timer)
  })
</script>

<section class={{ running }} aria-labelledby="training-heading">
  <h2 id="training-heading">Training</h2>
  {#if running}
    <p class="phase" role="status">{phase || 'Working…'}</p>
    <button class="stop" onclick={ontakeover} disabled={stopping}>Take over</button>
    <p class="hint">Steering, throttle or your own cast in-game also ends the run.</p>
  {:else}
    <div class="choices" role="group" aria-label="Exercise">
      {#each exercises as [value, name] (value)}
        <button aria-pressed={exercise === value} onclick={() => { exercise = value }}>{name}</button>
      {/each}
    </div>
    <p class="hint">{exercises.find(([value]) => value === exercise)[2]}</p>
    {#if away}
      <p class="hint">{!homeReady
        ? 'Start at Home.'
        : site ? 'Site · ' + (site.name || site.id) : 'Choose the site under In-system cast.'}</p>
    {/if}
    <button class="primary" onclick={start}
      disabled={starting || !available || (away && (!site || !homeReady))}>Start training</button>
  {/if}
  {#if issue}<p role="alert">{issue}</p>{/if}
  {#if report?.outcome}<p class="outcome" role="status">{report.outcome}</p>{/if}
  {#if report?.notes.length}
    <ol aria-label="Run notes">
      {#each report.notes as note, index (index)}<li>{note}</li>{/each}
    </ol>
  {/if}
  {#if report?.log && !running}<p class="hint">Log · {report.log}</p>{/if}
</section>

<style>
  section { padding: 11px; margin-block: 10px; }
  /* Keep Take over in reach wherever the overlay is scrolled. */
  .running { position: sticky; top: 0; bottom: 0; z-index: 2; border-color: var(--amber); }
  .running ol { max-height: 70px; }
  h2 { font-size: 16px; margin: 0; }
  p { margin: 6px 0; font-size: 13px; overflow-wrap: anywhere; }
  button { font-size: 13px; padding: 6px 10px; min-height: 36px; }
  .choices { display: flex; flex-wrap: wrap; gap: 5px; margin-top: 8px; }
  .choices button[aria-pressed='true'] { border-color: var(--amber); color: var(--amber); }
  .phase { color: var(--amber); }
  .stop { border-color: #b77363; color: #ffb4a1; }
  .hint { color: var(--muted); }
  ol { margin: 6px 0; padding-left: 20px; max-height: 130px; overflow: auto; font-size: 12px; }
  [role='alert'] { color: #ffb4a1; }
</style>
