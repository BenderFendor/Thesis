"use client";

import Link from "next/link";
import { useCallback, useState } from "react";
import type { ReactElement, ReactNode } from "react";
import { Bell, Bookmark, Ellipsis, GalleryVerticalEnd, Globe, LayoutGrid, ListOrdered } from "lucide-react";

import { BottomSheet } from "@/components/ui/bottom-sheet";
import { openReadingQueue } from "@/components/reading-queue-trigger";
import {
  LIBRARY_NAVIGATION,
  VIEW_NAVIGATION,
  WIKI_NAVIGATION,
} from "@/components/navigation/navigation-config";
import type { ViewMode } from "@/components/navigation/navigation-config";
import { cn } from "@/lib/utils";

interface IconProps {
  readonly "aria-hidden"?: boolean;
  readonly className?: string;
  readonly strokeWidth?: number;
}

type TabIcon = (props: IconProps) => ReactNode;

interface MobileTabBarProps {
  readonly alertCount: number;
  readonly currentView?: ViewMode;
  readonly isHomeRoute: boolean;
  readonly onAlertsClick?: () => void;
  readonly onViewClick: (view: ViewMode) => void;
  readonly pathname: string;
}

interface ViewTab {
  readonly icon: TabIcon;
  readonly label: string;
  readonly view: ViewMode;
}

interface MenuEntry {
  readonly description: string;
  readonly icon: TabIcon;
  readonly label: string;
}

interface ViewEntry extends MenuEntry {
  readonly key: ViewMode;
}

interface RouteEntry extends MenuEntry {
  readonly href: string;
}

/** The three views a phone keeps one tap away; the rest live under More. */
const VIEW_TABS: readonly ViewTab[] = [
  { icon: GalleryVerticalEnd, label: "Feed", view: "scroll" },
  { icon: LayoutGrid, label: "Browse", view: "grid" },
  { icon: Globe, label: "World", view: "globe" },
];
const TAB_VIEWS = new Set<ViewMode>(VIEW_TABS.map((tab) => tab.view));
const SAVED_HREF = "/saved";
const MORE_VIEWS: readonly ViewEntry[] = VIEW_NAVIGATION.filter((item) => !TAB_VIEWS.has(item.key));
const MORE_ROUTES: readonly RouteEntry[] = [
  ...WIKI_NAVIGATION,
  ...LIBRARY_NAVIGATION.filter((item) => item.href !== SAVED_HREF),
];
const TAB_CLASS =
  "flex min-h-12 flex-1 flex-col items-center justify-center gap-1 font-mono text-xs uppercase tracking-wider transition-colors";
const ROW_CLASS =
  "flex min-h-14 w-full items-center gap-4 rounded-2xl px-3 py-2 text-left transition-colors active:bg-white/[0.06]";

/**
 * The `aria-current` value for a navigation entry.
 * @param {boolean} active Whether the entry is the current page.
 * @returns {"page" | undefined} `page` for the current entry.
 */
const currentPage = (active: boolean): "page" | undefined => {
  if (active) {
    return "page";
  }
  return undefined;
};

/**
 * Text colour and icon weight for a tab.
 * @param {boolean} active Whether the tab is the current page.
 * @returns {Readonly<{ stroke: number; tone: string }>} The icon stroke and colour classes.
 */
const tabLook = (active: boolean) => {
  if (active) {
    return { stroke: 2, tone: "text-primary" };
  }
  return { stroke: 1.5, tone: "text-muted-foreground" };
};

/**
 * Whether the More tab stands for the current page: a view or route without its own tab.
 * @param {Readonly<MobileTabBarProps>} props Where the app is.
 * @returns {boolean} True when no other tab is current.
 */
const isMoreActive = ({ currentView, isHomeRoute, pathname }: Readonly<MobileTabBarProps>): boolean => {
  if (isHomeRoute) {
    return currentView !== undefined && !TAB_VIEWS.has(currentView);
  }
  return !pathname.startsWith(SAVED_HREF);
};

