import type { ReactElement } from "react";
import { Panel } from "@/features/wiki/ui/wiki-primitives";
import type { DisclosureSignal } from "@/lib/api";
import { formatSignalKind, optionalText } from "./evidence-panel-helpers";

interface DisclosureSignalEntry {
  readonly articleTitle?: string;
  readonly articleUrl?: string;
  readonly signal: DisclosureSignal;
}

interface DisclosureSignalsPanelProps {
  readonly outletEntityId?: string | null;
  readonly ownersChecked?: number;
  readonly sampledArticles?: number;
  readonly signals: readonly DisclosureSignalEntry[];
  readonly source?: string;
  readonly unavailable: readonly Readonly<{ kind: string; reason: string }>[];
}

const DisclosureSignalHeading = (props: Readonly<{ entry: DisclosureSignalEntry }>): ReactElement => {
  const title = props.entry.articleTitle;
  const url = props.entry.articleUrl;
  const signal = props.entry.signal;

  if (optionalText(title) && optionalText(url)) {
    return (
      <div>
        <a
          className="font-serif text-sky-200 underline-offset-2 hover:underline"
          href={url}
          rel="noreferrer"
          target="_blank"
        >
          {title}
        </a>
        <DisclosureSignalDescription signal={signal} />
      </div>
    );
  }

  return (
    <div>
      <div className="font-serif">{formatSignalKind(signal.kind)}</div>
      <DisclosureSignalDescription signal={signal} />
    </div>
  );
};

const DisclosureSignalDescription = (props: Readonly<{ signal: DisclosureSignal }>): ReactElement => {
  let description = props.signal.entity_name ?? formatSignalKind(props.signal.kind);
  if (props.signal.occurrences !== null && props.signal.occurrences !== undefined) {
    const suffix = props.signal.occurrences === 1 ? "occurrence" : "occurrences";
    description += ` · ${props.signal.occurrences} ${suffix}`;
  }
  return <p className="mt-1 text-sm text-muted-foreground">{description}</p>;
};

const DisclosureSignalMetadata = (props: Readonly<{ signal: DisclosureSignal }>): ReactElement => {
  const occurrenceLabel = props.signal.occurrences === 1 ? "occurrence" : "occurrences";
  return (
    <div className="flex flex-wrap gap-2 font-mono text-[10px] uppercase tracking-widest text-muted-foreground">
      <span className="rounded-full border border-white/10 px-2 py-1">{props.signal.tier}</span>
      <span className="rounded-full border border-white/10 px-2 py-1">
        {props.signal.occurrences} {occurrenceLabel}
      </span>
      <span className="rounded-full border border-white/10 px-2 py-1">
        denominator {props.signal.denominator}
      </span>
      {props.signal.chain_depth > 0 && (
        <span className="rounded-full border border-white/10 px-2 py-1">
          ownership depth {props.signal.chain_depth}
        </span>
      )}
    </div>
  );
};

const DisclosureSignalDetails = (props: Readonly<{ signal: DisclosureSignal }>): ReactElement => (
  <>
    {props.signal.excerpt.length > 0 && (
      <blockquote className="mt-3 border-l border-white/15 pl-3 text-sm leading-6 text-muted-foreground">
        {props.signal.excerpt}
      </blockquote>
    )}
    {props.signal.kind !== "country_context" && (
      <p className="mt-2 text-xs text-muted-foreground">
        Text byte range [{props.signal.start}, {props.signal.end})
      </p>
    )}
    {props.signal.ultimate_owner && (
      <p className="mt-2 text-xs text-muted-foreground">
        This signal identifies an ultimate owner in the recorded ownership chain.
      </p>
    )}
    <p className="mt-2 text-xs text-muted-foreground">
      Evidence source: {props.signal.evidence_source}
    </p>
    {optionalText(props.signal.source_url) && (
      <a
        className="mt-2 inline-block text-xs text-sky-300 underline-offset-2 hover:underline"
        href={props.signal.source_url}
        rel="noreferrer"
        target="_blank"
      >
        Open signal provenance
      </a>
    )}
  </>
);

