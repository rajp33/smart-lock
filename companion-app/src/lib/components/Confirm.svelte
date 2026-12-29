<!-- Asks before something that can't simply be undone. -->
<script lang="ts">
  import { explain } from "$lib/lock/errors";

  interface Question {
    title: string;
    text: string;
    /** The word on the button. */
    action: string;
    run(): Promise<void>;
  }

  let dialog: HTMLDialogElement;
  let question = $state<Question>();
  let busy = $state(false);
  let problem = $state("");

  export function ask(next: Question): void {
    question = next;
    problem = "";
    dialog.showModal();
  }

  async function confirm() {
    busy = true;
    problem = "";
    try {
      await question!.run();
      dialog.close();
    } catch (error) {
      problem = explain(error);
    } finally {
      busy = false;
    }
  }
</script>

<dialog bind:this={dialog} aria-labelledby="question">
  <h2 id="question">{question?.title}</h2>
  <p>{question?.text}</p>
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
  <div>
    <button class="button" onclick={() => dialog.close()} disabled={busy}>Cancel</button>
    <button class="button white" onclick={confirm} disabled={busy}>{question?.action}</button>
  </div>
</dialog>

<style>
  dialog {
    width: min(440px, calc(100vw - 40px));
    padding: 30px;
    border: 0;
    border-radius: 32px;
    background: #161a22;
    color: var(--ink);
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 0.12),
      0 30px 80px #000000;
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 0.65);
    backdrop-filter: blur(6px);
  }

  h2 {
    font-size: 24px;
    font-weight: 600;
    letter-spacing: -0.015em;
  }

  p {
    margin-top: 10px;
    font-size: 17px;
    line-height: 1.45;
    color: var(--muted);
  }

  .problem {
    color: var(--ink);
  }

  div {
    display: flex;
    justify-content: flex-end;
    gap: 12px;
    margin-top: 26px;
  }
</style>
