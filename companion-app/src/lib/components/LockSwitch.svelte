<!-- The glass switch. Its knob sits left and blue when locked, right and white
     when unlocked. -->
<script lang="ts">
  import Glass from "./Glass.svelte";

  interface Props {
    turn: number;
    label: string;
    disabled: boolean;
    onpress(): void;
  }
  let { turn, label, disabled, onpress }: Props = $props();
</script>

<button
  type="button"
  {disabled}
  onclick={onpress}
  style:--turn={turn}
>
  <Glass radius={52} band={42} scale={130} blur={1.6} fill="rgb(10 22 56 / 0.3)" />
  <span class="label">{label}</span>
  <span class="knob">
    <span class="blue"></span>
    <span class="white"></span>
    <svg aria-hidden="true" viewBox="0 0 24 24">
      <g fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round">
        {#if turn > 0.5}
          <path d="M7.5 11V6.5a4.5 4.5 0 0 1 8.8-1.3" />
        {:else}
          <path d="M7.5 11V8a4.5 4.5 0 0 1 9 0v3" />
        {/if}
      </g>
      <rect x="5" y="11" width="14" height="9.5" rx="3" fill="currentColor" />
    </svg>
  </span>
</button>

<style>
  button {
    --knob: 127px;
    position: relative;
    isolation: isolate;
    display: block;
    width: min(420px, 100%);
    height: 104px;
    padding: 0;
    border-radius: 52px;
    background: none;
    font-size: 23px;
    font-weight: 600;
    letter-spacing: -0.01em;
    container-type: inline-size;
  }

  .label {
    position: absolute;
    inset: 0 8px 0 calc(var(--knob) + 8px);
    display: flex;
    align-items: center;
    justify-content: center;
    transform: translateX(calc(var(--turn) * var(--knob) * -1));
    text-shadow: 0 1px 10px rgb(0 0 0 / 0.6);
  }

  .knob {
    position: absolute;
    top: 8px;
    left: 8px;
    width: var(--knob);
    height: 88px;
    border-radius: 44px;
    display: flex;
    align-items: center;
    justify-content: center;
    transform: translateX(calc(var(--turn) * (100cqw - var(--knob) - 16px)));
    color: color-mix(in srgb, #0a0f1c calc(var(--turn) * 100%), #ffffff);
    box-shadow: 0 8px 22px rgb(0 0 0 / 0.5);
  }

  .blue,
  .white {
    position: absolute;
    inset: 0;
    border-radius: inherit;
  }

  .blue {
    background: var(--blue-fill);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.55),
      inset 0 -8px 16px -6px rgb(150 190 255 / 0.45),
      0 12px 34px -10px rgb(42 102 242 / 0.75);
    opacity: calc(1 - var(--turn));
  }

  .white {
    background: var(--white-fill);
    opacity: var(--turn);
  }

  svg {
    position: relative;
    width: 37px;
    height: 37px;
  }
</style>
