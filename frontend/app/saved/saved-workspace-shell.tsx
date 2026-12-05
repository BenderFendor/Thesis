import { ArrowLeft, Loader2 } from "lucide-react";
import type { ReactElement } from "react";
import { useCallback } from "react";
import Link from "next/link";
import { Card, CardContent } from "@/components/ui/card";
import { Button, buttonVariants } from "@/components/ui/button";
import type { ControllerProps } from "@/app/saved/saved-workspace-types";

const LoadIssuesContent = (props: Readonly<{ issues: readonly string[] }>): ReactElement => (
  <div>
    <h2 className="font-semibold text-status-warn">Some saved data is unavailable</h2>
    <p className="mt-1 text-sm text-status-warn/80">{props.issues.join(" ")}</p>
  </div>
);

const RetryButton = (props: Readonly<{ onClick: () => void }>): ReactElement => (
  <Button variant="outline" size="sm" onClick={props.onClick}>
    Retry
  </Button>
);

const LoadIssuesCard = (props: Readonly<ControllerProps>): ReactElement | null => {
  const { controller } = props;
  const handleRetry = useCallback(() => {
    void controller.reload();
  }, [controller]);
  if (controller.loadIssues.length === 0) {
    return null;
  }
  return (
    <Card className="mb-6 border-status-warn/30 bg-status-warn/10">
      <CardContent className="flex items-start justify-between gap-4 p-4">
        <LoadIssuesContent issues={controller.loadIssues} />
        <RetryButton onClick={handleRetry} />
      </CardContent>
    </Card>
  );
};

// Phones name the page after its tab and leave the description out.
const WorkspaceTitle = (): ReactElement => (
  <div>
    <h1 className="font-serif text-2xl font-bold text-foreground max-md:text-[2rem] max-md:font-normal max-md:leading-none">
      <span className="md:hidden">Saved</span>
      <span className="max-md:hidden">Reader Workspace</span>
    </h1>
    <p className="text-sm text-muted-foreground max-md:hidden">
      Bookmarks, queue, highlights, and reading context in one place
    </p>
  </div>
);

const WorkspaceHeaderLeft = (): ReactElement => (
  <div className="flex items-center gap-3">
    <Link
      href="/"
      className={`${buttonVariants({ size: "sm", variant: "ghost" })} max-md:hidden`}
      data-slot="button"
    >
      <ArrowLeft className="mr-2 h-4 w-4" />
      Back to News
    </Link>
    <WorkspaceTitle />
  </div>
);

const getRefreshIconClassName = (loading: boolean): string => {
  if (loading) {
    return "mr-2 h-4 w-4 animate-spin max-md:mr-0";
  }
  return "mr-2 h-4 w-4 max-md:mr-0";
};

const WorkspaceRefreshButton = (
  props: Readonly<{ disabled: boolean; loading: boolean; onClick: () => void }>,
): ReactElement => (
  <Button
    onClick={props.onClick}
    disabled={props.disabled}
    variant="outline"
    size="sm"
    className="max-md:h-11 max-md:w-11 max-md:rounded-full max-md:p-0"
  >
    <Loader2 className={getRefreshIconClassName(props.loading)} />
    <span className="max-md:sr-only">Refresh</span>
  </Button>
);

const WorkspaceHeaderContent = (props: Readonly<ControllerProps>): ReactElement => {
  const { controller } = props;
  const handleReload = useCallback(() => {
    void controller.reload();
  }, [controller]);
  return (
    <div className="flex items-center justify-between gap-3">
      <WorkspaceHeaderLeft />
      <WorkspaceRefreshButton
        onClick={handleReload}
        disabled={controller.loading}
        loading={controller.loading}
      />
    </div>
  );
};

const WorkspaceHeaderContainer = (props: Readonly<ControllerProps>): ReactElement => (
  <div className="container mx-auto px-4 py-4 max-md:pb-3 max-md:pt-4">
    <WorkspaceHeaderContent controller={props.controller} />
  </div>
);

const WorkspaceHeader = (props: Readonly<ControllerProps>): ReactElement => (
  <header className="sticky top-0 z-40 border-b border-white/10 bg-[var(--news-bg-secondary)]/60 backdrop-blur-sm max-md:top-[var(--safe-top)] max-md:border-white/[0.06] max-md:bg-black/90">
    <WorkspaceHeaderContainer controller={props.controller} />
  </header>
);

export { LoadIssuesCard, WorkspaceHeader };
