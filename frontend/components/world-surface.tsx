"use client";

import { Globe2, Map as MapIcon, Moon } from "lucide-react";
import { useCallback, useSyncExternalStore } from "react";
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

/** How the world is drawn: the photo Earth or the dark globe (WebGL), or the flat SVG map. */
type WorldSurface = "earth" | "dark" | "map";

const WORLD_SURFACE_STORAGE_KEY = "worldSurface";
const DEFAULT_WORLD_SURFACE: WorldSurface = "earth";
/** `storage` fires only in other documents; this event tells this one. */
const LOCAL_CHANGE_EVENT = "world-surface-change";

/**
 * The stored choice: "map", "dark", else the photo Earth (including "globe", stored before
 * there were two globes).
 * @returns {WorldSurface} The surface to draw.
 */
const readWorldSurface = (): WorldSurface => {
  const stored = globalThis.localStorage.getItem(WORLD_SURFACE_STORAGE_KEY);
  if (stored === "map" || stored === "dark") {
    return stored;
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
    "inline-flex items-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-mono uppercase tracking-widest transition-colors max-md:h-11 max-md:px-4";
  if (active) {
    return cn(base, "bg-white/10 text-foreground");
  }
  return cn(base, "text-muted-foreground hover:text-foreground");
};

type SurfaceIcon = (props: Readonly<{ "aria-hidden": "true"; className: string }>) => ReactNode;

interface SurfaceOption {
  readonly icon: SurfaceIcon;
  readonly label: string;
  readonly surface: WorldSurface;
}

const SURFACE_OPTIONS: readonly SurfaceOption[] = [
  { icon: Globe2, label: "Earth", surface: "earth" },
  { icon: Moon, label: "Dark", surface: "dark" },
  { icon: MapIcon, label: "Map", surface: "map" },
];

interface SurfaceButtonProps {
  readonly active: boolean;
  readonly onChange: (surface: WorldSurface) => void;
  readonly option: SurfaceOption;
}

const SurfaceButton = (props: Readonly<SurfaceButtonProps>) => {
  const { onChange, option } = props;
  const Icon = option.icon;
  const choose = useCallback(() => {
    onChange(option.surface);
  }, [onChange, option.surface]);
  return (
    <button
      aria-pressed={props.active}
      className={surfaceButtonClassName(props.active)}
      onClick={choose}
      type="button"
    >
      <Icon aria-hidden="true" className="h-3.5 w-3.5" />
      {option.label}
    </button>
  );
};

interface WorldSurfaceSwitchProps {
  readonly onChange: (surface: WorldSurface) => void;
  readonly surface: WorldSurface;
}

const WorldSurfaceSwitch = (props: Readonly<WorldSurfaceSwitchProps>) => (
  <fieldset className="absolute left-1/2 top-20 z-30 inline-flex -translate-x-1/2 rounded-full border border-white/10 bg-black/40 p-1 shadow-2xl backdrop-blur-xl lg:top-8">
    <legend className="sr-only">World view</legend>
    {SURFACE_OPTIONS.map((option) => (
      <SurfaceButton
        active={props.surface === option.surface}
        key={option.surface}
        onChange={props.onChange}
        option={option}
      />
    ))}
  </fieldset>
);

export { WORLD_SURFACE_STORAGE_KEY, WorldSurfaceSwitch, useWorldSurface };
export type { WorldSurface };
