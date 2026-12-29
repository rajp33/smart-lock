import { expect, test, type Page } from "@playwright/test";

/** The simulated lock runs the lock's real session code and controller. */
const demo = (page: Page) => page.getByRole("complementary", { name: "Demo lock" });
const press = (page: Page, name: string) => page.getByRole("button", { name, exact: true }).click();
const word = (page: Page) => page.getByRole("heading", { level: 1 });
const open = (page: Page, name: string) =>
  page.getByRole("navigation").getByRole("link", { name }).click();

/** Fill in a code and choose the lock, on the pairing page. */
async function useCode(page: Page, code: string, name: string) {
  await press(page, "Paste the code instead");
  await page.getByLabel("Code", { exact: true }).fill(code);
  await press(page, "Use it");
  await page.getByLabel("Name of this device").fill(name);
  await press(page, "Choose the lock");
}

async function pair(page: Page, name = "Kitchen Mac") {
  await page.goto("/");
  await page.getByRole("link", { name: "Pair this device" }).click();
  await demo(page).getByRole("button", { name: "Hold the lock's button" }).click();
  await useCode(page, (await page.getByTestId("setup-code").textContent())!, name);
  await expect(word(page)).toHaveText("Locked");
}

test.beforeEach(({ page }) => {
  // Anything that the page's own rules block is an error here.
  page.on("console", (message) => {
    if (message.type() === "error") throw new Error(message.text());
  });
});

test("pairs, unlocks and locks", async ({ page }) => {
  await pair(page);
  await press(page, "Unlock");
  await expect(word(page)).toHaveText("Unlocking");
  await expect(word(page)).toHaveText("Unlocked");
  await expect(page.getByText("From Kitchen Mac")).toBeVisible();
  await press(page, "Lock");
  await expect(word(page)).toHaveText("Locked");
});

test("needs the button before the setup code", async ({ page }) => {
  await page.goto("/pair");
  await useCode(page, (await page.getByTestId("setup-code").textContent())!, "Mac");
  await expect(page.getByRole("alert")).toContainText("Hold the button");
  await demo(page).getByRole("button", { name: "Hold the lock's button" }).click();
  await press(page, "Choose again");
  await expect(word(page)).toHaveText("Locked");
});

test("doesn't trust a lock that the code isn't for", async ({ page }) => {
  await page.goto("/pair");
  await demo(page).getByRole("button", { name: "Hold the lock's button" }).click();
  await useCode(page, `SL1S${"A".repeat(86)}`, "Mac");
  await expect(page.getByRole("alert")).toContainText("doesn't match the code");
});

test("doesn't take the right lock's keys with a wrong code", async ({ page }) => {
  await page.goto("/pair");
  await demo(page).getByRole("button", { name: "Hold the lock's button" }).click();
  const code = (await page.getByTestId("setup-code").textContent())!;
  // The first half names the lock, and the second half is the secret.
  await useCode(page, code.slice(0, 60) + (code[60] === "A" ? "B" : "A") + code.slice(61), "Mac");
  await expect(page.getByRole("alert")).toContainText("The code didn't work");
});

test("refuses other texts as codes", async ({ page }) => {
  await page.goto("/pair");
  await press(page, "Paste the code instead");
  await page.getByLabel("Code", { exact: true }).fill("https://example.com");
  await press(page, "Use it");
  await expect(page.getByRole("alert")).toContainText("isn't a code for this lock");
});

test("shows turns made with the key", async ({ page }) => {
  await pair(page);
  await demo(page).getByRole("button", { name: "Turn by hand" }).click();
  await expect(word(page)).toHaveText("Unlocked");
  await open(page, "Activity");
  await expect(page.getByRole("listitem")).toContainText(["Unlocked By key or by hand"]);
});

test("says when the bolt stops partway, also the second time", async ({ page }) => {
  await pair(page);
  await demo(page).getByRole("button", { name: "Jam the bolt" }).click();
  await press(page, "Unlock");
  await expect(word(page)).toHaveText("Not locked");
  await expect(page.getByText("The bolt stopped partway")).toBeVisible();
  await press(page, "Try again");
  await expect(word(page)).toHaveText("Unlocking");
  await expect(page.getByText("The bolt stopped partway")).toBeVisible({ timeout: 7_000 });
  await demo(page).getByRole("button", { name: "Free the bolt" }).click();
  await press(page, "Try again");
  await expect(word(page)).toHaveText("Unlocked");
});

