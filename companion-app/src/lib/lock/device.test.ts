import { describe, expect, it } from "vitest";
import { isGoodName, isIphone, kindOf } from "./device";

const MAC = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/159.0.0.0";

describe("this device", () => {
  it("is recognised, with the number the lock uses", () => {
    expect(kindOf(MAC).platform).toBe(1);
    expect(kindOf("Mozilla/5.0 (Windows NT 10.0; Win64; x64)").platform).toBe(2);
    expect(kindOf("Mozilla/5.0 (X11; CrOS x86_64 14541.0.0)").platform).toBe(3);
    // Android also says Linux.
    expect(kindOf("Mozilla/5.0 (Linux; Android 10; K)").platform).toBe(4);
    expect(kindOf("").platform).toBe(0);
  });

  it("tells an iPad from a Mac", () => {
    expect(isIphone(MAC, 0)).toBe(false);
    expect(isIphone(MAC, 5)).toBe(true);
    expect(isIphone("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)", 5)).toBe(true);
  });

  it("gets a name that the lock takes", () => {
    expect(isGoodName("Raj's Mac")).toBe(true);
    expect(isGoodName("  ")).toBe(false);
    expect(isGoodName("a\nb")).toBe(false);
    expect(isGoodName("x".repeat(24))).toBe(true);
    // 13 letters, but 26 bytes.
    expect(isGoodName("é".repeat(13))).toBe(false);
  });
});
