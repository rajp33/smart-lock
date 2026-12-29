<script lang="ts">
  import Picture from "$lib/components/Picture.svelte";
  import QrCode from "$lib/components/QrCode.svelte";
  import { app } from "$lib/lock/app.svelte";
  import { explain } from "$lib/lock/errors";
  import type { Role } from "$lib/lock/messages";
  import { onDestroy, tick } from "svelte";

  /** As long as the lock keeps an invite, see `phones.rs`. */
  const LIFETIME_MS = 10 * 60_000;
  const ROLES: { role: Role; name: string; can: string }[] = [
    { role: "member", name: "Member", can: "Lock, unlock and see if it's locked." },
    {
      role: "owner",
      name: "Owner",
      can: "Everything a member can, plus the activity and adding or removing devices.",
    },
  ];

  let role = $state<Role>("member");
  let link = $state("");
  let until = $state(0);
  let now = $state(Date.now());
  let busy = $state(false);
  let copied = $state(false);
  let problem = $state("");
  let added = $state("");
  let known = new Set<string>();
  let result: HTMLElement;

  const online = $derived(app.phase === "connected");
  const minutes = $derived(Math.ceil((until - now) / 60_000));

  const timer = setInterval(async () => {
    now = Date.now();
    if (!link) return;
    if (now >= until) {
      link = "";
      problem = "That code is too old now. Make a new one.";
      return;
    }
    const devices = await app.devices().catch(() => []);
    const device = devices.find(({ id }) => !known.has(id));
    if (device && link) {
      added = device.name;
      link = "";
    }
  }, 3_000);
  onDestroy(() => clearInterval(timer));

  async function make() {
    busy = true;
    problem = "";
    added = "";
    copied = false;
    try {
      known = new Set((await app.devices()).map(({ id }) => id));
      const code = await app.invite(role);
      // After the #, so the browser doesn't send it to the website's server.
      link = `${location.origin}/pair#${code}`;
      now = Date.now();
      until = now + LIFETIME_MS;
      await tick();
      // On a phone it is below the buttons.
      result.scrollIntoView({ block: "nearest", behavior: "smooth" });
    } catch (error) {
      problem = explain(error);
    } finally {
      busy = false;
    }
  }

  function pick(next: Role) {
    role = next;
    link = "";
  }

  async function copy() {
    await navigator.clipboard.writeText(link);
    copied = true;
  }
</script>

<svelte:head><title>Add a device</title></svelte:head>

<main>
  <div class="words">
    <h1 class="title">Add a device</h1>
    <p class="lead">
      Choose what it can do, then scan the code with it while you are both near the door. It works
      right away.
    </p>
    <div class="roles" role="radiogroup" aria-label="What this device can do">
      {#each ROLES as { role: each, name, can } (each)}
        <button
          type="button"
          role="radio"
          aria-checked={role === each}
          disabled={busy}
          onclick={() => pick(each)}
        >
          <span class="name">{name}</span>
          <span class="muted">{can}</span>
        </button>
      {/each}
    </div>
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <div class="actions">
      {#if !link}
        <button class="button big blue" onclick={make} disabled={busy || !online || !app.isOwner}>
          {added ? "Make another code" : "Make a code"}
        </button>
      {/if}
      <a class="button big" href="/access">{added ? "Done" : "Cancel"}</a>
    </div>
  </div>
  <section aria-live="polite" bind:this={result}>
    {#if link}
      <QrCode text={link} label="One-time code for the new device" />
      <h2>Works for {minutes} more {minutes === 1 ? "minute" : "minutes"}</h2>
      <p class="muted">
        For one device, once. Only share it with someone you would give a key. iPhones can't use this
        website.
      </p>
      <button class="button small" onclick={copy}>{copied ? "Copied" : "Copy as a link"}</button>
    {:else}
      <Picture name="unit" alt="The unit on the inside of the door, with its button and light" />
      {#if added}<h2>{added} was added</h2>{/if}
    {/if}
  </section>
</main>

<style>
  main {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 40px clamp(24px, 7vw, 110px);
  }

  .words {
    flex: 1 1 400px;
    max-width: 580px;
    min-width: 0;
  }

  .roles {
    display: flex;
    flex-direction: column;
    gap: 14px;
    margin-top: 32px;
  }

  .roles button {
    padding: 22px 26px;
    border-radius: 28px;
    background: var(--panel);
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.1);
    font-size: 17px;
    line-height: 1.4;
    text-align: left;
  }

  .roles [aria-checked="true"] {
    box-shadow: inset 0 0 0 2.5px #4a83ff;
  }

  .roles span {
    display: block;
  }

  .name {
    margin-bottom: 4px;
    font-size: 21px;
    font-weight: 600;
  }

  .problem {
    margin-top: 22px;
    font-size: 17px;
    font-weight: 600;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 14px;
    margin-top: 28px;
  }

  section {
    position: relative;
    flex: 0 1 440px;
    min-width: 0;
  }

  h2 {
    margin-top: 24px;
    font-size: 24px;
    font-weight: 600;
  }

  section {
    /* Clear of the menu bar on a phone. */
    scroll-margin-bottom: 110px;
  }

  section p {
    margin: 6px 0 18px;
    font-size: 17px;
    line-height: 1.45;
  }

  @media (max-width: 720px) {
    .words,
    section {
      flex: 1 1 100%;
    }
  }
</style>
