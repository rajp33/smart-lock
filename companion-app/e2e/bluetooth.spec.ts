import { readdir, readFile } from "node:fs/promises";
import { expect, test, type BrowserContext, type Page } from "@playwright/test";
import { initSync, SimulatedLock, type SimulatedLink } from "../src/lib/generated/simulator/lock";

/**
 * The real website, with a pretend Bluetooth radio that leads to a simulated
 * lock in this process. So the lock outlives a page, and can meet two browsers.
 */
test.use({ baseURL: "http://localhost:4181" });

const LONGEST_WRITE = 512;
const word = (page: Page) => page.getByRole("heading", { level: 1 });
const press = (page: Page, name: string) => page.getByRole("button", { name, exact: true }).click();

let lock: SimulatedLock;
let hangUps: Set<() => void>;

test.beforeAll(async () => {
  const path = new URL("../src/lib/generated/simulator/lock_bg.wasm", import.meta.url);
  initSync({ module: await readFile(path) });
});

test.beforeEach(() => {
  lock = new SimulatedLock();
  hangUps = new Set();
});

function holdButton() {
  for (const hangUp of hangUps) hangUp();
  lock.hold_button(performance.now());
}

/** Give a browser's pages the pretend radio. */
async function addRadio(context: BrowserContext, remembers: boolean) {
  const links = new Map<number, SimulatedLink>();
  await context.exposeBinding("radioConnect", ({ page }, id: number) => {
    const link = lock.connect(performance.now());
    links.set(id, link);
    let sending = Promise.resolve();
    const tell = (piece?: Uint8Array) => {
      const data = piece && [...piece];
      sending = sending
        .then(() => page.evaluate(([id, data]) => window.radioHeard(id, data), [id, data] as const))
        .catch(() => {});
    };
    const hangUp = () => {
      clearInterval(timer);
      hangUps.delete(hangUp);
      links.delete(id);
      tell();
    };
    const timer = setInterval(() => {
      link.tick(performance.now());
      for (let piece = link.read(); piece; piece = link.read()) tell(piece);
      if (!link.is_open() || !links.has(id)) hangUp();
    }, 20);
    hangUps.add(hangUp);
    page.once("load", () => links.delete(id));
  });
  await context.exposeBinding("radioWrite", (_, id: number, piece: number[]) => {
    if (piece.length > LONGEST_WRITE) throw new Error("too long for Bluetooth");
    links.get(id)?.write(Uint8Array.from(piece), performance.now());
  });
  await context.exposeBinding("radioClose", (_, id: number) => void links.delete(id));
  await context.addInitScript((remembers) => {
    let connection = 0;
    const incoming = Object.assign(new EventTarget(), {
      value: undefined as DataView | undefined,
      startNotifications: async () => {},
    });
    const outgoing = {
      writeValueWithResponse: (piece: Uint8Array) => window.radioWrite(connection, [...piece]),
    };
    const gatt = {
      connected: false,
      async connect() {
        connection = Math.random();
        await window.radioConnect(connection);
        gatt.connected = true;
        return gatt;
      },
      disconnect() {
        gatt.connected = false;
        void window.radioClose(connection);
      },
      getPrimaryService: async (id: string) => ({
        getCharacteristic: async (characteristic: string) => {
          if (id !== "4db54a1d-8b4d-4962-9026-9c064f60ffd4") throw new Error("no such service");
          return characteristic.startsWith("c275b3a7") ? outgoing : incoming;
        },
      }),
    };
    const device = Object.assign(new EventTarget(), { id: "lock-1", name: "SmartLock-0ABC", gatt });
    window.radioHeard = (id, data) => {
      if (id !== connection || !gatt.connected) return;
      if (data) {
        incoming.value = new DataView(Uint8Array.from(data).buffer);
        incoming.dispatchEvent(new Event("characteristicvaluechanged"));
      } else {
        gatt.connected = false;
        device.dispatchEvent(new Event("gattserverdisconnected"));
      }
    };
    Object.defineProperty(navigator, "bluetooth", {
      value: {
        requestDevice: async () => device,
        getDevices: remembers ? async () => [device] : undefined,
      },
    });
  }, remembers);
}

