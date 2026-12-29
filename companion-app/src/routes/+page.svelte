<script lang="ts">
  import LockSwitch from "$lib/components/LockSwitch.svelte";
  import LockView from "$lib/components/LockView.svelte";
  import { readLines, when, type Entry } from "$lib/lock/activity";
  import { app, type Action } from "$lib/lock/app.svelte";
  import { linear } from "svelte/easing";
  import { prefersReducedMotion, Tween } from "svelte/motion";

  const FULL_TURN_MS = 900;

  const online = $derived(app.phase === "connected");
  const position = $derived(app.status?.lock ?? "unknown");
  const jammed = $derived(app.status?.jammed ?? false);
  const settled = $derived(position === "locked" || position === "unlocked");
  const turning = $derived(app.checking ? undefined : app.moving);

  // It stops short of the end until the lock says that it got there.
  const target = $derived.by(() => {
    if (!online) return app.phase === "lost" ? 0.47 : app.last?.locked === false ? 1 : 0;
    if (turning) return turning === "unlock" ? 0.85 : 0.15;
    if (position === "locked") return 0;
    return position === "unlocked" ? 1 : 0.47;
  });
  const turn = Tween.of(() => target, {
    easing: linear,
    duration: (from, to) => (prefersReducedMotion.current ? 0 : Math.abs(to - from) * FULL_TURN_MS),
  });

  const screen = $derived.by((): { word: string; line: string } => {
    if (app.phase === "connecting") return { word: "Connecting", line: "Reaching the lock." };
    if (app.phase === "lost") {
      const line = `The connection dropped after you pressed ${app.wanted === "lock" ? "Lock" : "Unlock"}. Check the door, or reconnect to see where the bolt is.`;
      return { word: "No answer", line };
    }
    if (!online) {
      const line =
        "Move closer to the door. If three other devices are connected, hold the button on the lock for 3 seconds.";
      return { word: "Out of reach", line };
    }
    if (app.checking) return { word: "It's you?", line: `Use ${app.device.check} to unlock.` };
    if (turning) {
      return { word: turning === "lock" ? "Locking" : "Unlocking", line: "Turning the bolt." };
    }
    if (settled) {
      const locked = position === "locked";
      const line = app.status?.measured
        ? locked
          ? "The bolt is out."
          : "The bolt is in, so the door can open."
        : "Assumed from its last turn. This lock has no sensors that check it.";
      return { word: locked ? "Locked" : "Unlocked", line };
    }
    if (jammed) {
      const line =
        "The bolt stopped partway. Push the door fully shut and try again, or turn it by hand.";
      return { word: "Not locked", line };
    }
    if (position === "unknown") {
      const line = "The lock hasn't turned since it started, so it doesn't know where the bolt is.";
      return { word: "Not sure", line };
    }
    return { word: "Not locked", line: "The bolt is partway." };
  });

  const bolt = $derived(
    turning ? "Moving" : { locked: "Out", unlocked: "In", not_fully_locked: "Partway", unknown: "Not known" }[position],
  );

  let latest = $state<Entry>();
  $effect(() => {
    // Asked again each time the bolt gets somewhere.
    if (!online || !app.isOwner || !settled || app.moving) return;
    void position;
    app.logs().then(
      (lines) => {
        latest = readLines(lines, Date.now()).find(
          ({ kind }) => kind === "locked" || kind === "unlocked",
        );
      },
      () => {},
    );
  });
  const lastTurn = $derived(latest && `${latest.detail}, ${when(latest.at, Date.now())}`);

  const press = (action: Action) => () => app.move(action);
</script>

