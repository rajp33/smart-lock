<!-- Stands in for the hands and eyes at the door. Only in the demo. -->
<script lang="ts">
  import { demo } from "$lib/lock/simulated.svelte";

  let shown = $state(true);
  let held = $state(false);

  function hold() {
    demo.holdButton();
    held = true;
    setTimeout(() => (held = false), 60_000);
  }
</script>

<aside aria-label="Demo lock">
  <button class="title" onclick={() => (shown = !shown)} aria-expanded={shown}>
    Demo, with a pretend lock
  </button>
  {#if shown}
    <div class="buttons">
      <button class="button small" onclick={hold}>Hold the lock's button</button>
      <button class="button small" onclick={() => navigator.clipboard.writeText(demo.code)}>
        Copy the setup code
      </button>
      <button class="button small" onclick={() => demo.turnByHand()}>Turn by hand</button>
      <button
        class="button small"
        aria-pressed={demo.stuck}
        onclick={() => demo.setStuck(!demo.stuck)}
      >
        {demo.stuck ? "Free the bolt" : "Jam the bolt"}
      </button>
      <button
        class="button small"
        aria-pressed={!demo.inReach}
        onclick={() => demo.setInReach(!demo.inReach)}
      >
        {demo.inReach ? "Walk away" : "Walk back"}
      </button>
    </div>
    {#if held}<p role="status">The light pulses blue for a minute.</p>{/if}
    <output hidden data-testid="setup-code">{demo.code}</output>
  {/if}
</aside>

<style>
  aside {
    padding: 14px clamp(20px, 4.5vw, 64px) 18px;
    border-top: 1px dashed rgb(255 255 255 / 0.25);
    background: #000000;
    font-size: 15px;
    color: var(--muted);
  }

  .title {
    min-height: 36px;
    padding: 0;
    background: none;
    font-size: 15px;
    font-weight: 600;
    letter-spacing: 0;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 8px;
    color: var(--ink);
  }

  p {
    margin-top: 10px;
  }

  @media (max-width: 720px) {
    aside {
      padding-bottom: 110px;
    }
  }
</style>
