"use client";

import { Globe2, Map as MapIcon } from "lucide-react";
import { useCallback, useSyncExternalStore } from "react";
import { cn } from "@/lib/utils";

/** How the world is drawn: the WebGL globe or the flat SVG map. */
type WorldSurface = "globe" | "map";

const WORLD_SURFACE_STORAGE_KEY = "worldSurface";
const DEFAULT_WORLD_SURFACE: WorldSurface = "globe";
/** `storage` fires only in other documents; this event tells this one. */
const LOCAL_CHANGE_EVENT = "world-surface-change";

const readWorldSurface = (): WorldSurface => {
  if (globalThis.localStorage.getItem(WORLD_SURFACE_STORAGE_KEY) === "map") {
    return "map";
  }
  return DEFAULT_WORLD_SURFACE;
};

const subscribeWorldSurface = (onChange: () => void): (() => void) => {
  globalThis.addEventListener("storage", onChange);
  globalThis.addEventListener(LOCAL_CHANGE_EVENT, onChange);
  return () => {
    globalThis.removeEventListener("storage", onChange);
    globalThis.removeEventListener(LOCAL_CHANGE_EVENT, onChange);
  };
};

const serverWorldSurface = (): WorldSurface => DEFAULT_WORLD_SURFACE;

/**
 * The surface chosen on this device, kept in local storage; the globe until one is chosen.
 * @returns {readonly [WorldSurface, (surface: WorldSurface) => void]} The surface and a setter that stores a new choice.
 */
const useWorldSurface = (): readonly [WorldSurface, (surface: WorldSurface) => void] => {
  const surface = useSyncExternalStore(subscribeWorldSurface, readWorldSurface, serverWorldSurface);
  const setSurface = useCallback((next: WorldSurface) => {
    globalThis.localStorage.setItem(WORLD_SURFACE_STORAGE_KEY, next);
    globalThis.dispatchEvent(new Event(LOCAL_CHANGE_EVENT));
  }, []);
  return [surface, setSurface] as const;
};

const surfaceButtonClassName = (active: boolean): string => {
  const base =
    "inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-mono uppercase tracking-widest transition-colors";
  if (active) {
    return cn(base, "bg-white/10 text-foreground");
  }
  return cn(base, "text-muted-foreground hover:text-foreground");
};

interface WorldSurfaceSwitchProps {
  readonly onChange: (surface: WorldSurface) => void;
  readonly surface: WorldSurface;
}

const WorldSurfaceSwitch = (props: Readonly<WorldSurfaceSwitchProps>) => {
  const { onChange } = props;
  const showGlobe = useCallback(() => {
    onChange("globe");
  }, [onChange]);
  const showMap = useCallback(() => {
    onChange("map");
  }, [onChange]);
  return (
    <fieldset className="absolute right-3 top-24 z-30 inline-flex rounded-full border border-white/10 bg-black/40 p-1 shadow-2xl backdrop-blur-xl lg:left-1/2 lg:right-auto lg:top-8 lg:-translate-x-1/2">
      <legend className="sr-only">World view</legend>
      <button
        aria-pressed={props.surface === "globe"}
        className={surfaceButtonClassName(props.surface === "globe")}
        onClick={showGlobe}
        type="button"
      >
        <Globe2 aria-hidden="true" className="h-3.5 w-3.5" />
        Globe
      </button>
      <button
        aria-pressed={props.surface === "map"}
        className={surfaceButtonClassName(props.surface === "map")}
        onClick={showMap}
        type="button"
      >
        <MapIcon aria-hidden="true" className="h-3.5 w-3.5" />
        Map
      </button>
    </fieldset>
  );
};

export { WORLD_SURFACE_STORAGE_KEY, WorldSurfaceSwitch, useWorldSurface };
