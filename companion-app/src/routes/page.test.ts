import { render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import Page from "./+page.svelte";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async () => "mock"),
}));

describe("+page.svelte", () => {
  it("renders the welcome heading", () => {
    render(Page);
    expect(
      screen.getByRole("heading", { name: /welcome to tauri \+ svelte/i }),
    ).toBeInTheDocument();
  });

  it("renders the greet form with input and button", () => {
    render(Page);
    expect(screen.getByPlaceholderText(/enter a name/i)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /greet/i })).toBeInTheDocument();
  });
});