test("notices a lost connection and comes back", async ({ page }) => {
  await pair(page);
  await demo(page).getByRole("button", { name: "Walk away" }).click();
  await expect(word(page)).toHaveText("Out of reach");
  await demo(page).getByRole("button", { name: "Walk back" }).click();
  await press(page, "Try again");
  await expect(word(page)).toHaveText("Locked");

  await press(page, "Unlock");
  await demo(page).getByRole("button", { name: "Walk away" }).click();
  await expect(word(page)).toHaveText("No answer");
});

test("asks for Touch ID, and the lock checks it", async ({ page }) => {
  const session = await page.context().newCDPSession(page);
  await session.send("WebAuthn.enable");
  const { authenticatorId } = await session.send("WebAuthn.addVirtualAuthenticator", {
    options: {
      protocol: "ctap2",
      transport: "internal",
      hasUserVerification: true,
      isUserVerified: true,
    },
  });
  const verified = (isUserVerified: boolean) =>
    session.send("WebAuthn.setUserVerified", { authenticatorId, isUserVerified });

  await pair(page);
  await open(page, "Access");
  const toggle = page.getByRole("switch");
  await toggle.click();
  await expect(toggle).toBeChecked();

  await open(page, "Lock");
  await press(page, "Unlock");
  await expect(word(page)).toHaveText("Unlocked");

  // Locking never asks. Someone else can't unlock.
  await verified(false);
  await press(page, "Lock");
  await expect(word(page)).toHaveText("Locked");
  await press(page, "Unlock");
  await expect(page.getByRole("alert")).toContainText("cancelled");
  await expect(word(page)).toHaveText("Locked");

  await verified(true);
  await open(page, "Access");
  await toggle.click();
  await expect(toggle).not.toBeChecked();
});

test("makes a one-time code that another device can use", async ({ page }) => {
  await pair(page);
  await open(page, "Access");
  await expect(page.getByText("Owner, this device")).toBeVisible();
  await page.getByRole("link", { name: "Add a device" }).click();
  await press(page, "Make a code");
  await expect(page.getByRole("img", { name: "One-time code" })).toBeVisible();
  await expect(page.getByText("Works for 10 more minutes")).toBeVisible();

  // The simulated lock lives in this page, so this browser has to be the other
  // device too. It gives up being an owner's Mac first.
  await page.evaluate(() => {
    navigator.clipboard.writeText = async (text) => void (window.name = text);
  });
  await press(page, "Copy as a link");
  const link = await page.evaluate(() => window.name);
  expect(new URL(link).pathname).toBe("/pair");
  await page.getByRole("link", { name: "Cancel" }).click();
  await press(page, "Forget");
  await page.getByRole("dialog").getByRole("button", { name: "Forget" }).click();
  await page.getByRole("link", { name: "Pair this device" }).click();
  await useCode(page, link, "Guest phone");
  await expect(word(page)).toHaveText("Locked");

  // A member can turn the lock, and can't see the rest.
  await press(page, "Unlock");
  await expect(word(page)).toHaveText("Unlocked");
  await expect(page.getByRole("navigation").getByRole("link", { name: "Activity" })).toBeHidden();
  await open(page, "Access");
  await expect(page.getByText("This device is a member")).toBeVisible();
});

test("removes a device, and tells owners about one added with the setup code", async ({ page }) => {
  await pair(page, "Old Mac");
  await open(page, "Access");
  await press(page, "Forget");
  await page.getByRole("dialog").getByRole("button", { name: "Forget" }).click();
  await page.getByRole("link", { name: "Pair this device" }).click();
  await demo(page).getByRole("button", { name: "Hold the lock's button" }).click();
  await useCode(page, (await page.getByTestId("setup-code").textContent())!, "New Mac");
  await expect(word(page)).toHaveText("Locked");
  await open(page, "Access");
  await expect(page.getByText("Old Mac")).toBeVisible();
  await press(page, "Remove Old Mac");
  await page.getByRole("dialog").getByRole("button", { name: "Remove" }).click();
  await expect(page.getByRole("dialog")).toBeHidden();
  await expect(page.getByRole("listitem")).toHaveCount(1);
  await expect(page.getByText("New Mac")).toBeVisible();
});
