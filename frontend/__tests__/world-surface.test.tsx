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

  it("starts on the globe and keeps the map once chosen", () => {
    const { unmount } = render(<SurfaceHarness />);
    expect(screen.getByRole("status")).toHaveTextContent("globe");
    fireEvent.click(screen.getByRole("button", { name: "Map" }));
    unmount();
    render(<SurfaceHarness />);

    expect(globalThis.localStorage.getItem(WORLD_SURFACE_STORAGE_KEY)).toBe("map");
    expect(screen.getByRole("button", { name: "Map" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("status")).toHaveTextContent("map");
  });
});
