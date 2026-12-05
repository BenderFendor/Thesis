import { afterEach, beforeEach, describe, expect, it, jest } from "@jest/globals";
import { act, render, screen, waitFor } from "@testing-library/react";
import { useCallback, useState } from "react";

import { BottomSheet } from "@/components/ui/bottom-sheet";

const PhoneSheet = ({ onClosed }: Readonly<{ onClosed: () => void }>) => {
  const [open, setOpen] = useState(true);
  const handleOpenChange = useCallback(
    (next: boolean): void => {
      setOpen(next);
      if (!next) {
        onClosed();
      }
    },
    [onClosed],
  );
  return (
    <BottomSheet description="Test sheet." onOpenChange={handleOpenChange} open={open} title="Sheet">
      <button type="button">Row</button>
    </BottomSheet>
  );
};

/** A media query list that always matches: the hook only reads `matches`. */
class MatchingMediaQueryList extends EventTarget implements MediaQueryList {
  public readonly matches = true;
  public readonly media: string;
  public onchange = null;

  public constructor(media: string) {
    super();
    this.media = media;
  }

  public addListener(): void {
    this.dispatchEvent(new Event("noop"));
  }

  public removeListener(): void {
    this.dispatchEvent(new Event("noop"));
  }
}

const phoneScreen = (query: string): MediaQueryList => new MatchingMediaQueryList(query);

describe("useBackToClose", () => {
  beforeEach(() => {
    globalThis.history.replaceState({}, "", "/");
    globalThis.matchMedia = jest.fn(phoneScreen);
  });

  afterEach(() => {
    Reflect.deleteProperty(globalThis, "matchMedia");
  });

  it("closes an open sheet on Back and leaves the page's own entry current", async () => {
    const onClosed = jest.fn<() => void>();
    render(<PhoneSheet onClosed={onClosed} />);
    expect(screen.getByRole("dialog", { name: "Sheet" })).toBeInTheDocument();
    expect(globalThis.location.hash).toMatch(/^#overlay-/u);

    act(() => {
      globalThis.history.back();
    });

    await waitFor(() => {
      expect(onClosed).toHaveBeenCalledTimes(1);
    });
    expect(screen.queryByRole("dialog", { name: "Sheet" })).not.toBeInTheDocument();
    expect(globalThis.location.hash).toBe("");
  });
});
