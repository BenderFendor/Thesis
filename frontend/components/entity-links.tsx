import Link from "next/link";
import type { ReactElement } from "react";
import { buildAtlasNeighborhoodHref } from "@/features/intelligence-atlas/lib/atlas-query-state";
import { reporterWikiHref, sourceWikiHref } from "@/lib/routes";

// Links to the pages about one entity. Each takes the entity and builds the href, so callers
// never assemble entity URLs (`lib/routes.ts`).

type LinkChild = Readonly<ReactElement> | string | number | readonly LinkChild[];

type EntityLinkProps = Readonly<{
  children: LinkChild;
  className?: string;
  onClick?: (event: Readonly<{ stopPropagation: () => void }>) => void;
}>;

/**
 * A link to a news source's wiki page.
 * @param {EntityLinkProps & { sourceName: string }} props The source's catalog name, the link's content and style.
 * @returns {ReactElement} The link.
 */
const SourceWikiLink = (
  props: EntityLinkProps & { readonly sourceName: string },
): ReactElement => (
  <Link className={props.className} href={sourceWikiHref(props.sourceName)} onClick={props.onClick}>
    {props.children}
  </Link>
);

/**
 * A link to a reporter's wiki page.
 * @param {EntityLinkProps & { reporterId: number | string }} props The reporter (alias) id, the link's content and style.
 * @returns {ReactElement} The link.
 */
const ReporterWikiLink = (
  props: EntityLinkProps & { readonly reporterId: number | string },
): ReactElement => (
  <Link className={props.className} href={reporterWikiHref(props.reporterId)} onClick={props.onClick}>
    {props.children}
  </Link>
);

/**
 * A link to an entity's neighbourhood in the Intelligence Atlas.
 * @param {EntityLinkProps & { entityId: string }} props The atlas entity id, the link's content and style.
 * @returns {ReactElement} The link.
 */
const AtlasNeighborhoodLink = (
  props: EntityLinkProps & { readonly entityId: string },
): ReactElement => (
  <Link
    className={props.className}
    href={buildAtlasNeighborhoodHref(props.entityId)}
    onClick={props.onClick}
  >
    {props.children}
  </Link>
);

export { AtlasNeighborhoodLink, ReporterWikiLink, SourceWikiLink };
