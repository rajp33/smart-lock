<script lang="ts">
  import "../app.css";
  import { page } from "$app/state";
  import Header from "$lib/components/Header.svelte";
  import Notice from "$lib/components/Notice.svelte";
  import { app, isDemo } from "$lib/lock/app.svelte";
  import { onMount } from "svelte";

  let { children } = $props();
  let copied = $state(false);

  const pairing = $derived(page.url.pathname === "/pair");

  onMount(() => {
    void app.start();
  });

  async function copyLink() {
    await navigator.clipboard.writeText(location.origin);
    copied = true;
  }
</script>

<svelte:head><title>{app.lockName}</title></svelte:head>

<div class="site">
  {#if app.support === "iphone"}
    <Notice title="Use a computer">
      iPhone and iPad browsers can't use Bluetooth, so this website can't reach the lock from here.
      Open it in Chrome on a computer or an Android phone.
      {#snippet actions()}
        <button class="button big" onclick={copyLink}>{copied ? "Copied" : "Copy link"}</button>
      {/snippet}
    </Notice>
  {:else if app.support === "other_browser"}
    <Notice title="Use Chrome" picture="unit" alt="The unit on the inside of the door" dim>
      This browser can't use Bluetooth. Open this page in Chrome or Edge on a computer or an Android
      phone.
      {#snippet actions()}
        <button class="button big" onclick={copyLink}>{copied ? "Copied" : "Copy link"}</button>
      {/snippet}
    </Notice>
  {:else if app.support === "old_browser"}
    <Notice title="Update first" picture="unit" alt="The unit on the inside of the door" dim>
      This browser is too old to protect your key. Update it, then open this page again.
      {#snippet actions()}
        <a class="button big blue" href="https://support.google.com/chrome/answer/95414">
          How to update Chrome
        </a>
      {/snippet}
    </Notice>
  {:else if app.phase === "starting"}
    <main aria-busy="true"></main>
  {:else if pairing}
    {@render children()}
  {:else if app.phase === "unpaired"}
    <Notice title="Pair with your lock">
      Stand near the door. You need the setup code from under the lock's cover, or a code from
      someone who already has access.
      {#snippet actions()}
        <a class="button big blue" href="/pair">Pair this device</a>
      {/snippet}
      {#snippet after()}
        Your keys stay in this browser. If you clear its data, you have to pair again.
      {/snippet}
    </Notice>
  {:else if app.phase === "ready"}
    <Notice title="Connect to your lock">
      {app.problem || "Choose your lock in the list that your browser shows."}
      {#snippet actions()}
        <button class="button big blue" onclick={() => app.connect()}>Connect</button>
        <a class="button big" href="/pair">Pair again</a>
      {/snippet}
      {#snippet after()}
        <strong>Lock not in the list?</strong> Move closer to the door. If three other devices are connected,
        hold the button on the lock for 3 seconds to disconnect them.
      {/snippet}
    </Notice>
  {:else if app.phase === "refused"}
    <Notice title="No access" picture="unit" alt="The unit on the inside of the door" dim>
      The lock doesn't accept this device. An owner may have removed it, or the lock was reset.
      {#snippet actions()}
        <a class="button big blue" href="/pair">Pair again</a>
        <button class="button big" onclick={() => app.connectToAnother()}>Try again</button>
      {/snippet}
    </Notice>
  {:else if app.phase === "fake"}
    <Notice title="Not your lock" picture="unit" alt="The unit on the inside of the door" dim>
      Something answered as your lock but couldn't prove it. Nothing was sent to it. If your lock was
      reset with a cable, pair again.
      {#snippet actions()}
        <button class="button big blue" onclick={() => app.connectToAnother()}>Try again</button>
        <a class="button big" href="/pair">Pair again</a>
      {/snippet}
    </Notice>
  {:else}
    <Header />
    {@render children()}
  {/if}
</div>

{#if isDemo && app.phase !== "starting"}
  {#await import("$lib/components/DemoPanel.svelte") then { default: DemoPanel }}
    <DemoPanel />
  {/await}
{/if}

<style>
  .site {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 46px;
    min-height: 100vh;
    padding: 26px clamp(20px, 4.5vw, 64px) 48px;
    overflow: clip;
  }

  strong {
    display: block;
    font-weight: 600;
    color: var(--ink);
  }

  @media (max-width: 720px) {
    .site {
      gap: 26px;
      min-height: 100dvh;
      padding-bottom: calc(110px + env(safe-area-inset-bottom));
    }
  }
</style>
