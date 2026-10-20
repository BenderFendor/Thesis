import { useCallback } from "react";
import Link from "next/link";

type ReviewCount = Readonly<{ count: number; kind: string; status: string }>;

const pendingCount = (counts: readonly ReviewCount[], kind: string): number =>
  counts.find((entry) => entry.kind === kind && entry.status === "pending")?.count ?? 0;

const PageHeadingCopy = () => (
  <div>
    <p className="font-mono text-[10px] uppercase tracking-[0.2em] text-muted-foreground">Human review</p>
    <h1 className="mt-1 font-serif text-2xl font-semibold">Review Queue</h1>
    <p className="mt-1 text-sm text-muted-foreground">Review pending claims, entity merges, alias links, and identity matches.</p>
  </div>
);

const PageHeadingContents = () => (
  <div className="mx-auto flex max-w-7xl flex-wrap items-center justify-between gap-4">
    <PageHeadingCopy />
    <Link className="text-sm text-sky-200 underline-offset-2 hover:underline" href="/wiki/ownership">
      Return to Intelligence Atlas
    </Link>
  </div>
);

const PageHeading = () => (
  <header className="border-b border-white/10 bg-background/95 px-5 py-5 backdrop-blur">
    <PageHeadingContents />
  </header>
);

type QueueProblemProps = Readonly<{ title: string; detail: string; role?: "alert" }>;

const QueueProblemContent = (props: Readonly<{ title: string; detail: string }>) => (
  <>
    <span className="block font-medium">{props.title}</span>
    <span className="mt-1 block text-amber-100/80">{props.detail}</span>
  </>
);

const QueueProblem = (props: QueueProblemProps) => {
  const className = "rounded-xl border border-amber-400/20 bg-amber-950/20 p-4 text-sm text-amber-100";
  if (props.role === "alert") {
    return (
      <div className={className} role="alert">
        <QueueProblemContent detail={props.detail} title={props.title} />
      </div>
    );
  }
  return (
    <output className={className}>
      <QueueProblemContent detail={props.detail} title={props.title} />
    </output>
  );
};

type QueueSelectorProps = Readonly<{
  counts: readonly ReviewCount[];
  kinds: readonly string[];
  kind: string;
  onKindChange: (kind: string) => void;
}>;

const QueueKindOptions = (props: Readonly<{ counts: readonly ReviewCount[]; kinds: readonly string[] }>) => (
  <>
    {props.kinds.map((kind) => (
      <option key={kind} value={kind}>{kind.replaceAll("_", " ")} · {pendingCount(props.counts, kind)} pending</option>
    ))}
  </>
);

const QueueSelector = (props: QueueSelectorProps) => {
  const { onKindChange } = props;
  const handleKindChange = useCallback((event: Readonly<{ currentTarget: Readonly<{ value: string }> }>) => {
    onKindChange(event.currentTarget.value);
  }, [onKindChange]);
  return (
    <>
      <label className="mb-1 block text-xs text-muted-foreground" htmlFor="review-kind">Queue type</label>
      <select
        className="h-10 w-full rounded-md border border-white/15 bg-zinc-950 px-3 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
        id="review-kind"
        value={props.kind}
        onChange={handleKindChange}
      >
        <QueueKindOptions counts={props.counts} kinds={props.kinds} />
      </select>
    </>
  );
};
const QueueSelectorFrame = (props: QueueSelectorProps) => (
  <div className="min-w-56 flex-1">
    <QueueSelector counts={props.counts} kind={props.kind} kinds={props.kinds} onKindChange={props.onKindChange} />
  </div>
);

const QueuePendingCount = (props: Readonly<{ counts: readonly ReviewCount[]; kind: string; isLoading: boolean }>) => {
  let message = `${pendingCount(props.counts, props.kind)} pending ${props.kind.replaceAll("_", " ")} items`;
  if (props.isLoading) {
    message = "Loading queue…";
  }
  return <div aria-live="polite" className="text-sm text-muted-foreground">{message}</div>;
};

const QueueSummary = (props: Readonly<{
  counts: readonly ReviewCount[];
  kinds: readonly string[];
  kind: string;
  onKindChange: (kind: string) => void;
  isLoading: boolean;
}>) => (
  <section aria-label="Review queue selection" className="flex flex-wrap items-end justify-between gap-4 rounded-xl border border-white/10 bg-black/20 p-4">
    <QueueSelectorFrame counts={props.counts} kind={props.kind} kinds={props.kinds} onKindChange={props.onKindChange} />
    <QueuePendingCount counts={props.counts} isLoading={props.isLoading} kind={props.kind} />
  </section>
);

const KeyboardShortcut = (props: Readonly<{ keyText: string; label: string }>) => (
  <span><kbd className="rounded border px-1">{props.keyText}</kbd> {props.label}</span>
);

const KeyboardShortcutList = () => (
  <p className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
    <KeyboardShortcut keyText="A" label="accept" />
    <KeyboardShortcut keyText="R" label="reject" />
    <KeyboardShortcut keyText="U" label="unsure" />
    <KeyboardShortcut keyText="S" label="attach evidence for claims" />
    <KeyboardShortcut keyText="N" label="next item" />
  </p>
);

const KeyboardShortcuts = () => (
  <div>
    <h2 id="review-shortcuts" className="font-mono text-[10px] uppercase tracking-widest text-muted-foreground">Keyboard shortcuts</h2>
    <KeyboardShortcutList />
    <p className="mt-2 text-xs text-muted-foreground">Shortcuts pause while typing in a text field. This loopback-only review API accepts changes from this machine only.</p>
  </div>
);

const KeyboardHelp = () => (
  <section aria-labelledby="review-shortcuts" className="rounded-xl border border-white/10 bg-black/20 p-4">
    <KeyboardShortcuts />
  </section>
);

export { KeyboardHelp, PageHeading, QueueProblem, QueueSummary };
