import {
  ArrowRightLeft,
  Bookmark,
  ClipboardCheck,
  Globe,
  Grid3X3,
  Network,
  Palette,
  Radio,
  ScrollText,
  Search,
  SlidersHorizontal,
  Users,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { APP_BUILD } from "@/lib/app-build";

type ViewMode = "globe" | "grid" | "scroll" | "blindspot" | "live-news";

interface ViewNavigationItem {
  readonly key: ViewMode;
  readonly label: string;
  readonly description: string;
  readonly icon: LucideIcon;
}

interface RouteNavigationItem {
  readonly href: string;
  readonly label: string;
  readonly description: string;
  readonly icon: LucideIcon;
  readonly match: (pathname: string) => boolean;
  /** Needs the AI provider or admin tools of the web deployment; the apps leave it out. */
  readonly webOnly?: true;
}

const ALL_WIKI_NAVIGATION: readonly RouteNavigationItem[] = [
  {
    description: "Investigate a question with sources and live tool activity",
    href: "/search",
    icon: Search,
    label: "Research",
    match: (pathname) => pathname === "/search",
    webOnly: true,
  },
  {
    description: "Review pending claims, entity merges, alias links, and identity matches",
    href: "/wiki/review",
    icon: ClipboardCheck,
    label: "Review Queue",
    match: (pathname) => pathname === "/wiki/review" || pathname.startsWith("/wiki/review/"),
    webOnly: true,
  },
  {
    description: "Browse outlet-scoped byline records and profiles",
    href: "/wiki/reporters",
    icon: Users,
    label: "Byline Directory",
    match: (pathname) => pathname === "/wiki/reporters" || pathname === "/wiki/reporter",
  },
  {
    description: "Research media records, ownership, reporter networks, and evidence",
    href: "/wiki/ownership",
    icon: Network,
    label: "Intelligence Atlas",
    match: (pathname) =>
      pathname.startsWith("/wiki") &&
      !pathname.startsWith("/wiki/review") &&
      !pathname.startsWith("/wiki/reporters") &&
      !pathname.startsWith("/wiki/reporter"),
  },
];

const LIBRARY_NAVIGATION: readonly RouteNavigationItem[] = [
    {
      description: "Return to saved articles and queues",
      href: "/saved",
      icon: Bookmark,
      label: "Saved",
      match: (pathname) => pathname.startsWith("/saved"),
    },
    {
      description: "Manage source filters and subscriptions",
      href: "/sources",
      icon: SlidersHorizontal,
      label: "Sources",
      match: (pathname) => pathname.startsWith("/sources") || pathname === "/source",
    },
    {
      description: "Tune colors, typography, spacing, and motion",
      href: "/settings",
      icon: Palette,
      label: "Appearance",
      match: (pathname) => pathname.startsWith("/settings"),
    },
  ],
  VIEW_NAVIGATION: readonly ViewNavigationItem[] = [
    { description: "Browse coverage by geography", icon: Globe, key: "globe", label: "Globe" },
    { description: "Scan stories and source groups", icon: Grid3X3, key: "grid", label: "Grid" },
    {
      description: "Read a continuous news stream",
      icon: ScrollText,
      key: "scroll",
      label: "Scroll",
    },
    {
      description: "Compare missing and uneven coverage",
      icon: ArrowRightLeft,
      key: "blindspot",
      label: "Blindspot",
    },
    { description: "Follow current source updates", icon: Radio, key: "live-news", label: "Live" },
  ],
  WIKI_NAVIGATION = ALL_WIKI_NAVIGATION.filter((item) => !APP_BUILD || item.webOnly !== true),
  isViewMode = (value: string | null): value is ViewMode => {
    for (const item of VIEW_NAVIGATION) {
      if (item.key === value) {
        return true;
      }
    }
    return false;
  };

export { LIBRARY_NAVIGATION, isViewMode, VIEW_NAVIGATION, type ViewMode, WIKI_NAVIGATION };
