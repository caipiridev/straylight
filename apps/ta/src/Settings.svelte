<script>
  let {
    metadata,
    ship,
    canEdit,
    review,
    native,
    connect,
    session,
    busy,
    saveStatus,
  } = $props()
  function initial() {
    return metadata
  }
  let name = $state(initial().name),
    description = $state(initial().description),
    url = $state(initial().url)
  let changed = $derived(
    name !== metadata.name ||
      description !== metadata.description ||
      url !== metadata.url,
  )
  function reset() {
    name = metadata.name
    description = metadata.description
    url = metadata.url
  }
</script>

<section>
  <h2>Structure metadata</h2>
  <p>
    These fields are public on Sui. They apply to the entire structure. Section
    nicknames stay local.
  </p>
  <form
    class="editor"
    onsubmit={(e) => {
      e.preventDefault()
      if (canEdit && changed)
        review({ edit: { name, description, url }, before: metadata })
    }}
  >
    <label>
      Name<input bind:value={name} readonly={native || ship.snapshot} />
    </label>
    <label>
      Description<textarea
        rows="4"
        bind:value={description}
        readonly={native || ship.snapshot}></textarea>
    </label>
    <label>
      URL<input
        bind:value={url}
        readonly={native || ship.snapshot}
        placeholder="https://"
      />
    </label>
    <div>
      {#if native}<button
          type="button"
          class="primary"
          disabled={busy}
          onclick={connect}
        >
          Edit in Brave ↗
        </button>
      {:else if ship.snapshot || ship.submitted}<p>
          Refresh the structure before editing.
        </p>
      {:else if !ship.admin?.includes('edit_metadata')}<p>
          This structure does not expose edit_metadata.
        </p>
      {:else}
        <button type="button" onclick={reset} disabled={!changed || busy}>
          Reset
        </button>
        {#if session}<button class="primary" disabled={!canEdit || !changed}>
            Review public changes
          </button>
        {:else}<button
            type="button"
            class="primary"
            disabled={busy}
            onclick={connect}
          >
            Connect EVE Vault
          </button>{/if}
      {/if}
      {#if saveStatus}
        <p
          class={['save-status', { 'save-error': saveStatus.error }]}
          role={saveStatus.error ? 'alert' : 'status'}
        >
          {saveStatus.text}
        </p>
      {/if}
    </div>
  </form>
</section>

<style>
  .editor {
    display: grid;
    max-width: 740px;
    gap: 18px;
  }
  label {
    display: grid;
    gap: 6px;
    color: var(--muted);
  }
  .save-status {
    margin: 8px 0 0;
    overflow-wrap: anywhere;
  }
  .save-error {
    color: #ffaba7;
  }
  textarea {
    font: inherit;
    background: var(--well);
    color: white;
    border: 1px solid var(--control-border);
    border-radius: 7px;
    padding: 14px;
    resize: vertical;
  }
</style>
