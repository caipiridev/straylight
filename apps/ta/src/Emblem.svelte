<script>
  let { width = 37 } = $props()
</script>

<div class="ta-emblem">
  <svg {width} viewBox="0 0 35 32" fill="none" stroke="currentColor" stroke-width="3" aria-hidden="true">
    <path id="ta-mark" d="M2 3v15l15 11 15-11V3M9 2v12l8 6 8-6V2M17 0v12" />
    <use class="ta-echo" href="#ta-mark" stroke-width="2" />
  </svg>
</div>
