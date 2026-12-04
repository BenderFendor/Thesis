"use client";

import type { ReactElement } from "react";
import Image from "next/image";
import Link from "next/link";
import type { EntityProfile } from "@/lib/api/endpoints-profiles";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { hasText } from "@/lib/utils";

// Profile header shared by person, organization and source pages: a Commons photo with its
// credit line, the Wikidata description, key facts and the Wikipedia intro, each linked to where
// it came from.

type ProfileProps = DeepReadonly<{ profile: EntityProfile }>;
type ProfileImage = NonNullable<EntityProfile["image"]>;

const PHOTO_SIZE = 112;

const creditText = (image: DeepReadonly<ProfileImage>): string =>
  [image.artist, image.license].filter((part) => hasText(part)).join(", ");

const ProfileCredit = (
  props: DeepReadonly<{ image: ProfileImage }>,
): ReactElement => {
  const credit = creditText(props.image);
  let label = "Wikimedia Commons";
  if (hasText(credit)) {
    label = `${credit} via Wikimedia Commons`;
  }
  if (!hasText(props.image.page_url)) {
    return (
      <figcaption className="mt-1 text-xs text-muted-foreground">
        {label}
      </figcaption>
    );
  }
  return (
    <figcaption className="mt-1 text-xs text-muted-foreground">
      <a
        className="underline-offset-2 hover:underline"
        href={props.image.page_url}
        rel="noreferrer"
        target="_blank"
      >
        {label}
      </a>
    </figcaption>
  );
};

const ProfilePhoto = (
  props: DeepReadonly<{ image: ProfileImage | null; name: string }>,
): ReactElement | null => {
  if (props.image === null) {
    return null;
  }
  return (
    <figure className="w-28 shrink-0">
      <Image
        alt={`Photo of ${props.name}`}
        className="h-28 w-28 rounded-xl object-cover"
        height={PHOTO_SIZE}
        src={props.image.thumb_url}
        unoptimized
        width={PHOTO_SIZE}
      />
      <ProfileCredit image={props.image} />
    </figure>
  );
};

const ProfileFacts = (props: ProfileProps): ReactElement | null => {
  if (props.profile.facts.length === 0) {
    return null;
  }
  return (
    <dl className="mt-3 grid gap-x-6 gap-y-1 text-sm sm:grid-cols-2">
      {props.profile.facts.map((fact) => (
        <ProfileFact key={fact.label} label={fact.label} values={fact.values} />
      ))}
    </dl>
  );
};

const ProfileFact = (
  props: DeepReadonly<{ label: string; values: string[] }>,
): ReactElement => (
  <div className="flex gap-2">
    <dt className="shrink-0 text-muted-foreground">{props.label}</dt>
    <dd>{props.values.join(", ")}</dd>
  </div>
);

const ProfileExtract = (props: ProfileProps): ReactElement | null => {
  if (!hasText(props.profile.wikipedia_extract)) {
    return null;
  }
  return (
    <p className="mt-3 max-w-prose text-sm leading-relaxed">
      {props.profile.wikipedia_extract}
    </p>
  );
};

const ProfileLink = (
  props: DeepReadonly<{ href: string | null; label: string }>,
): ReactElement | null => {
  if (!hasText(props.href)) {
    return null;
  }
  return (
    <a
      className="underline-offset-2 hover:text-foreground hover:underline"
      href={props.href}
      rel="noreferrer"
      target="_blank"
    >
      {props.label}
    </a>
  );
};

type LinkedProfileProps = DeepReadonly<{ graphHref: string | null; profile: EntityProfile }>;

const GraphLink = (props: DeepReadonly<{ href: string | null }>): ReactElement | null => {
  if (props.href === null) {
    return null;
  }
  return (
    <Link className="underline-offset-2 hover:text-foreground hover:underline" href={props.href}>
      View in graph
    </Link>
  );
};

const ProfileLinks = (props: LinkedProfileProps): ReactElement => (
  <div className="mt-3 flex flex-wrap gap-4 text-xs text-muted-foreground">
    <GraphLink href={props.graphHref} />
    <ProfileLink href={props.profile.wikipedia_url} label="Wikipedia" />
    <ProfileLink
      href={props.profile.wikidata_url}
      label={`Wikidata ${props.profile.qid}`}
    />
    <ProfileLink
      href={props.profile.official_website}
      label="Official website"
    />
  </div>
);

const ProfileText = (props: LinkedProfileProps): ReactElement => (
  <div className="min-w-0">
    <p className="text-base first-letter:uppercase">
      {props.profile.description ?? "No description on Wikidata."}
    </p>
    <ProfileFacts profile={props.profile} />
    <ProfileExtract profile={props.profile} />
    <ProfileLinks graphHref={props.graphHref} profile={props.profile} />
  </div>
);

/**
 * One entity's profile.
 * @param {DeepReadonly<{ graphHref: string | null; name: string; profile: EntityProfile }>} props
 *   Atlas graph link (null when the entity has no graph node), display name and profile.
 * @returns {ReactElement} The profile header.
 */
const EntityProfileCard = (
  props: DeepReadonly<{ graphHref: string | null; name: string; profile: EntityProfile }>,
): ReactElement => (
  <section
    aria-label={`About ${props.name}`}
    className="flex flex-col gap-4 rounded-2xl border border-white/5 bg-black/20 p-5 sm:flex-row"
  >
    <ProfilePhoto image={props.profile.image} name={props.name} />
    <ProfileText graphHref={props.graphHref} profile={props.profile} />
  </section>
);

export { EntityProfileCard };