declare global {
  interface Window {
    radioConnect(id: number): Promise<void>;
    radioWrite(id: number, piece: number[]): Promise<void>;
    radioClose(id: number): Promise<void>;
    radioHeard(id: number, data?: number[]): void;
  }
}

async function useCode(page: Page, code: string, name: string) {
  await page.goto("/pair");
  await press(page, "Paste the code instead");
  await page.getByLabel("Code", { exact: true }).fill(code);
  await press(page, "Use it");
  await page.getByLabel("Name of this device").fill(name);
  await press(page, "Choose the lock");
  await expect(word(page)).toHaveText("Locked");
}

test("the real website has no pretend lock", async ({ page, context }) => {
  await addRadio(context, true);
  await page.goto("/");
  await expect(word(page)).toHaveText("Pair with your lock");
  await expect(page.getByRole("complementary")).toHaveCount(0);
  const files = await readdir(new URL("../build", import.meta.url), { recursive: true });
  expect(files.filter((file) => file.endsWith(".wasm"))).toHaveLength(1);
});

test("keeps its keys, and connects on its own after a reload", async ({ page, context }) => {
  await addRadio(context, true);
  holdButton();
  await useCode(page, lock.setup_code(), "Mac");
  await page.reload();
  await expect(word(page)).toHaveText("Locked");
  await press(page, "Unlock");
  await expect(word(page)).toHaveText("Unlocked");
  expect(lock.is_locked()).toBe(false);
});

test("asks for a click where the browser forgets the lock", async ({ page, context }) => {
  await addRadio(context, false);
  holdButton();
  await useCode(page, lock.setup_code(), "Mac");
  await page.reload();
  await expect(word(page)).toHaveText("Connect to your lock");
  await press(page, "Connect");
  await expect(word(page)).toHaveText("Locked");
});

test("lets an owner invite a second browser, and remove it", async ({ page, context, browser }) => {
  await addRadio(context, true);
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  holdButton();
  await useCode(page, lock.setup_code(), "Mac");
  await page.getByRole("link", { name: "Access" }).click();
  await page.getByRole("link", { name: "Add a device" }).click();
  await press(page, "Make a code");
  await press(page, "Copy as a link");
  const link = await page.evaluate(() => navigator.clipboard.readText());

  const other = await browser.newContext({ baseURL: "http://localhost:4181" });
  await addRadio(other, true);
  const guest = await other.newPage();
  await guest.goto(link);
  await expect(guest.getByText("That's a code from an owner.")).toBeVisible();
  expect(guest.url()).not.toContain("#");
  await guest.getByLabel("Name of this device").fill("Pixel");
  await press(guest, "Choose the lock");
  await expect(word(guest)).toHaveText("Locked");
  await expect(page.getByText("Pixel was added")).toBeVisible();

  // Both hear about a turn.
  await press(guest, "Unlock");
  await page.getByRole("navigation").getByRole("link", { name: "Lock" }).click();
  await expect(word(page)).toHaveText("Unlocked");
  await expect(page.getByText("From Pixel")).toBeVisible();

  await page.getByRole("link", { name: "Access" }).click();
  await press(page, "Remove Pixel");
  await page.getByRole("dialog").getByRole("button", { name: "Remove" }).click();
  await expect(word(guest)).toHaveText("No access");
  await other.close();
});

test("tells owners about a device added with the setup code", async ({
  page,
  context,
  browser,
}) => {
  await addRadio(context, true);
  holdButton();
  await useCode(page, lock.setup_code(), "Mac");
  await page.goto("about:blank");

  const other = await browser.newContext({ baseURL: "http://localhost:4181" });
  await addRadio(other, true);
  holdButton();
  await useCode(await other.newPage(), lock.setup_code(), "Laptop");

  await page.goto("/");
  await expect(page.getByLabel("New devices")).toContainText("Laptop was added");
  await page.getByRole("link", { name: "Check it" }).click();
  await expect(page.getByText("New owner, added with the setup code")).toBeVisible();
  await other.close();
});
