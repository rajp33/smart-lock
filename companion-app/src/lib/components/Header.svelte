<script lang="ts">
  import { page } from "$app/state";
  import { app } from "$lib/lock/app.svelte";
  import Glass from "./Glass.svelte";

  const pages = $derived([
    { name: "Lock", path: "/", icon: "M6.5 11H17.5V19.5H6.5ZM8.5 11V8a3.5 3.5 0 0 1 7 0V11" },
    // The lock tells only owners what happened.
    ...(app.isOwner || !app.status
      ? [
          {
            name: "Activity",
            path: "/activity",
            icon: "M12 7V12L15.5 14M12 3.5a8.5 8.5 0 1 0 .01 0",
          },
        ]
      : []),
    { name: "Access", path: "/access", icon: "M7 3.5H17V20.5H7ZM11 17.5H13" },
  ]);
  const isHere = (path: string) =>
    path === "/" ? page.url.pathname === "/" : page.url.pathname.startsWith(path);
  const connection = $derived(
    app.phase === "connected"
      ? "Connected"
      : app.phase === "connecting"
        ? "Connecting"
        : "Not connected",
  );
</script>

<header>
  <div class="name">{app.lockName}</div>
  <nav aria-label="Main">
    <Glass radius={33} />
    {#each pages as { name, path, icon } (path)}
      <a href={path} aria-current={isHere(path) ? "page" : undefined}>
        <svg aria-hidden="true" viewBox="0 0 24 24"><path d={icon} /></svg>
        {name}
      </a>
    {/each}
  </nav>
  <div class="connection" class:on={app.phase === "connected"} role="status">{connection}</div>
</header>

<style>
  header {
    position: relative;
    z-index: 3;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px 24px;
  }

  .name,
  .connection {
    flex: 1 1 130px;
    min-width: 0;
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 19px;
    font-weight: 700;
  }

  .connection {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 9px;
    font-size: 15px;
    font-weight: 500;
    color: var(--muted);
  }

  .connection::before {
    content: "";
    width: 8px;
    height: 8px;
    border-radius: 4px;
    background: #4a5261;
  }

  .connection.on::before {
    background: var(--pale);
  }

  nav {
    position: relative;
    isolation: isolate;
    display: flex;
    flex: 0 1 400px;
    height: 58px;
    padding: 6px;
  }

  a {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 27px;
    font-size: 15px;
    font-weight: 600;
    text-decoration: none;
  }

  a[aria-current] {
    background: rgb(255 255 255 / 0.17);
  }

  svg {
    display: none;
    width: 24px;
    height: 24px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.9;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  @media (max-width: 720px) {
    nav {
      position: fixed;
      z-index: 4;
      left: 20px;
      right: 20px;
      bottom: calc(16px + env(safe-area-inset-bottom));
      height: 66px;
      max-width: 440px;
      margin: 0 auto;
    }

    a {
      flex-direction: column;
      gap: 1px;
      font-size: 12px;
    }

    svg {
      display: block;
    }
  }
</style>
