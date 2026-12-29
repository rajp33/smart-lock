// Serves a finished build the way a plain web host would.
const [folder, port] = process.argv.slice(2);

Bun.serve({
  port: Number(port),
  hostname: "localhost",
  async fetch(request) {
    const file = Bun.file(folder + new URL(request.url).pathname);
    return new Response((await file.exists()) ? file : Bun.file(`${folder}/index.html`));
  },
});