const TabContent = ({ active, icon: Icon, label }: Readonly<{ active: boolean; icon: TabIcon; label: string }>) => (
  <>
    <Icon aria-hidden className="h-[1.375rem] w-[1.375rem]" strokeWidth={tabLook(active).stroke} />
    <span>{label}</span>
  </>
);

const ViewTabButton = ({
  active,
  onViewClick,
  tab,
}: Readonly<{ active: boolean; onViewClick: (view: ViewMode) => void; tab: ViewTab }>) => {
  const handleClick = useCallback(() => {
    onViewClick(tab.view);
  }, [onViewClick, tab.view]);
  return (
    <button aria-current={currentPage(active)} className={cn(TAB_CLASS, tabLook(active).tone)} onClick={handleClick} type="button">
      <TabContent active={active} icon={tab.icon} label={tab.label} />
    </button>
  );
};

const RowText = ({ description, label }: Readonly<{ description: string; label: string }>) => (
  <span className="min-w-0 flex-1">
    <span className="block text-base text-foreground">{label}</span>
    <span className="block truncate text-sm text-muted-foreground">{description}</span>
  </span>
);

const RowIcon = ({ icon: Icon }: Readonly<{ icon: TabIcon }>) => (
  <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-white/[0.05] text-primary">
    <Icon aria-hidden className="h-5 w-5" strokeWidth={1.75} />
  </span>
);

const RowContent = ({ entry }: Readonly<{ entry: MenuEntry }>) => (
  <>
    <RowIcon icon={entry.icon} />
    <RowText description={entry.description} label={entry.label} />
  </>
);

const MoreViewRow = ({ entry, onSelect }: Readonly<{ entry: ViewEntry; onSelect: (view: ViewMode) => void }>) => {
  const handleClick = useCallback(() => {
    onSelect(entry.key);
  }, [entry.key, onSelect]);
  return (
    <button className={ROW_CLASS} onClick={handleClick} type="button">
      <RowContent entry={entry} />
    </button>
  );
};

const MoreRouteRow = ({ entry, onSelect }: Readonly<{ entry: RouteEntry; onSelect: () => void }>) => (
  <Link className={ROW_CLASS} href={entry.href} onClick={onSelect}>
    <RowContent entry={entry} />
  </Link>
);

const SectionLabel = ({ label }: Readonly<{ label: string }>) => (
  <p className="px-3 pb-1 pt-4 font-mono text-xs uppercase tracking-widest text-muted-foreground">{label}</p>
);

const QueueRow = ({ onSelect }: Readonly<{ onSelect: () => void }>) => (
  <button className={ROW_CLASS} onClick={onSelect} type="button">
    <RowIcon icon={ListOrdered} />
    <RowText description="Articles lined up to read next" label="Reading queue" />
  </button>
);

const AlertsRow = ({ count, onSelect }: Readonly<{ count: number; onSelect: () => void }>) => (
  <button className={ROW_CLASS} onClick={onSelect} type="button">
    <RowIcon icon={Bell} />
    <RowText description={`${count} need attention`} label="Alerts" />
  </button>
);

interface MoreListProps {
  readonly alertCount: number;
  readonly onAlerts: () => void;
  readonly onClose: () => void;
  readonly onQueue: () => void;
  readonly onView: (view: ViewMode) => void;
}

const MoreList = ({ alertCount, onAlerts, onClose, onQueue, onView }: Readonly<MoreListProps>) => (
  <div>
    <SectionLabel label="Views" />
    {MORE_VIEWS.map((entry) => (
      <MoreViewRow entry={entry} key={entry.key} onSelect={onView} />
    ))}
    <SectionLabel label="Research and library" />
    {MORE_ROUTES.map((entry) => (
      <MoreRouteRow entry={entry} key={entry.href} onSelect={onClose} />
    ))}
    <QueueRow onSelect={onQueue} />
    <AlertsRow count={alertCount} onSelect={onAlerts} />
  </div>
);