<main>
  <div class="words">
    <div aria-live="polite">
      <h1 class:long={screen.word.length > 10}>{screen.word}</h1>
      <p class="line">{screen.line}</p>
    </div>
    {#if app.problem}<p class="problem" role="alert">{app.problem}</p>{/if}
    {#if online}
      <dl>
        <div><dt>Bolt</dt><dd>{bolt}</dd></div>
        {#if lastTurn}<div><dt>Last turned</dt><dd>{lastTurn}</dd></div>{/if}
      </dl>
      {#if app.newDevices.length}
        <section class="news" aria-label="New devices">
          <p>
            <strong>{app.newDevices.map(({ name }) => name).join(", ")}</strong>
            {app.newDevices.length === 1 ? "was" : "were"} added with the setup code and can open this
            lock.
          </p>
          <a class="button small white" href="/access">Check it</a>
        </section>
      {/if}
    {:else if app.last && app.phase !== "lost"}
      <dl>
        <div>
          <dt>Last seen</dt>
          <dd>
            {app.last.locked ? "Locked" : "Unlocked"}, {when(app.last.at, Date.now())}
          </dd>
        </div>
      </dl>
    {/if}
    {#if online && app.status && !app.status.keys_protected}
      <p class="development">Development lock: its stored keys are not protected yet.</p>
    {/if}
  </div>

  <div class="art">
    <LockView turn={turn.current} dim={!online || position === "unknown"} />
    <div class="controls">
      {#if online && (settled || app.moving)}
        <LockSwitch
          turn={turn.current}
          label={target < 0.5 ? "Unlock" : "Lock"}
          disabled={app.moving !== undefined}
          onpress={press(position === "locked" ? "unlock" : "lock")}
        />
      {:else if online}
        {@const again = jammed ? app.wanted : "lock"}
        {@const other = again === "lock" ? "unlock" : "lock"}
        <button class="button big white" onclick={press(again)}>
          {jammed ? "Try again" : "Lock"}
        </button>
        <button class="button big" onclick={press(other)}>
          {other === "lock" ? "Lock" : "Unlock"}
        </button>
      {:else if app.phase !== "connecting"}
        <button class="button big blue" onclick={() => app.connect()}>
          {app.phase === "lost" ? "Reconnect" : "Try again"}
        </button>
      {/if}
    </div>
  </div>
</main>

<style>
  main {
    position: relative;
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
  }

  .words {
    position: relative;
    z-index: 1;
    flex: 1 1 380px;
    max-width: 540px;
    min-width: 0;
  }

  h1 {
    margin-left: -7px;
    font-size: clamp(64px, 8.6vw, 128px);
    line-height: 1;
    font-weight: 700;
    letter-spacing: -0.055em;
    white-space: nowrap;
  }

  h1.long {
    font-size: clamp(56px, 7vw, 104px);
  }

  .line {
    margin-top: 14px;
    font-size: 22px;
    line-height: 1.4;
    color: var(--muted);
  }

  .problem {
    margin-top: 20px;
    font-size: 18px;
    font-weight: 600;
    line-height: 1.4;
  }

  dl {
    max-width: 440px;
    margin-top: 44px;
    font-size: 18px;
  }

  dl div {
    display: flex;
    justify-content: space-between;
    gap: 20px;
    padding: 15px 0;
    border-top: 1px solid var(--line);
  }

  dt {
    flex: none;
    color: var(--muted);
  }

  dd {
    font-weight: 600;
    text-align: right;
    overflow-wrap: break-word;
  }

  .news {
    display: flex;
    align-items: center;
    gap: 18px;
    max-width: 440px;
    padding: 18px 20px;
    border-radius: 24px;
    background: var(--panel);
    font-size: 16px;
    line-height: 1.4;
  }

  .news .button {
    flex: none;
  }

  .development {
    margin-top: 22px;
    font-size: 15px;
    color: var(--muted);
  }

  .art {
    position: relative;
    flex: 1 1 440px;
    max-width: min(770px, calc(100vh - 130px));
    min-width: 0;
    margin: -18px -10px -18px 0;
  }

  .controls {
    position: absolute;
    left: 47%;
    bottom: 8.5%;
    display: flex;
    justify-content: center;
    gap: 12px;
    width: min(420px, 90%);
    transform: translateX(-50%);
  }

  @media (max-width: 720px) {
    main {
      flex-direction: column;
      align-items: stretch;
      justify-content: flex-start;
      gap: 0;
    }

    .words {
      display: contents;
    }

    h1,
    h1.long {
      margin-left: -3px;
      font-size: clamp(54px, 17vw, 72px);
    }

    h1.long {
      font-size: clamp(48px, 15vw, 62px);
    }

    .line {
      font-size: 18px;
    }

    .art {
      flex: none;
      order: 1;
      width: min(100%, 440px);
      max-width: none;
      margin: 0 auto 10px;
      padding-bottom: 40px;
    }

    .controls {
      left: 50%;
      bottom: 0;
      width: 100%;
    }

    .controls .button {
      flex: 1;
    }

    dl,
    .news,
    .development {
      order: 2;
      width: 100%;
      max-width: none;
      margin-top: 18px;
    }
  }
</style>
