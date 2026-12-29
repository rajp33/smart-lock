<!-- A floating picture with light behind it. -->
<script lang="ts">
  interface Props {
    name: string;
    alt: string;
    light?: "blue" | "white" | "none";
    dim?: boolean;
  }
  let { name, alt, light = "blue", dim = false }: Props = $props();
</script>

<div class="picture {light}" class:dim>
  <img src="/lock/{name}.webp" {alt} />
</div>

<style>
  .picture {
    position: relative;
    aspect-ratio: 1;
  }

  .picture::before {
    content: "";
    position: absolute;
    inset: -12%;
    background: radial-gradient(closest-side, var(--light, transparent), transparent);
  }

  .blue {
    --light: rgb(38 98 255 / 0.42);
  }

  .white {
    --light: rgb(205 220 255 / 0.17);
  }

  img {
    position: relative;
    display: block;
    width: 100%;
  }

  .dim img {
    filter: grayscale(1);
    opacity: 0.5;
  }
</style>
