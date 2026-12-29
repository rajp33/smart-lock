<!-- The lock, turned to a point between locked (0) and unlocked (1). -->
<script lang="ts">
  interface Props {
    turn: number;
    dim?: boolean;
  }
  let { turn, dim = false }: Props = $props();

  const LAST = 15;
  const frames = Array.from(
    { length: LAST + 1 },
    (_, index) => `/lock/k${String(index).padStart(2, "0")}.webp`,
  );
  const shown = $derived(Math.round(turn * LAST));
</script>

<div class="view" class:dim role="img" aria-label="The lock on the door, with its bolt">
  <span class="light blue" style:opacity={dim ? 0 : 1 - turn}></span>
  <span class="light white" style:opacity={dim ? 0 : turn}></span>
  {#each frames as frame, index (frame)}
    <img src={frame} alt="" style:opacity={index === shown ? 1 : 0} />
  {/each}
</div>

<style>
  .view {
    position: relative;
    aspect-ratio: 1;
  }

  .light {
    position: absolute;
    inset: -12%;
  }

  .blue {
    background: radial-gradient(closest-side, rgb(38 98 255 / 0.42), transparent);
  }

  .white {
    background: radial-gradient(closest-side, rgb(205 220 255 / 0.17), transparent);
  }

  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }

  .dim {
    filter: grayscale(1) opacity(0.5);
  }
</style>
