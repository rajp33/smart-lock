<!-- A full page with one message, for when there is nothing else to do. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import Picture from "./Picture.svelte";

  interface Props {
    title: string;
    picture?: string;
    alt?: string;
    dim?: boolean;
    children: Snippet;
    actions?: Snippet;
    after?: Snippet;
  }
  let {
    title,
    picture = "k00",
    alt = "The lock on the door, with its bolt",
    dim = false,
    children,
    actions,
    after,
  }: Props = $props();
</script>

<main>
  <div class="words">
    <h1>{title}</h1>
    <p class="text">{@render children()}</p>
    {#if actions}<div class="actions">{@render actions()}</div>{/if}
    {#if after}<div class="after">{@render after()}</div>{/if}
  </div>
  <div class="art"><Picture name={picture} {alt} {dim} light={dim ? "none" : "blue"} /></div>
</main>

<style>
  main {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
  }

  .words {
    position: relative;
    z-index: 1;
    flex: 1 1 400px;
    max-width: 600px;
    min-width: 0;
  }

  h1 {
    font-size: clamp(50px, 7vw, 100px);
    line-height: 1;
    font-weight: 700;
    letter-spacing: -0.05em;
  }

  .text {
    margin-top: 28px;
    max-width: 38ch;
    font-size: 21px;
    line-height: 1.45;
    color: var(--muted);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 14px;
    margin-top: 32px;
  }

  .after {
    max-width: 440px;
    margin-top: 48px;
    padding-top: 22px;
    border-top: 1px solid var(--line);
    font-size: 17px;
    line-height: 1.45;
    color: var(--muted);
  }

  .art {
    flex: 1 1 440px;
    max-width: 740px;
    min-width: 0;
  }

  @media (max-width: 720px) {
    main {
      flex-direction: column;
      align-items: stretch;
      justify-content: flex-start;
    }

    .words,
    .art {
      flex: none;
    }

    .text {
      margin-top: 14px;
      font-size: 18px;
    }

    .after {
      margin-top: 32px;
    }

    .art {
      order: -1;
      width: min(300px, 80%);
      margin: 0 auto;
    }
  }
</style>
