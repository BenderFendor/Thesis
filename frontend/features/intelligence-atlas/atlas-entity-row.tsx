"use client";

import type { ComponentType, ReactElement } from "react";
import { useCallback, useMemo } from "react";
import Image from "next/image";
import { Building2, Newspaper, PenLine, UserRound } from "lucide-react";

import styles from "./atlas.module.css";
import type { EntityTypeTab, IndexProfiles } from "./atlas-entity-list-state";
import type { AtlasEntityType, AtlasIndexProfile, AtlasNode } from "./lib/atlas-schema";

// One directory row and its column header. Each type tab shows the columns that describe that
// kind of record: an outlet's country, funding and bias; what an owner holds; a reporter's
// output. Rows show the entity's Commons photo when a profile has one, else a type icon.

interface Column {
  readonly label: string;
  readonly value: (node: AtlasNode) => string;
}

const TYPE_LABELS = {
  organization: "Company",
  outlet: "Outlet",
  person: "Person",
  reporter: "Reporter",
} as const satisfies Record<AtlasEntityType, string>;

const TYPE_ICONS = {
  organization: Building2,
  outlet: Newspaper,
  person: UserRound,
  reporter: PenLine,
} as const satisfies Record<AtlasEntityType, ComponentType<Readonly<{ className?: string }>>>;

const PHOTO_SIZE = 30;

const countLabel = (count: number, noun: string): string => {
  if (count === 0) {
    return "—";
  }
  return `${count} ${noun}`;
};

const typeColumn: Column = { label: "Type", value: (node) => TYPE_LABELS[node.entity_type] };
const countryColumn: Column = { label: "Country", value: (node) => node.country_code ?? "—" };
const linksColumn: Column = { label: "Links", value: (node) => countLabel(node.connection_count, "links") };
const articlesColumn: Column = {
  label: "Articles",
  value: (node) => countLabel(node.article_count, "articles"),
};

const COLUMNS = {
  all: [typeColumn, countryColumn, linksColumn],
  outlet: [
    countryColumn,
    { label: "Funding", value: (node) => node.funding_type ?? "—" },
    { label: "Bias", value: (node) => node.bias_rating ?? "—" },
  ],
  owner: [
    typeColumn,
    {
      label: "Ownership",
      value: (node) => countLabel(node.ownership_connection_count, "ownership links"),
    },
    linksColumn,
  ],
  reporter: [countryColumn, articlesColumn, linksColumn],
} as const satisfies Record<EntityTypeTab, readonly [Column, Column, Column]>;

const isResearchedNode = (node: AtlasNode): boolean =>
  (node.current_parent !== null && node.current_parent !== undefined) ||
  node.connection_count > 0 ||
  node.evidence_coverage !== "not researched" ||
  Object.keys(node.analysis_scores).length > 0;

const ownershipSummary = (node: AtlasNode): string => {
  if (!isResearchedNode(node)) {
    return "Not yet researched";
  }
  const pending = node.pending_change ?? "";
  const base = node.current_parent ?? node.evidence_coverage;
  if (node.current_parent !== null && node.current_parent !== undefined) {
    return [`Owned by ${base}`, pending].filter((part) => part.length > 0).join(" · ");
  }
  return [base, pending].filter((part) => part.length > 0).join(" · ");
};

const IndexHeaderRow = ({ type }: Readonly<{ type: EntityTypeTab }>): ReactElement => (
  <div className={styles.indexHeaderRow} aria-hidden="true">
    <span />
    <span>Name</span>
    {COLUMNS[type].map((column) => (
      <span key={column.label}>{column.label}</span>
    ))}
    <span>Confidence</span>
  </div>
);

const EntityMark = (
  props: Readonly<{ node: AtlasNode; profile: AtlasIndexProfile | undefined }>,
): ReactElement => {
  const thumb = props.profile?.thumb_url;
  if (thumb !== null && thumb !== undefined) {
    return (
      <Image alt="" className={styles.entityPhoto} height={PHOTO_SIZE} src={thumb} unoptimized width={PHOTO_SIZE} />
    );
  }
  const Icon = TYPE_ICONS[props.node.entity_type];
  return (
    <span className={styles.entityMark} data-type={props.node.entity_type} aria-hidden="true">
      <Icon className="h-4 w-4" />
    </span>
  );
};

/**
 * The Wikidata description, else what the subtitle adds: an outlet's topic or a reporter's outlet.
 * @param {AtlasNode} node The directory record.
 * @param {AtlasIndexProfile | undefined} profile Its profile, when one has been read.
 * @returns {string | null} The line to show, or null when it would only repeat the type.
 */
const secondLine = (node: AtlasNode, profile: AtlasIndexProfile | undefined): string | null => {
  if (profile?.description !== null && profile?.description !== undefined) {
    return profile.description;
  }
  if (node.entity_type === "outlet" || node.entity_type === "reporter") {
    return node.subtitle ?? null;
  }
  return null;
};

const SecondLine = ({ text }: Readonly<{ text: string | null }>): ReactElement | null => {
  if (text === null) {
    return null;
  }
  return <span className="mt-1 block truncate text-xs text-[#a39d90] first-letter:uppercase">{text}</span>;
};

const EntityName = (
  props: Readonly<{ node: AtlasNode; profile: AtlasIndexProfile | undefined }>,
): ReactElement => {
  const summary = ownershipSummary(props.node);
  let className = styles.indexUnresearched;
  if (isResearchedNode(props.node)) {
    className = styles.indexParent;
  }
  return (
    <span className="min-w-0">
      <span className="block truncate text-sm text-[#f0ede4]">{props.node.label}</span>
      <SecondLine text={secondLine(props.node, props.profile)} />
      <span className={`mt-1 block truncate text-xs ${className}`}>{summary}</span>
    </span>
  );
};

interface EntityRowProps {
  readonly node: AtlasNode;
  readonly height: number;
  readonly start: number;
  readonly type: EntityTypeTab;
  readonly profiles: IndexProfiles;
  readonly onSelect: (node: AtlasNode) => void;
}

const EntityRow = ({ node, height, start, type, profiles, onSelect }: EntityRowProps): ReactElement => {
  const rowStyle = useMemo(() => ({ height, transform: `translateY(${start}px)` }), [height, start]);
  const handleClick = useCallback(() => {
    onSelect(node);
  }, [node, onSelect]);
  const profile = profiles[node.id];
  return (
    <button type="button" className={styles.indexCard} style={rowStyle} onClick={handleClick}>
      <EntityMark node={node} profile={profile} />
      <EntityName node={node} profile={profile} />
      {COLUMNS[type].map((column) => (
        <span className="text-xs text-[#c9c3b6]" key={column.label}>
          {column.value(node)}
        </span>
      ))}
      <span className={styles.confidence} data-tier={node.confidence_tier ?? "unresolved"}>
        {node.confidence_tier ?? "unresolved"}
      </span>
    </button>
  );
};

export { EntityRow, IndexHeaderRow };