const DisclosureSignalCard = (props: Readonly<{ entry: DisclosureSignalEntry }>): ReactElement => (
  <li className="rounded-xl border border-white/5 bg-black/20 p-4">
    <div className="flex flex-wrap items-start justify-between gap-3">
      <DisclosureSignalHeading entry={props.entry} />
      <DisclosureSignalMetadata signal={props.entry.signal} />
    </div>
    <DisclosureSignalDetails signal={props.entry.signal} />
  </li>
);

const DisclosureSignalList = (
  props: Readonly<{ signals: readonly DisclosureSignalEntry[] }>,
): ReactElement => {
  if (props.signals.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        No disclosure signals were returned for this sample. An empty signal list does not establish the absence of ownership or funding.
      </p>
    );
  }

  return (
    <ul className="space-y-2">
      {props.signals.map((entry, index) => (
        <DisclosureSignalCard
          key={`${entry.signal.kind}-${entry.signal.entity_id}-${entry.articleUrl ?? index}`}
          entry={entry}
        />
      ))}
    </ul>
  );
};

const UnavailableDisclosureChecks = (
  props: Readonly<{ unavailable: readonly Readonly<{ kind: string; reason: string }>[] }>,
): ReactElement => (
  <ul aria-label="Unavailable disclosure checks" className="mt-3 space-y-1 text-xs text-muted-foreground">
    {props.unavailable.map((item) => (
      <li key={`${item.kind}-${item.reason}`}>{formatSignalKind(item.kind)} unavailable: {item.reason}</li>
    ))}
  </ul>
);

const DisclosureEvidenceContext = (props: DisclosureSignalsPanelProps): ReactElement => (
  <>
    {optionalText(props.source) && (
      <p className="mb-3 text-xs text-muted-foreground">Source record: {props.source}</p>
    )}
    {optionalText(props.outletEntityId) && (
      <p className="mb-3 break-all text-xs text-muted-foreground">
        Outlet entity: <span className="font-mono">{props.outletEntityId}</span>
      </p>
    )}
    {props.ownersChecked !== undefined && (
      <p className="mb-3 text-xs text-muted-foreground">
        Ownership nodes checked against this text: {props.ownersChecked}
      </p>
    )}
    {props.outletEntityId === null && (
      <p className="mb-3 text-xs text-muted-foreground">Outlet entity mapping unavailable.</p>
    )}
  </>
);

const disclosureEyebrow = (sampledArticles: number | undefined): string => {
  if (sampledArticles === undefined) {
    return "Signals found in this article's available text";
  }
  const articleLabel = sampledArticles === 1 ? "article" : "articles";
  return `Evidence signals from ${sampledArticles} sampled ${articleLabel}`;
};

const DisclosureSignalsPanel = (props: DisclosureSignalsPanelProps): ReactElement => (
  <Panel title="Disclosure Signals" eyebrow={disclosureEyebrow(props.sampledArticles)}>
    <>
      <DisclosureEvidenceContext {...props} />
      <DisclosureSignalList signals={props.signals} />
      {props.unavailable.length > 0 && <UnavailableDisclosureChecks unavailable={props.unavailable} />}
    </>
  </Panel>
);

const DisclosureUnavailableNote = (
  props: Readonly<{ unavailable: readonly Readonly<{ kind: string; reason: string }>[] }>,
): ReactElement | null => {
  if (props.unavailable.length === 0) {
    return null;
  }
  const labels = props.unavailable.map((item) => `${formatSignalKind(item.kind)} unavailable: ${item.reason}`);
  return <p className="text-xs leading-5 text-muted-foreground">{labels.join(" · ")}</p>;
};

export { DisclosureSignalsPanel, DisclosureUnavailableNote };
export type { DisclosureSignalEntry };
