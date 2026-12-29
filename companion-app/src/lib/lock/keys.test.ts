import { expect, it } from "vitest";
import { compress } from "./keys";
import { fromText, toText } from "./messages";

it("shortens P-256 keys the way the lock reads them", () => {
  const point = new Uint8Array(65).fill(7);
  point[0] = 4;
  expect(compress(point)).toEqual(Uint8Array.of(3, ...Array(32).fill(7)));
  point[64] = 8;
  expect(compress(point)[0]).toBe(2);
  expect(() => compress(point.subarray(1))).toThrow();
});

it("writes bytes the way the lock does", () => {
  const bytes = Uint8Array.of(251, 255, 254, 1);
  expect(toText(bytes)).toBe("-__-AQ");
  expect(fromText("-__-AQ")).toEqual(bytes);
});
