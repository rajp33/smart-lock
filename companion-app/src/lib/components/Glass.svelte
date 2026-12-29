<!-- A sheet of liquid glass behind its parent's content. Chrome and Edge bend
     what is behind it. Browsers that can't, blur it. -->
<script lang="ts">
  import { bend } from "$lib/glass";

  interface Props {
    radius: number;
    /** How wide the bent rim is. */
    band?: number;
    /** How strongly it bends. */
    scale?: number;
    blur?: number;
    fill?: string;
  }
  let {
    radius,
    band = 20,
    scale = 50,
    blur = 3,
    fill = "rgb(150 180 255 / 0.1)",
  }: Props = $props();

  const id = $props.id();
  let width = $state(0);
  let height = $state(0);
  const map = $derived(width && height ? bend(width, height, radius, band) : "");
  // Each color bends a little differently, which gives the rim its fringe.
  const colors = [
    { name: "red", matrix: "1 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 1 0", part: 1 },
    { name: "green", matrix: "0 0 0 0 0  0 1 0 0 0  0 0 0 0 0  0 0 0 1 0", part: 0.93 },
    { name: "blue", matrix: "0 0 0 0 0  0 0 0 0 0  0 0 1 0 0  0 0 0 1 0", part: 0.86 },
  ];
</script>

<span
  class="glass"
  aria-hidden="true"
  bind:clientWidth={width}
  bind:clientHeight={height}
  style:--radius="{radius}px"
  style:--fill={fill}
  style:backdrop-filter={map ? `url(#${id}) saturate(160%) brightness(1.12)` : undefined}
>
  {#if map}
    <svg width="0" height="0">
      <filter
        {id}
        x="0"
        y="0"
        {width}
        {height}
        filterUnits="userSpaceOnUse"
        primitiveUnits="userSpaceOnUse"
        color-interpolation-filters="sRGB"
      >
        <feImage href={map} x="0" y="0" {width} {height} preserveAspectRatio="none" result="map" />
        <feGaussianBlur in="SourceGraphic" stdDeviation={blur} result="behind" />
        {#each colors as { name, matrix, part } (name)}
          <feDisplacementMap
            in="behind"
            in2="map"
            scale={scale * part}
            xChannelSelector="R"
            yChannelSelector="G"
            result="{name}-bent"
          />
          <feColorMatrix in="{name}-bent" type="matrix" values={matrix} result={name} />
        {/each}
        <feBlend in="red" in2="green" mode="screen" result="both" />
        <feBlend in="both" in2="blue" mode="screen" />
      </filter>
    </svg>
  {/if}
  <span class="rim"></span>
</span>

<style>
  .glass {
    position: absolute;
    inset: 0;
    z-index: -1;
    border-radius: var(--radius);
    background:
      linear-gradient(
        180deg,
        rgb(255 255 255 / 0.13),
        rgb(255 255 255 / 0.03) 45%,
        rgb(255 255 255 / 0.07)
      ),
      var(--fill);
    backdrop-filter: blur(14px) saturate(170%);
    box-shadow:
      inset 0 0 18px rgb(255 255 255 / 0.07),
      inset 0 -10px 20px -10px rgb(120 165 255 / 0.35),
      0 18px 44px rgb(0 0 0 / 0.55);
  }

  svg {
    position: absolute;
  }

  .rim {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    padding: 1.3px;
    background: linear-gradient(
      128deg,
      rgb(255 255 255 / 0.95),
      rgb(255 255 255 / 0.16) 24%,
      rgb(255 255 255 / 0.06) 52%,
      rgb(160 195 255 / 0.3) 76%,
      rgb(255 255 255 / 0.85)
    );
    mask:
      linear-gradient(#000 0 0) content-box exclude,
      linear-gradient(#000 0 0);
  }
</style>
