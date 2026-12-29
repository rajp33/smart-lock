<script lang="ts">
  import { goto } from "$app/navigation";
  import Confirm from "$lib/components/Confirm.svelte";
  import { app } from "$lib/lock/app.svelte";
  import { explain } from "$lib/lock/errors";
  import type { Device } from "$lib/lock/messages";
  import { canCheck } from "$lib/lock/passkey";
  import { onMount } from "svelte";

  const COMPUTER = "M5.8 5H18.2A1.8 1.8 0 0 1 20 6.8V16H4V6.8A1.8 1.8 0 0 1 5.8 5ZM2 19H22";
  const PHONE =
    "M9.6 2.5H14.4A2.6 2.6 0 0 1 17 5.1V18.9A2.6 2.6 0 0 1 14.4 21.5H9.6A2.6 2.6 0 0 1 7 18.9V5.1A2.6 2.6 0 0 1 9.6 2.5ZM11 18.5H13";

  let confirm: Confirm;
  let devices = $state<Device[]>();
  let problem = $state("");
  let checkProblem = $state("");
  let checkBusy = $state(false);
  let checkPossible = $state(true);
  // Marked until the next visit, and no longer announced on the first page.
  const added = new Set(app.newDevices.map(({ id }) => id));

  const online = $derived(app.phase === "connected");
  const checks = $derived(app.status?.passkey ?? false);

  onMount(async () => {
    checkPossible = await canCheck();
  });

  $effect(() => {
    if (online && app.isOwner) void refresh();
  });

  async function refresh() {
    try {
      devices = await app.devices();
      problem = "";
      app.dismissNewDevices();
    } catch (error) {
      problem = explain(error);
    }
  }

  function about(device: Device): string {
    const role = device.role === "owner" ? "Owner" : "Member";
    if (device.id === app.deviceId) return `${role}, this device`;
    return added.has(device.id) ? `New ${device.role}, added with the setup code` : role;
  }

  function remove(device: Device) {
    confirm.ask({
      title: `Remove ${device.name}?`,
      text: "It stops working at once. To come back, it has to be added again.",
      action: "Remove",
      async run() {
        await app.remove(device.id);
        await refresh();
      },
    });
  }

  async function flipCheck() {
    checkBusy = true;
    checkProblem = "";
    try {
      await app.setCheck(!checks);
    } catch (error) {
      checkProblem = explain(error);
    } finally {
      checkBusy = false;
    }
  }

  function forget() {
    const others = devices?.some(({ id, role }) => role === "owner" && id !== app.deviceId);
    const text =
      online && app.isOwner && others
        ? "This browser deletes its keys, and the lock removes this device. The key and thumb turn still work."
        : "This browser deletes its keys. The lock keeps this device in its list until an owner removes it. The key and thumb turn still work.";
    confirm.ask({
      title: "Forget this lock?",
      text,
      action: "Forget",
      async run() {
        await app.forget();
        await goto("/");
      },
    });
  }
</script>

<svelte:head><title>Access</title></svelte:head>

<main>
  <div>
    <h1 class="title">Access</h1>
    <p class="lead">Who can open this lock from the website.</p>
  </div>
  <div class="columns">
    <section class="panel devices">
      <h2>Devices</h2>
      {#if problem}
        <p class="muted" role="alert">{problem}</p>
      {:else if !online}
        <p class="muted">Connect to the lock to see its devices.</p>
      {:else if !app.isOwner}
        <p class="muted">This device is a member. Only owners can see and change the devices.</p>
      {/if}
      {#if online && devices}
        <ul>
          {#each devices as device (device.id)}
            <li>
              <svg aria-hidden="true" viewBox="0 0 24 24">
                <path d={device.platform === "android" ? PHONE : COMPUTER} />
              </svg>
              <div class="who">
                <div class="name">{device.name}</div>
                <div class="muted">{about(device)}</div>
              </div>
              {#if device.id !== app.deviceId}
                <button
                  class="button small"
                  class:white={added.has(device.id)}
                  aria-label="Remove {device.name}"
                  onclick={() => remove(device)}
                >
                  Remove
                </button>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
      {#if online && app.isOwner}
        <a class="button big blue add" href="/access/add">Add a device</a>
      {/if}
    </section>

    <div class="settings">
      <section class="panel">
        <label for="lock-name">Name of this lock</label>
        <input
          class="field"
          id="lock-name"
          maxlength="40"
          value={app.lockName}
          onchange={(event) => app.rename(event.currentTarget.value)}
        />
        <p class="muted small">Only this browser uses it.</p>
      </section>

      <section class="panel row">
        <div>
          <h2 id="check">Ask for {app.device.check}</h2>
          <p class="muted small" role="status">
            {#if checkProblem}
              {checkProblem}
            {:else if checkBusy}
              Follow your browser.{checks ? "" : " It asks twice: to set it up, and to try it."}
            {:else if checks}
              Every time you unlock or change access from this device.
            {:else if !checkPossible}
              This device can't check who is using it.
            {:else}
              Off. This device unlocks with one press.
            {/if}
          </p>
        </div>
        <button
          class="toggle"
          role="switch"
          aria-checked={checks}
          aria-labelledby="check"
          disabled={!online || checkBusy || (!checks && !checkPossible)}
          onclick={flipCheck}
        >
          <span></span>
        </button>
      </section>

      <section class="panel row">
        <div>
          <h2>Forget this lock</h2>
          <p class="muted small">Deletes this browser's keys.</p>
        </div>
        <button class="button small" onclick={forget}>Forget</button>
      </section>
    </div>
  </div>
</main>

<Confirm bind:this={confirm} />

<style>
  main {
    display: flex;
    flex-direction: column;
    gap: 34px;
  }

  .columns {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 20px;
  }

  .devices {
    flex: 1.6 1 480px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    font-size: 16px;
    line-height: 1.4;
  }

  .devices h2 {
    font-size: 24px;
    letter-spacing: -0.015em;
  }

  .settings {
    flex: 1 1 340px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }

  h2 {
    font-size: 19px;
    font-weight: 600;
  }

  li {
    display: flex;
    align-items: center;
    gap: 12px 18px;
    min-height: 84px;
    border-top: 1px solid var(--line);
  }

  svg {
    flex: none;
    width: 30px;
    height: 30px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .who {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .name {
    font-size: 19px;
    font-weight: 600;
  }

  .add {
    align-self: flex-start;
    margin-top: 10px;
  }

  label {
    display: block;
    margin-bottom: 10px;
    font-size: 16px;
    color: var(--muted);
  }

  .small {
    margin-top: 6px;
    font-size: 16px;
    line-height: 1.4;
  }

  .button.small {
    margin: 0;
    font-size: 15px;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 18px;
  }

  .row > div {
    flex: 1;
    min-width: 0;
  }

  .toggle {
    flex: none;
    position: relative;
    width: 78px;
    height: 36px;
    padding: 0;
    border-radius: 18px;
    background: #3a404c;
    transition: background 0.2s;
  }

  .toggle:disabled {
    opacity: 0.5;
  }

  .toggle span {
    position: absolute;
    top: 3px;
    left: 3px;
    width: 46px;
    height: 30px;
    border-radius: 15px;
    background: #ffffff;
    transition: transform 0.2s;
  }

  .toggle[aria-checked="true"] {
    background: var(--blue);
  }

  .toggle[aria-checked="true"] span {
    transform: translateX(26px);
  }

  @media (max-width: 720px) {
    .devices,
    .settings {
      flex-basis: 100%;
    }
  }
</style>
