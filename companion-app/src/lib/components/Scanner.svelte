<!-- Reads a QR code with the camera. Pictures never leave this page. -->
<script lang="ts">
  import decodeQR from "qr/decode.js";
  import { onMount } from "svelte";
  import Glass from "./Glass.svelte";

  interface Props {
    /** Return whether this was the code that is needed. */
    onread(text: string): Promise<boolean>;
    onfail(): void;
  }
  let { onread, onfail }: Props = $props();

  /** Enough to read a code, and quick to search. */
  const SIZE = 480;
  let video: HTMLVideoElement;

  onMount(() => {
    let stream: MediaStream | undefined;
    let done = false;
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = SIZE;
    const context = canvas.getContext("2d", { willReadFrequently: true })!;

    async function look() {
      if (done) return;
      const side = Math.min(video.videoWidth, video.videoHeight);
      if (side) {
        const [x, y] = [(video.videoWidth - side) / 2, (video.videoHeight - side) / 2];
        context.drawImage(video, x, y, side, side, 0, 0, SIZE, SIZE);
        try {
          const text = decodeQR(context.getImageData(0, 0, SIZE, SIZE));
          if (await onread(text)) return;
        } catch {
          // No code in this picture.
        }
      }
      setTimeout(look, 120);
    }

    navigator.mediaDevices
      .getUserMedia({ video: { facingMode: "environment", width: { ideal: 1280 } } })
      .then(async (opened) => {
        stream = opened;
        if (done) return stop();
        video.srcObject = stream;
        await video.play();
        await look();
      })
      .catch(() => {
        if (!done) onfail();
      });

    function stop() {
      done = true;
      for (const track of stream?.getTracks() ?? []) track.stop();
    }
    return stop;
  });
</script>

<div class="camera">
  <Glass radius={44} band={34} scale={90} blur={5} />
  <!-- svelte-ignore a11y_media_has_caption -->
  <video bind:this={video} playsinline muted></video>
  <p>Hold the code in the frame</p>
</div>

<style>
  .camera {
    position: relative;
    isolation: isolate;
    width: min(320px, 100%);
    padding: 20px;
  }

  video {
    display: block;
    width: 100%;
    aspect-ratio: 1;
    object-fit: cover;
    border-radius: 24px;
    background: #000000;
  }

  p {
    padding-top: 14px;
    font-size: 16px;
    font-weight: 600;
    text-align: center;
  }
</style>
