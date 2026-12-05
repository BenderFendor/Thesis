import { afterEach, describe, expect, it } from "@jest/globals";
import { fireEvent, render, screen } from "@testing-library/react";

import { WORLD_SURFACE_STORAGE_KEY, WorldSurfaceSwitch, useWorldSurface } from "@/components/world-surface";

const SurfaceHarness = () => {
  const [surface, setSurface] = useWorldSurface();
  return (
    <>
      <WorldSurfaceSwitch onChange={setSurface} surface={surface} />
      <output>{surface}</output>
    </>
  );
};

describe("world surface switch", () => {
  afterEach(() => {
    globalThis.localStorage.clear();
  });

  it("starts on the photo Earth and keeps the map once chosen", () => {
    const { unmount } = render(<SurfaceHarness />);
    expect(screen.getByRole("status")).toHaveTextContent("earth");
    fireEvent.click(screen.getByRole("button", { name: "Map" }));
    unmount();
    render(<SurfaceHarness />);

    expect(globalThis.localStorage.getItem(WORLD_SURFACE_STORAGE_KEY)).toBe("map");
    expect(screen.getByRole("button", { name: "Map" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("status")).toHaveTextContent("map");
  });

  it("keeps the dark globe once chosen", () => {
    render(<SurfaceHarness />);
    fireEvent.click(screen.getByRole("button", { name: "Dark" }));

    expect(globalThis.localStorage.getItem(WORLD_SURFACE_STORAGE_KEY)).toBe("dark");
    expect(screen.getByRole("button", { name: "Dark" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("status")).toHaveTextContent("dark");
  });

  it("reads the earlier globe choice as the photo Earth", () => {
    globalThis.localStorage.setItem(WORLD_SURFACE_STORAGE_KEY, "globe");
    render(<SurfaceHarness />);

    expect(screen.getByRole("button", { name: "Earth" })).toHaveAttribute("aria-pressed", "true");
  });
});
