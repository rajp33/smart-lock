<script lang="ts">
  import Picture from "$lib/components/Picture.svelte";
  import { byDay, readLines, timeOf, type Entry, type Kind } from "$lib/lock/activity";
  import { app } from "$lib/lock/app.svelte";
  import { explain } from "$lib/lock/errors";

  const BODY = "M6.5 11H17.5V19H6.5Z";
  const ICONS: Record<Kind, string> = {
    locked: `${BODY}M8.5 11V8a3.5 3.5 0 0 1 7 0V11`,
    unlocked: `${BODY}M8.5 11V7a3.5 3.5 0 0 1 6.8-1.1`,
    stopped: "M12 5V13M12 18.2V18.4",
    refused: "M7 7L17 17M17 7L7 17",
    other: "M12 11V18M12 6.8V7",
  };

  let entries = $state<Entry[]>();
  let problem = $state("");
  const days = $derived(byDay(entries ?? [], Date.now()));

  $effect(() => {
    if (app.phase !== "connected" || !app.isOwner) return;
    // The lock's news doesn't say what happened, so read all of it again.
    void app.status;
    app.logs().then(
      (lines) => {
        entries = readLines(lines, Date.now());
        problem = "";
      },
      (error) => (problem = explain(error)),
    );
  });
</script>

<svelte:head><title>Activity</title></svelte:head>

<main>
  <div class="intro">
    <h1 class="title">Activity</h1>
    <p class="lead">
      The last 16 things the lock did, including turns made with the key. It starts over when the
      lock loses power.
    </p>
    <div class="art"><Picture name="hall" alt="The thumb-turn sensors" /></div>
  </div>
  <section>
    {#if problem}
      <p class="empty" role="alert">{problem}</p>
    {:else if app.phase !== "connected"}
      <p class="empty">Connect to the lock to see what happened.</p>
    {:else if !app.isOwner}
      <p class="empty">Only owners can see what happened.</p>
    {:else if entries && !entries.length}
      <p class="empty">Nothing has happened since the lock started.</p>
    {/if}
    {#each days as { day, entries } (day)}
      <h2>{day}</h2>
      <ul>
        {#each entries as { kind, title, detail, at }, index (index)}
          <li>
            <span class="icon {kind}" aria-hidden="true">
              <svg viewBox="0 0 24 24"><path d={ICONS[kind]} /></svg>
            </span>
            <div class="what">
              <div class="name">{title}</div>
              <div class="muted">{detail}</div>
            </div>
            <time datetime={new Date(at).toISOString()}>{timeOf(at)}</time>
          </li>
        {/each}
      </ul>
    {/each}
  </section>
</main>

<style>
  main {
    display: flex;
    align-items: flex-start;
    gap: 40px clamp(24px, 6vw, 100px);
  }

  .intro {
    flex: 1 1 320px;
    min-width: 0;
    max-width: 420px;
  }

  .art {
    width: min(400px, 100%);
    margin: 28px 0 0 -30px;
  }

  section {
    flex: 1.7 1 440px;
    min-width: 0;
  }

  h2 {
    padding: 14px 0 18px;
    font-size: 22px;
    font-weight: 600;
  }

  li {
    display: flex;
    align-items: center;
    gap: 4px 20px;
    min-height: 86px;
    border-top: 1px solid var(--line);
  }

  .icon {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 42px;
    height: 42px;
    border-radius: 21px;
    box-shadow: inset 0 0 0 1.5px rgb(255 255 255 / 0.35);
  }

  .locked {
    background: var(--blue-fill);
    box-shadow: none;
  }

  .unlocked,
  .stopped {
    background: #ffffff;
    color: #000000;
    box-shadow: none;
  }

  svg {
    width: 22px;
    height: 22px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2.3;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .what {
    flex: 1;
    min-width: 0;
    font-size: 16px;
    overflow-wrap: anywhere;
  }

  .name {
    font-size: 20px;
    font-weight: 600;
  }

  time {
    font-size: 17px;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }

  .empty {
    padding: 24px 0;
    font-size: 19px;
    color: var(--muted);
  }

  @media (max-width: 720px) {
    main {
      flex-direction: column;
      align-items: stretch;
      gap: 16px;
    }

    .intro,
    section {
      flex: none;
    }

    .art {
      display: none;
    }
  }
</style>
