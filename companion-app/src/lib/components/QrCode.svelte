<script lang="ts">
  import encodeQR from "qr";

  interface Props {
    text: string;
    label: string;
  }
  let { text, label }: Props = $props();

  const rows = $derived(encodeQR(text, "raw", { ecc: "medium", border: 3 }));
  const path = $derived(
    rows
      .flatMap((row, y) => row.map((dark, x) => (dark ? `M${x} ${y}h1v1h-1z` : "")))
      .join(""),
  );
</script>

<svg
  viewBox="0 0 {rows.length} {rows.length}"
  role="img"
  aria-label={label}
  shape-rendering="crispEdges"
>
  <path d={path} />
</svg>

<style>
  svg {
    display: block;
    width: 100%;
    border-radius: 20px;
    background: #ffffff;
    fill: #000000;
  }
</style>
