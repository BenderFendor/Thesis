/**
 * Phones: a sideways shelf of cards that snaps card by card. Put `data-shelf` on the container
 * so cards can restyle themselves with `[[data-shelf]_&]:max-md:*` variants.
 */
const SHELF_CLASS =
  "max-md:-mx-3 max-md:flex max-md:snap-x max-md:snap-mandatory max-md:scroll-px-3 max-md:gap-3 max-md:overflow-x-auto max-md:px-3 max-md:pb-1 max-md:[scrollbar-width:none] max-md:*:w-40 max-md:*:shrink-0 max-md:*:snap-start";

export { SHELF_CLASS };