interface MoreSheetProps {
  readonly alertCount: number;
  readonly onAlerts?: () => void;
  readonly onOpenChange: (open: boolean) => void;
  readonly onView: (view: ViewMode) => void;
  readonly open: boolean;
}

const MoreSheet = ({ alertCount, onAlerts, onOpenChange, onView, open }: Readonly<MoreSheetProps>): ReactElement => {
  const handleClose = useCallback(() => {
    onOpenChange(false);
  }, [onOpenChange]);
  const handleView = useCallback(
    (view: ViewMode) => {
      onOpenChange(false);
      onView(view);
    },
    [onOpenChange, onView],
  );
  const handleQueue = useCallback(() => {
    onOpenChange(false);
    openReadingQueue();
  }, [onOpenChange]);
  const handleAlerts = useCallback(() => {
    onOpenChange(false);
    onAlerts?.();
  }, [onAlerts, onOpenChange]);
  return (
    <BottomSheet description="Other views, research tools and settings." onOpenChange={onOpenChange} open={open} title="More">
      <MoreList alertCount={alertCount} onAlerts={handleAlerts} onClose={handleClose} onQueue={handleQueue} onView={handleView} />
    </BottomSheet>
  );
};

interface TabRowProps extends MobileTabBarProps {
  readonly onMore: () => void;
}

const TabRow = (props: Readonly<TabRowProps>) => {
  const savedActive = props.pathname.startsWith(SAVED_HREF);
  const moreActive = isMoreActive(props);
  const handleMore = props.onMore;
  return (
    <div className="mx-auto flex h-[3.75rem] max-w-lg items-stretch px-1">
      {VIEW_TABS.map((tab) => (
        <ViewTabButton active={props.isHomeRoute && props.currentView === tab.view} key={tab.view} onViewClick={props.onViewClick} tab={tab} />
      ))}
      <Link aria-current={currentPage(savedActive)} className={cn(TAB_CLASS, tabLook(savedActive).tone)} href={SAVED_HREF}>
        <TabContent active={savedActive} icon={Bookmark} label="Saved" />
      </Link>
      <button aria-current={currentPage(moreActive)} aria-haspopup="dialog" className={cn(TAB_CLASS, tabLook(moreActive).tone)} onClick={handleMore} type="button">
        <TabContent active={moreActive} icon={Ellipsis} label="More" />
      </button>
    </div>
  );
};

/**
 * Bottom tab bar for phones (below the md breakpoint, where the rail is hidden): Feed, Browse
 * and World switch views, Saved opens the library, More opens a sheet with everything else.
 * A black strip covers the status bar so scrolled content never shows behind it.
 * @param {Readonly<MobileTabBarProps>} props Where the app is and how to switch views.
 * @returns {ReactElement} The tab bar, the status bar strip and the More sheet.
 */
const MobileTabBar = (props: Readonly<MobileTabBarProps>): ReactElement => {
  const [moreOpen, setMoreOpen] = useState(false);
  const handleMore = useCallback(() => {
    setMoreOpen(true);
  }, []);
  return (
    <>
      <nav aria-label="Primary" className="fixed inset-x-0 bottom-0 z-50 border-t border-white/[0.08] bg-black/90 pb-[var(--safe-bottom)] backdrop-blur-xl md:hidden">
        <TabRow alertCount={props.alertCount} currentView={props.currentView} isHomeRoute={props.isHomeRoute} onAlertsClick={props.onAlertsClick} onMore={handleMore} onViewClick={props.onViewClick} pathname={props.pathname} />
      </nav>
      <div aria-hidden className="fixed inset-x-0 top-0 z-50 h-[var(--safe-top)] bg-black md:hidden" />
      <MoreSheet alertCount={props.alertCount} onAlerts={props.onAlertsClick} onOpenChange={setMoreOpen} onView={props.onViewClick} open={moreOpen} />
    </>
  );
};

export { MobileTabBar };
