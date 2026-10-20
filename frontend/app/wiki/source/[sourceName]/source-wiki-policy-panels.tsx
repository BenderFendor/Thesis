import type { ReactElement } from "react";
import { Panel } from "@/features/wiki/ui/wiki-primitives";
import type { WikiSourceProfile } from "@/lib/api";
import type { DeepReadonly } from "@/lib/deep-readonly";

type PolicyTransparency = NonNullable<WikiSourceProfile["policy_transparency"]>;
type PolicySignal = PolicyTransparency["signals"][number];
type PolicyEvidence = PolicySignal["evidence"][number];

const isHttpUrl = (value: string): boolean => {
  try {
    const url = new URL(value);
    return url.protocol === "https:" || url.protocol === "http:";
  } catch {
    return false;
  }
};

const PolicyEvidenceLink = (props: Readonly<{ url: string }>) => {
  if (!isHttpUrl(props.url)) {
    return <span className="break-all text-xs text-muted-foreground">Page evidence URL: {props.url}</span>;
  }
  return (
    <a
      className="text-xs text-sky-300 underline-offset-2 hover:underline"
      href={props.url}
      rel="noreferrer"
      target="_blank"
    >
      Open page evidence
    </a>
  );
};

const PolicyPageEvidence = (props: Readonly<{ evidence: DeepReadonly<PolicyEvidence> }>) => (
  <li className="rounded-lg border border-white/5 bg-black/20 p-3">
    <PolicyEvidenceLink url={props.evidence.url} />
    {props.evidence.excerpt.trim() !== "" && (
      <blockquote className="mt-2 border-l border-white/15 pl-3 text-xs leading-5 text-muted-foreground">
        {props.evidence.excerpt}
      </blockquote>
    )}
  </li>
);

const PolicySignalTerms = (props: Readonly<{ terms: readonly string[] }>) => {
  if (props.terms.length === 0) {
    return <p className="mt-2 text-xs text-muted-foreground">Matched terms were not reported.</p>;
  }
  return <p className="mt-2 text-xs text-muted-foreground">Matched terms: {props.terms.join(", ")}</p>;
};

const PolicySignalSources = (props: Readonly<{ sources: readonly string[] }>) => {
  if (props.sources.length === 0) {
    return <p className="mt-2 text-xs text-muted-foreground">Source identifiers were not reported.</p>;
  }
  return <p className="mt-2 text-xs text-muted-foreground">Source identifiers: {props.sources.join(", ")}</p>;
};

const PolicySignalEvidence = (props: Readonly<{ evidence: readonly DeepReadonly<PolicyEvidence>[] }>) => {
  if (props.evidence.length === 0) {
    return <p className="mt-2 text-xs text-muted-foreground">Page evidence was not returned.</p>;
  }
  return (
    <ul aria-label="Policy mention page evidence" className="mt-3 space-y-2">
      {props.evidence.map((evidence) => (
        <PolicyPageEvidence key={`${evidence.url}-${evidence.excerpt}`} evidence={evidence} />
      ))}
    </ul>
  );
};

const PolicySignalCard = (props: Readonly<{ signal: DeepReadonly<PolicySignal> }>) => (
  <li className="rounded-xl border border-white/5 bg-black/20 p-4">
    <div className="flex flex-wrap items-start justify-between gap-3">
      <h3 className="font-serif text-base">{props.signal.label}</h3>
      <span className="rounded-full border border-white/10 px-2 py-1 font-mono text-[10px] uppercase tracking-widest text-muted-foreground">
        Mentioned
      </span>
    </div>
    <p className="mt-2 text-xs text-muted-foreground">
      Topic mention in page evidence; this does not verify that a policy exists or is available.
    </p>
    <PolicySignalTerms terms={props.signal.matched_terms} />
    <PolicySignalSources sources={props.signal.sources} />
    <PolicySignalEvidence evidence={props.signal.evidence} />
  </li>
);

const PolicySignalList = (props: Readonly<{ signals: readonly DeepReadonly<PolicySignal>[] }>) => {
  if (props.signals.length === 0) {
    return (
      <p className="rounded-xl border border-white/5 bg-black/20 p-4 text-sm text-muted-foreground">
        No policy-related mentions were found in the checked pages. This does not establish whether a policy exists.
      </p>
    );
  }
  return (
    <ul className="space-y-2">
      {props.signals.map((signal) => <PolicySignalCard key={signal.id} signal={signal} />)}
    </ul>
  );
};

const PolicyTransparencyCounts = (props: Readonly<{ summary: DeepReadonly<PolicyTransparency> }>) => (
  <p className="mb-3 text-xs text-muted-foreground">
    Pages checked: {props.summary.checked_pages} · Policy mentions: {props.summary.available_signals}
  </p>
);

const SourcePolicyTransparencyPanel = (props: Readonly<{
  summary: DeepReadonly<WikiSourceProfile["policy_transparency"]>;
}>): ReactElement => {
  if (props.summary === null || props.summary === undefined) {
    return (
      <Panel title="Policy Page Mentions" eyebrow="Page evidence, not a policy-availability check">
        <p className="text-sm text-muted-foreground">Policy page checks are unavailable.</p>
      </Panel>
    );
  }
  return (
    <Panel title="Policy Page Mentions" eyebrow="Page evidence, not a policy-availability check">
      <PolicyTransparencyCounts summary={props.summary} />
      <PolicySignalList signals={props.summary.signals} />
    </Panel>
  );
};

export { SourcePolicyTransparencyPanel };
