"use client";

import { useEffect, useRef } from "react";

import { isPhoneScreen } from "@/components/navigation/navigation-state";

const NO_CLEANUP = (): void => {};

const newOverlayHash = (): string =>
  `#overlay-${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;

/**
 * The history entry for an opening overlay: the one it released a moment ago if that is still
 * current, otherwise a new entry at the current URL with a fresh marker.
 * @param {string | null} released The marker released by the previous run, if any.
 * @returns {string} The marker of the overlay's entry.
 */
const claimOverlayEntry = (released: string | null): string => {
  if (released !== null && globalThis.location.hash === released) {
    return released;
  }
  const hash = newOverlayHash();
  globalThis.history.pushState(globalThis.history.state, "", hash);
  return hash;
};

/**
 * Let the phone's Back gesture close an open overlay (a sheet or the article reader), as in a
 * native app, instead of leaving the page or closing the app. While `open` is true on a
 * phone-sized screen, the overlay owns one history entry: the current one with the router's
 * state unchanged and a marker as the URL hash. Back pops it and calls `onClose`; closing the
 * overlay any other way removes the entry again if it is still the current one.
 *
 * The removal waits one task. An effect that runs again at once (React Strict Mode in
 * development) adopts the entry it released instead of pushing a second one.
 * @param {boolean} open Whether the overlay is open.
 * @param {() => void} onClose Closes the overlay.
 */
const useBackToClose = (open: boolean, onClose: () => void): void => {
  const closeRef = useRef(onClose);
  const releasedRef = useRef<string | null>(null);
  useEffect(() => {
    closeRef.current = onClose;
  }, [onClose]);
  useEffect(() => {
    if (!open || !isPhoneScreen()) {
      return NO_CLEANUP;
    }
    const ownHash = claimOverlayEntry(releasedRef.current);
    releasedRef.current = null;
    const handlePopState = (): void => {
      closeRef.current();
    };
    globalThis.addEventListener("popstate", handlePopState);
    return () => {
      globalThis.removeEventListener("popstate", handlePopState);
      releasedRef.current = ownHash;
      globalThis.setTimeout(() => {
        if (releasedRef.current === ownHash && globalThis.location.hash === ownHash) {
          releasedRef.current = null;
          globalThis.history.back();
        }
      }, 0);
    };
  }, [open]);
};

export { useBackToClose };
