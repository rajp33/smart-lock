<script lang="ts">
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import Picture from "$lib/components/Picture.svelte";
  import Scanner from "$lib/components/Scanner.svelte";
  import { app } from "$lib/lock/app.svelte";
  import { kindOfCode } from "$lib/lock/client";
  import { isGoodName } from "$lib/lock/device";
  import { explain, LockError, type Reason } from "$lib/lock/errors";
  import { onMount } from "svelte";

  let code = $state("");
  let kind = $state<"setup" | "invite">();
  let scanning = $state(false);
  let typing = $state(false);
  let typed = $state("");
  let codeProblem = $state("");
  let name = $state(app.device.name);
  let busy = $state(false);
  let failure = $state<Reason | "other">();
  let failureText = $state("");

  const goodName = $derived(isGoodName(name));

  onMount(() => {
    // From an invite's link. It must not stay in the address bar.
    const text = page.url.hash.slice(1);
    if (!text) return;
    void take(text);
    void goto("/pair", { replaceState: true });
  });

  /** Take a code, alone or in an invite's link. */
  async function take(text: string): Promise<boolean> {
    const found = text.trim().split("#").at(-1) ?? "";
    const foundKind = await kindOfCode(found);
    if (!foundKind) {
      codeProblem = "That isn't a code for this lock.";
      return false;
    }
    code = found;
    kind = foundKind;
    scanning = typing = false;
    codeProblem = "";
    failure = undefined;
    return true;
  }

  function again() {
    code = "";
    kind = undefined;
    typed = "";
    failure = undefined;
  }

  async function pair() {
    busy = true;
    failure = undefined;
    try {
      await app.pair(code, name);
      await goto("/");
    } catch (error) {
      if (error instanceof LockError && error.reason === "cancelled") return;
      failure = error instanceof LockError ? error.reason : "other";
      failureText = explainPairing(error);
    } finally {
      busy = false;
    }
  }

  function explainPairing(error: unknown): string {
    switch (error instanceof LockError ? error.reason : undefined) {
      case "not_open":
        return kind === "setup"
          ? "The lock isn't open for new devices. Hold the button until the light pulses blue, then choose the lock within a minute."
          : "This code was used already or is too old. Ask for a new one.";
      case "wrong_lock":
        return "The lock you chose doesn't match the code. Choose the one you are standing at.";
      case "not_proved":
        return kind === "setup"
          ? "The code didn't work. If the setup code was replaced, scan the new one."
          : "The code didn't work. Ask for a new one.";
      case undefined:
        return "Turn Bluetooth on and let this browser use it, then try again.";
      default:
        return explain(error);
    }
  }
</script>

<svelte:head><title>Pair this device</title></svelte:head>

