import type { ReactElement } from "react";
import { useCallback } from "react";
import { motion } from "framer-motion";
import { Button } from "@/components/ui/button";
import {
  DEFAULT_VISIBLE_PER_LANE,
  EMPTY_BLINDSPOT_CARDS,
  LANE_ANIMATE,
  LANE_INITIAL,
  LANE_TRANSITION,
} from "@/components/blindspot-view-helpers";
import { LeadStory, MobileBlindspotTile, StoryRow } from "@/components/blindspot-view-story-cards";
import type {
  BlindspotLaneCardsProps,
  BlindspotLaneSectionProps,
  BlindspotLaneSectionsProps,
  ReadonlyBlindspotCard,
  ReadonlyBlindspotLane,
} from "@/components/blindspot-view-types";

const getVisibleCount = (expanded: boolean, cardCount: number): number => {
  if (expanded) {
    return cardCount;
  }
  return DEFAULT_VISIBLE_PER_LANE;
};

const LaneHeader = (
  props: Readonly<{ accentClass: string; subtitle: string; title: string }>,
): ReactElement => (
  <div className={`space-y-1 border-l-2 ${props.accentClass} pl-3 lg:space-y-2 lg:pl-6`}>
    <h3 className="font-serif text-xl font-medium text-foreground/90 text-balance lg:text-3xl">
      {props.title}
    </h3>
    <p className="text-xs text-muted-foreground lg:text-sm">{props.subtitle}</p>
  </div>
);

const LaneCardStack = (props: Readonly<BlindspotLaneCardsProps>): ReactElement => (
  <div className="flex flex-col space-y-3 lg:space-y-8">
    <BlindspotLaneCards
      cards={props.cards}
      emptyLabel={props.emptyLabel}
      expanded={props.expanded}
      onExpand={props.onExpand}
      onOpen={props.onOpen}
      poleLabels={props.poleLabels}
    />
  </div>
);

const BlindspotLaneSection = (props: Readonly<BlindspotLaneSectionProps>): ReactElement => {
  const { expandedLanes, laneId, laneMap, onExpandLane, onOpenCard, poleLabels } = props;
  const handleExpand = useCallback(() => {
    onExpandLane(laneId);
  }, [laneId, onExpandLane]);
  const cards = laneMap.get(laneId) ?? EMPTY_BLINDSPOT_CARDS;
  return (
    <motion.section
      initial={LANE_INITIAL}
      animate={LANE_ANIMATE}
      transition={LANE_TRANSITION}
      className="flex flex-col space-y-3 lg:space-y-8"
    >
      <LaneHeader
        accentClass={props.accentClass}
        subtitle={props.subtitle}
        title={props.title}
      />
      <LaneCardStack
        cards={cards}
        emptyLabel={props.emptyLabel}
        expanded={expandedLanes[laneId] ?? false}
        onExpand={handleExpand}
        onOpen={onOpenCard}
        poleLabels={poleLabels}
      />
    </motion.section>
  );
};

const LANE_ACCENTS = {
  pole_a: "border-bias-left/50",
  pole_b: "border-bias-right/50",
  shared: "border-bias-center/50",
} as const;
const LANE_ORDER = ["pole_a", "shared", "pole_b"] as const;

const BlindspotLaneSections = (props: Readonly<BlindspotLaneSectionsProps>): ReactElement => {
  const { expandedLanes, laneMap, lanes, onExpandLane, onOpenCard, poleLabels } = props;
  const laneById = new Map<string, ReadonlyBlindspotLane>(lanes.map((lane) => [lane.id, lane]));
  return (
    <div className="grid gap-7 xl:grid-cols-3 xl:gap-12">
      {LANE_ORDER.map((laneId) => (
        <BlindspotLaneSection
          key={laneId}
          accentClass={LANE_ACCENTS[laneId]}
          emptyLabel="No stories in this lane for the selected window"
          expandedLanes={expandedLanes}
          laneId={laneId}
          laneMap={laneMap}
          onExpandLane={onExpandLane}
          onOpenCard={onOpenCard}
          poleLabels={poleLabels}
          subtitle={laneById.get(laneId)?.description ?? ""}
          title={laneById.get(laneId)?.label ?? ""}
        />
      ))}
    </div>
  );
};

const MobileLaneGrid = (
  props: Readonly<{
    cards: readonly ReadonlyBlindspotCard[];
    onOpen: (card: ReadonlyBlindspotCard) => void;
    poleLabels: BlindspotLaneSectionsProps["poleLabels"];
  }>,
): ReactElement => (
  <div className="grid grid-cols-2 gap-2 lg:hidden">
    {props.cards.map((card) => (
      <MobileBlindspotTile
        key={card.cluster_id}
        card={card}
        laneId={card.lane}
        poleLabels={props.poleLabels}
        onOpen={props.onOpen}
      />
    ))}
  </div>
);

const DesktopLaneStories = (
  props: Readonly<{
    leadCard: ReadonlyBlindspotCard;
    listCards: readonly ReadonlyBlindspotCard[];
    onOpen: (card: ReadonlyBlindspotCard) => void;
    poleLabels: BlindspotLaneSectionsProps["poleLabels"];
  }>,
): ReactElement => (
  <div className="hidden lg:flex lg:flex-col lg:space-y-8">
    <LeadStory
      card={props.leadCard}
      laneId={props.leadCard.lane}
      poleLabels={props.poleLabels}
      onOpen={props.onOpen}
    />
    <div className="flex flex-col gap-3">
      {props.listCards.map((card) => (
        <StoryRow
          key={card.cluster_id}
          card={card}
          poleLabels={props.poleLabels}
          onOpen={props.onOpen}
        />
      ))}
    </div>
  </div>
);

const ShowMoreButton = (
  props: Readonly<{ hiddenCount: number; onClick: () => void }>,
): ReactElement => (
  <Button
    type="button"
    variant="outline"
    onClick={props.onClick}
    className="w-full rounded-xl border-white/10 bg-white/[0.02] py-6 text-xs font-mono uppercase tracking-widest text-muted-foreground"
  >
    Show {props.hiddenCount} more blindspots
  </Button>
);

const BlindspotLaneCards = (props: Readonly<BlindspotLaneCardsProps>): ReactElement => {
  const leadCard = props.cards[0];
  const visibleCount = getVisibleCount(props.expanded, props.cards.length);
  const listCards = props.cards.slice(1, visibleCount);
  const hiddenCount = Math.max(props.cards.length - visibleCount, 0);
  if (leadCard === undefined) {
    return (
      <div className="rounded-2xl bg-white/[0.01] py-12 text-center text-xs font-mono text-muted-foreground/20">
        {props.emptyLabel}
      </div>
    );
  }
  return (
    <>
      <MobileLaneGrid
        cards={props.cards.slice(0, visibleCount)}
        onOpen={props.onOpen}
        poleLabels={props.poleLabels}
      />
      <DesktopLaneStories
        leadCard={leadCard}
        listCards={listCards}
        onOpen={props.onOpen}
        poleLabels={props.poleLabels}
      />
      {hiddenCount > 0 && <ShowMoreButton hiddenCount={hiddenCount} onClick={props.onExpand} />}
    </>
  );
};

export { BlindspotLaneSections };
