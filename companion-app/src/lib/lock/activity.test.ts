import { describe, expect, it } from "vitest";
import { byDay, readLine, readLines } from "./activity";

const now = new Date(2026, 11, 29, 14, 0).getTime();

describe("the lock's log", () => {
  it.each([
    ["65 s ago: Unlocked by Kitchen Mac", "unlocked", "Unlocked", "From Kitchen Mac"],
    ["5 s ago: Locked by hand", "locked", "Locked", "By key or by hand"],
    ["5 s ago: Locked by the button", "locked", "Locked", "From the button"],
    [
      "0 s ago: Could not lock, asked by Pixel",
      "stopped",
      "Stopped partway",
      "Tried to lock from Pixel",
    ],
    [
      "9 s ago: Refused to unlock for a: b: too late",
      "refused",
      "Refused to unlock",
      "A: b asked, but it came too late",
    ],
  ])("reads %s", (line, kind, title, detail) => {
    expect(readLine(line, now)).toMatchObject({ kind, title, detail });
  });

  it("knows when it was", () => {
    expect(readLine("65 s ago: Locked by hand", now).at).toBe(now - 65_000);
  });

  it("shows lines it doesn't know as they are", () => {
    expect(readLine("Something new", now)).toMatchObject({ kind: "other", title: "Something new" });
    expect(readLine("3 s ago: Painted blue", now)).toMatchObject({ title: "Painted blue" });
  });

  it("puts the newest first, under its day", () => {
    const lines = [
      "90000 s ago: Locked by hand",
      "60 s ago: Unlocked by hand",
      "5 s ago: Locked by hand",
    ];
    const days = byDay(readLines(lines, now), now);
    expect(days.map(({ day, entries }) => [day, entries.length])).toEqual([
      ["Today", 2],
      ["Yesterday", 1],
    ]);
  });
});