{#snippet step(number: number, title: string, state: "done" | "now" | "later" | "bad")}
  <span class="number {state}" aria-hidden="true">
    {#if state === "done"}
      <svg viewBox="0 0 24 24"><path d="M5 12.5L10 17.5L19 7" /></svg>
    {:else}
      {state === "bad" ? "!" : number}
    {/if}
  </span>
  <h2 class:muted={state === "later"}>{title}</h2>
{/snippet}

<main>
  <div class="words">
    <h1 class="title">Pair this device</h1>
    <ol>
      <li>
        {@render step(1, "Scan the code", code ? "done" : codeProblem ? "bad" : "now")}
        <div class="body">
          {#if code}
            <p role="status">
              {kind === "setup" ? "That's the setup code." : "That's a code from an owner."}
            </p>
            <button class="button small" onclick={again} disabled={busy}>Use another code</button>
          {:else}
            <p>
              The setup code is on the lock, under the cover. Or use the code that an owner shows
              you.
            </p>
            {#if codeProblem}<p class="problem" role="alert">{codeProblem}</p>{/if}
            {#if typing}
              <form
                onsubmit={(event) => {
                  event.preventDefault();
                  void take(typed);
                }}
              >
                <!-- svelte-ignore a11y_autofocus -->
                <input
                  class="field"
                  aria-label="Code"
                  autocomplete="off"
                  autofocus
                  spellcheck="false"
                  bind:value={typed}
                />
                <button class="button">Use it</button>
              </form>
            {/if}
            <div class="buttons">
              {#if !scanning}
                <button
                  class="button blue"
                  onclick={() => {
                    scanning = true;
                    codeProblem = "";
                  }}
                >
                  Open the camera
                </button>
              {/if}
              {#if !typing}
                <button class="button" onclick={() => (typing = true)}>Paste the code instead</button>
              {/if}
            </div>
          {/if}
        </div>
      </li>
      <li>
        {@render step(2, "Name this device", code ? "now" : "later")}
        {#if code}
          <div class="body">
            <input class="field" aria-label="Name of this device" bind:value={name} disabled={busy} />
            {#if !goodName}
              <p class="problem">
                {name.trim() ? "That name is too long." : "Give it a name, so owners recognise it."}
              </p>
            {/if}
          </div>
        {/if}
      </li>
      {#if kind !== "invite"}
        <li>
          {@render step(
            3,
            "Hold the button on the lock for 3 seconds",
            failure === "not_open" ? "bad" : code ? "now" : "later",
          )}
          {#if code}
            <div class="body">
              <p>Let go when the light pulses blue. Then you have one minute.</p>
            </div>
          {/if}
        </li>
      {/if}
      <li>
        {@render step(
          kind === "invite" ? 3 : 4,
          "Choose the lock in your browser's list",
          failure && !(kind === "setup" && failure === "not_open") ? "bad" : code ? "now" : "later",
        )}
        {#if code}
          <div class="body">
            {#if failure}<p class="problem" role="alert">{failureText}</p>{/if}
            <button class="button blue" onclick={pair} disabled={busy || !goodName}>
              {busy ? "Pairing" : failure ? "Choose again" : "Choose the lock"}
            </button>
          </div>
        {/if}
      </li>
    </ol>
    <a class="button big" href="/">Cancel</a>
  </div>

  <div class="art">
    <Picture
      name="unit"
      alt="The unit on the inside of the door, with its button and blue light"
      light={failure ? "white" : "blue"}
    />
    {#if scanning}
      <div class="camera">
        <Scanner
          onread={take}
          onfail={() => {
            scanning = false;
            typing = true;
            codeProblem = "The camera isn't available. Paste the code instead.";
          }}
        />
      </div>
    {/if}
  </div>
</main>

<style>
  main {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 40px clamp(24px, 6vw, 90px);
  }

  .words {
    position: relative;
    z-index: 1;
    flex: 1 1 400px;
    max-width: 560px;
    min-width: 0;
  }

  ol {
    display: flex;
    flex-direction: column;
    gap: 28px;
    margin: 42px 0;
  }

  li {
    display: grid;
    grid-template-columns: 40px 1fr;
    gap: 8px 20px;
    align-items: center;
  }

  .number {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    border-radius: 20px;
    font-size: 18px;
    font-weight: 700;
  }

  .done {
    background: var(--blue-fill);
  }

  .now {
    box-shadow: inset 0 0 0 2px #ffffff;
  }

  .later {
    box-shadow: inset 0 0 0 1.5px rgb(255 255 255 / 0.28);
    color: var(--muted);
  }

  .bad {
    background: var(--white-fill);
    color: #000000;
  }

  .number svg {
    width: 20px;
    height: 20px;
    fill: none;
    stroke: currentColor;
    stroke-width: 3;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  h2 {
    font-size: 21px;
    font-weight: 600;
  }

  .body {
    grid-column: 2;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 12px;
    font-size: 17px;
    line-height: 1.45;
    color: var(--muted);
  }

  .body > * {
    max-width: 100%;
  }

  .button,
  .field,
  .problem {
    color: var(--ink);
  }

  .field {
    max-width: 360px;
  }

  form {
    display: flex;
    gap: 10px;
    width: 100%;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
  }

  .art {
    position: relative;
    flex: 1 1 440px;
    max-width: 640px;
    min-width: 0;
  }

  .camera {
    position: absolute;
    left: 0;
    bottom: 0;
    width: 320px;
    max-width: 100%;
  }

  @media (max-width: 720px) {
    main {
      flex-direction: column-reverse;
      align-items: stretch;
      justify-content: flex-end;
      gap: 20px;
    }

    .words,
    .art {
      flex: none;
    }

    .art {
      width: min(320px, 100%);
      margin: 0 auto;
    }

    .camera {
      left: 0;
      right: 0;
      margin: 0 auto;
    }

    ol {
      margin: 28px 0;
    }
  }
</style>
