<script>
  const menu = [
    { name: 'Rusty Lager', note: 'A crisp house lager for a long shift.' },
    { name: 'Reactor Stout', note: 'Dark, roasted and served cellar-cold.' },
    { name: 'Dockside Ginger Beer', note: 'A sharp, alcohol-free pour.' },
  ]
  let last = $state('')
  let total = $state(0)

  function order(name) {
    last = name
    total++
  }
</script>

<section id="bar" aria-labelledby="bar-heading" class="bar">
  <h2 id="bar-heading">At the bar</h2>
  <p>On the house. These are virtual orders for this visit.</p>
  <div class="menu">
    {#each menu as drink (drink.name)}
      <article>
        <h3>{drink.name}</h3>
        <p>{drink.note}</p>
        <button onclick={() => order(drink.name)} aria-label={'Order ' + drink.name}>Order · Free</button>
      </article>
    {/each}
  </div>
  {#if total}
    <p class="bar-receipt" role="status">{last} served · {total} {total === 1 ? 'drink' : 'drinks'} this visit</p>
  {/if}
</section>
