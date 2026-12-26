<script>
  import { invoke } from '@tauri-apps/api/core'
  import { onDestroy } from 'svelte'

  let { inFlight } = $props()
  let maneuver = $state('Normal acceleration')
  let recording = $state(false)
  let pending = $state(false)
  let error = $state('')
  let samples = $state.raw([])
  let timer
  let startTime
  let runName
  let runId = 0

  const first = $derived(samples[0])
  const latest = $derived(samples.at(-1))
  const seconds = $derived(latest ? (latest.sample_ms - first.sample_ms) / 1000 : 0)
  const speedChange = $derived(Number.isFinite(first?.speed) && Number.isFinite(latest?.speed)
    ? latest.speed - first.speed : null)
  const exportText = $derived(samples.length ? JSON.stringify({
    maneuver: runName, started_at: startTime, samples,
  }, null, 2) : '')

  function stop() {
    runId++
    recording = false
    clearTimeout(timer)
  }

  async function sample(id) {
    pending = true
    const requested = performance.now()
    try {
      const reading = await invoke('continuity_calibration_sample')
      if (id !== runId) return
      samples = [...samples, reading]
      timer = setTimeout(() => sample(id), Math.max(0, 500 - (performance.now() - requested)))
    } catch (reason) {
      if (id !== runId) return
      error = String(reason)
      stop()
    } finally {
      pending = false
    }
  }

  function start() {
    if (!inFlight || pending || recording) return
    runName = maneuver
    startTime = new Date().toISOString()
    error = ''
    samples = []
    recording = true
    void sample(++runId)
  }

  onDestroy(stop)
</script>

<details>
  <summary>Flight calibration</summary>
  <p>Record telemetry while you fly a maneuver in open space.</p>
  <div class="controls">
    <label>Maneuver
      <select bind:value={maneuver} disabled={recording}>
        <option>Normal acceleration</option>
        <option>Normal stop</option>
        <option>Leap pulse</option>
        <option>Flip and brake</option>
      </select>
    </label>
    {#if recording}
      <button onclick={stop}>Stop recording</button>
    {:else}
      <button onclick={start} disabled={!inFlight || pending}>{samples.length ? 'Record again' : 'Start recording'}</button>
    {/if}
  </div>
  {#if !inFlight && !recording}<p>Undock to record a run.</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if samples.length}
    <p>{samples.length} samples · {seconds.toFixed(1)} s{speedChange === null ? '' : ' · speed change ' + speedChange.toFixed(1) + ' m/s'}</p>
    {#if !recording}
      <label>Recorded telemetry (JSON)
        <textarea readonly value={exportText} rows="4" onfocus={(event) => event.currentTarget.select()}></textarea>
      </label>
    {/if}
  {/if}
</details>

<style>
  details { margin-top: 12px; color: var(--muted); font-size: 13px; }
  summary { cursor: pointer; color: var(--amber); }
  p { margin: 6px 0; }
  .controls { display: flex; flex-wrap: wrap; gap: 8px; align-items: end; }
  label { display: block; font-size: 12px; }
  select, textarea { display: block; margin-top: 4px; padding: 6px; }
  textarea { width: 100%; margin-bottom: 4px; resize: vertical; font: 11px ui-monospace, monospace; }
  button { padding: 6px 10px; min-height: 36px; font-size: 13px; }
  [role='alert'] { color: #ffb4a1; }
</style>
