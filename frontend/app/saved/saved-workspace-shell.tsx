import { RefreshCw, TriangleAlert } from "lucide-react";
import type { ReactElement } from "react";
import { useCallback } from "react";
import { TabsList, TabsTrigger } from "@/components/ui/tabs";
import { cn } from "@/lib/utils";
import type {
  ControllerProps,
  SavedController,
  SectionDefinition,
} from "@/app/saved/saved-workspace-types";

const LoadIssuesNotice = (props: Readonly<ControllerProps>): ReactElement | null => {
  const { controller } = props;
  const retry = useCallback(() => {
    void controller.reload();
  }, [controller]);
  if (controller.loadIssues.length === 0) {
    return null;
  }
  return (
    <div className="mb-4 flex items-start gap-3 rounded-xl border border-status-warn/30 bg-status-warn/10 p-4"
    >
      <TriangleAlert aria-hidden="true" className="mt-0.5 h-4 w-4 flex-none text-status-warn" />
      <p className="flex-1 text-sm text-status-warn">{controller.loadIssues.join(" ")}</p>
      <button
        type="button"
        onClick={retry}
        className="-my-1 h-9 rounded-md px-3 text-sm text-foreground hover:bg-white/5"
      >
        Retry
      </button>
    </div>
  );
};

const plural = (count: number, one: string, many: string): string => {
  if (count === 1) {
    return `${count} ${one}`;
  }
  return `${count} ${many}`;
};

// What the library holds, for the line under the title: "10 articles · 0 queued · 2 highlights".
const librarySummary = (controller: SavedController): string =>
  [
    plural(controller.allSavedArticles.length, "article", "articles"),
    `${controller.queuedArticles.length} queued`,
    plural(controller.highlightCount, "highlight", "highlights"),
  ].join(" · ");

const RefreshButton = (props: Readonly<ControllerProps>): ReactElement => {
  const { controller } = props;
  const reload = useCallback(() => {
    void controller.reload();
  }, [controller]);
  return (
    <button
      type="button"
      onClick={reload}
      disabled={controller.loading}
      aria-label="Refresh saved items"
      title="Refresh"
      className="inline-flex h-11 w-11 flex-none items-center justify-center rounded-full border border-white/10 text-muted-foreground transition-colors hover:bg-white/5 hover:text-foreground disabled:opacity-60"
    >
      <RefreshCw
        aria-hidden="true"
        className={cn("h-4 w-4", controller.loading && "animate-spin text-primary")}
      />
    </button>
  );
};

// Title, what the library holds and a refresh button.
const WorkspaceHeader = (props: Readonly<ControllerProps>): ReactElement => (
  <header className="mx-auto flex w-full max-w-6xl items-start justify-between gap-4 px-4 pb-2 pt-4 md:px-8 md:pb-4 md:pt-10">
    <div className="min-w-0">
      <h1 className="font-serif text-[2rem] leading-none text-foreground md:text-5xl">Saved</h1>
      <p className="mt-2 font-mono text-[11px] uppercase tracking-[0.16em] text-muted-foreground">
        {librarySummary(props.controller)}
      </p>
    </div>
    <RefreshButton controller={props.controller} />
  </header>
);

const sections = (controller: SavedController): readonly SectionDefinition[] => [
  { count: controller.allSavedArticles.length, label: "Articles", value: "articles" },
  { count: controller.queuedArticles.length, label: "Queue", value: "queue" },
  { count: controller.highlightCount, label: "Highlights", value: "highlights" },
];

const SECTION_TRIGGER_CLASS_NAME =
  "h-12 flex-1 gap-2 rounded-none border-0 border-b-2 border-transparent px-1 font-mono text-[11px] uppercase tracking-[0.16em] text-muted-foreground shadow-none hover:text-foreground data-[state=active]:border-primary data-[state=active]:bg-transparent data-[state=active]:text-foreground data-[state=active]:shadow-none dark:data-[state=active]:border-primary dark:data-[state=active]:bg-transparent md:flex-none md:px-0";

const SectionTrigger = (props: Readonly<SectionDefinition>): ReactElement => (
  <TabsTrigger value={props.value} className={SECTION_TRIGGER_CLASS_NAME}>
    {props.label}
    <span className="text-primary/80">{props.count}</span>
  </TabsTrigger>
);

const SectionList = (props: Readonly<ControllerProps>): ReactElement => (
  <TabsList className="mx-auto flex h-auto w-full max-w-6xl justify-start gap-0 rounded-none bg-transparent p-0 px-4 md:gap-8 md:px-8">
    {sections(props.controller).map((section) => (
      <SectionTrigger
        key={section.value}
        count={section.count}
        label={section.label}
        value={section.value}
      />
    ))}
  </TabsList>
);

// The three sections, kept in view under the status bar while the page scrolls.
const SectionTabs = (props: Readonly<ControllerProps>): ReactElement => (
  <div className="sticky top-0 z-30 border-b border-white/[0.06] bg-black/85 backdrop-blur-xl max-md:top-[var(--safe-top)]">
    <SectionList controller={props.controller} />
  </div>
);

export { LoadIssuesNotice, SectionTabs, WorkspaceHeader };
