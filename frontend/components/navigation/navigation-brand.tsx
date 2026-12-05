import Link from "next/link";

import { SafeImage } from "@/components/safe-image";

const navigationBrandClassName = (expanded: boolean): string => {
  if (expanded) {
    return "gap-3";
  }
  return "justify-center";
};

const navigationBrandLabelClassName = (expanded: boolean): string => {
  if (expanded) {
    return "translate-x-0 opacity-100";
  }
  return "pointer-events-none -translate-x-1 opacity-0";
};

const GlobalNavigationBrand = ({ expanded }: Readonly<{ expanded: boolean }>) => (
  <Link
    href="/"
    className={`flex min-w-0 flex-1 items-center rounded-lg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary ${navigationBrandClassName(expanded)}`}
    aria-label="Scoop dashboard"
  >
    <SafeImage
      src="/favicon.svg"
      alt=""
      width={44}
      height={44}
      className="h-11 w-11 shrink-0"
      sizes="44px"
    />
    <span
      className={`min-w-0 transition-[opacity,transform] duration-200 ${navigationBrandLabelClassName(expanded)}`}
      aria-hidden={!expanded}
    >
      <span className="block font-mono text-xs uppercase tracking-widest text-muted-foreground">
        Scoop
      </span>
      <span className="block truncate font-serif text-xl font-semibold tracking-tight text-foreground">
        News workspace
      </span>
    </span>
  </Link>
);

export { GlobalNavigationBrand };
