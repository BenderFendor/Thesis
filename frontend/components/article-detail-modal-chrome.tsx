"use client";

import { BookOpen, ChevronLeft, ChevronRight, Maximize2, Minimize2, X } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import Link from "next/link";
import type { NewsArticle } from "../lib/article-detail-modal-data";
import type { RefObject } from "react";
import { formatArticleDate } from "@/lib/date-formatters";
import { isUsableImage } from "@/lib/article-image";
import { motion } from "framer-motion";
import { useCallback, useMemo } from "react";
import { ModalHeroSourceLinks, ModalHeroVisual } from "./article-detail-modal-hero-parts";

type ArticleNavigationDirection = "prev" | "next";

type ModalHeroDetailsProps = Readonly<{
  article: NewsArticle;
  layoutIdPrefix?: string;
  reporterName: string;
  onOpenSourceWiki: () => void;
  onOpenReporterWiki: () => void;
  onClose: () => void;
  isExpanded: boolean;
}>;

type NavigationClickEvent = Readonly<{
  currentTarget: Readonly<{ dataset: Readonly<{ direction?: string }> }>;
}>;

type PropagationClickEvent = Readonly<{ stopPropagation: () => void }>;

const EMPTY_COUNT = 0,
  MAX_AUTHOR_NAMES = 2,
  ModalArticleNavigation = ({
    onNavigate,
    onArticleNavigate,
  }: Readonly<{
    onNavigate?: (direction: ArticleNavigationDirection) => void;
    onArticleNavigate: (direction: ArticleNavigationDirection) => void;
  }>) => {
    const handleNavigationClick = useCallback(
      (event: NavigationClickEvent): void => {
        const { direction } = event.currentTarget.dataset;
        if (direction === "prev" || direction === "next") {
          onArticleNavigate(direction);
        }
      },
      [onArticleNavigate],
    );
    if (onNavigate === undefined) {
      return <div className="flex-1" />;
    }
    return (
      <div className="flex flex-1 items-center gap-1 md:gap-2">
        <Button
          variant="ghost"
          size="sm"
          onClick={handleNavigationClick}
          data-direction="prev"
          className="pointer-events-auto h-11 w-11 rounded-full border-0 bg-black/45 backdrop-blur-md px-0 text-xs uppercase tracking-wider text-foreground transition-all duration-300 ease-out hover:bg-card active:scale-95 md:h-8 md:w-auto md:rounded-md md:border md:border-border/40 md:bg-card/60 md:px-4"
          title="Previous (ArrowLeft)"
          aria-label="Previous article"
        >
          <ChevronLeft aria-hidden className="h-5 w-5 md:hidden" />
          <span className="max-md:sr-only">Prev</span>
        </Button>
        <Button
          variant="ghost"
          size="sm"
          onClick={handleNavigationClick}
          data-direction="next"
          className="pointer-events-auto h-11 w-11 rounded-full border-0 bg-black/45 backdrop-blur-md px-0 text-xs uppercase tracking-wider text-foreground transition-all duration-300 ease-out hover:bg-card active:scale-95 md:h-8 md:w-auto md:rounded-md md:border md:border-border/40 md:bg-card/60 md:px-4"
          title="Next (ArrowRight)"
          aria-label="Next article"
        >
          <ChevronRight aria-hidden className="h-5 w-5 md:hidden" />
          <span className="max-md:sr-only">Next</span>
        </Button>
      </div>
    );
  },
  ModalExpandIcon = ({ isExpanded }: Readonly<{ isExpanded: boolean }>) => {
    if (isExpanded) {
      return <Minimize2 className="h-4 w-4" />;
    }
    return <Maximize2 className="h-4 w-4" />;
  },
  ModalHeaderClose = ({ onClose }: Readonly<{ onClose: () => void }>) => (
    <div className="flex flex-1 items-center justify-end">
      <Button
        variant="ghost"
        size="icon"
        onClick={onClose}
        aria-label="Close article"
        className="pointer-events-auto h-11 w-11 rounded-full border-0 bg-black/45 backdrop-blur-md text-foreground transition-all duration-300 ease-out hover:bg-card active:scale-95 md:h-9 md:w-9 md:rounded-md md:border md:border-border/40 md:bg-card/60"
      >
        <X className="h-4 w-4" />
      </Button>
    </div>
  ),
  // On phones the controls float over the hero as round buttons, and a thin gold line shows
  // reading progress; from md up they are a solid bar.
  ModalHeaderControls = ({
    onNavigate,
    onArticleNavigate,
    isExpanded,
    onToggleExpanded,
    onClose,
    progress,
  }: Readonly<{
    onNavigate?: (direction: ArticleNavigationDirection) => void;
    onArticleNavigate: (direction: ArticleNavigationDirection) => void;
    isExpanded: boolean;
    onToggleExpanded: () => void;
    onClose: () => void;
    progress: number;
  }>) => (
    <div className="pointer-events-none absolute inset-x-0 top-0 z-20 flex items-center justify-between gap-2 bg-gradient-to-b from-black/55 to-transparent px-3 pb-6 pt-[calc(0.5rem+var(--safe-top))] md:pointer-events-auto md:sticky md:border-b md:border-border/40 md:bg-background/75 md:bg-none md:p-4 md:backdrop-blur-xl">
      <ModalPhoneProgress progress={progress} />
      <ModalArticleNavigation onNavigate={onNavigate} onArticleNavigate={onArticleNavigate} />
      <ModalHeaderExpand isExpanded={isExpanded} onToggleExpanded={onToggleExpanded} />
      <ModalHeaderClose onClose={onClose} />
    </div>
  ),
  ModalHeaderExpand = ({
    isExpanded,
    onToggleExpanded,
  }: Readonly<{ isExpanded: boolean; onToggleExpanded: () => void }>) => (
    <div className="flex flex-1 items-center justify-center max-md:hidden">
      <Button
        variant="ghost"
        size="icon"
        onClick={onToggleExpanded}
        aria-label={getExpandLabel(isExpanded)}
        className="pointer-events-auto h-11 w-11 rounded-full border-0 bg-black/45 backdrop-blur-md text-foreground transition-all duration-300 ease-out hover:bg-card active:scale-95 md:h-9 md:w-9 md:rounded-md md:border md:border-border/40 md:bg-card/60"
      >
        <ModalExpandIcon isExpanded={isExpanded} />
      </Button>
    </div>
  ),
  ModalHero = ({
    article,
    isExpanded,
    layoutIdPrefix,
    reporterName,
    onOpenSourceWiki,
    onOpenReporterWiki,
    onClose,
  }: ModalHeroDetailsProps) => {
    const heroImage = getHeroImage(article.image);
    return (
      <div className={getModalHeroClassName(isExpanded, heroImage !== undefined)}>
        <ModalHeroVisual image={heroImage} />
        <ModalHeroContent
          article={article}
          isExpanded={isExpanded}
          layoutIdPrefix={layoutIdPrefix}
          reporterName={reporterName}
          onOpenSourceWiki={onOpenSourceWiki}
          onOpenReporterWiki={onOpenReporterWiki}
          onClose={onClose}
        />
      </div>
    );
  },
  ModalHeroAuthors = ({
    article,
    reporterName,
  }: Readonly<{ article: NewsArticle; reporterName: string }>) => {
    if (
      reporterName !== "" ||
      article.authors === undefined ||
      article.authors.length === EMPTY_COUNT
    ) {
      return false;
    }
    return (
      <span className="inline-flex items-center gap-3 max-md:basis-full">
        <span className="max-md:hidden">•</span>
        <span className="text-xs text-foreground/80">
          {article.authors.slice(EMPTY_COUNT, MAX_AUTHOR_NAMES).join(", ")}
        </span>
      </span>
    );
  },
  ModalHeroBadges = ({ article }: Readonly<{ article: NewsArticle }>) => (
    <div className="mb-4 flex flex-wrap items-center gap-2 md:mb-6 md:gap-3">
      <Badge className={getCredibilityColor(article.credibility)}>
        {article.credibility.toUpperCase()} CREDIBILITY
      </Badge>
      <Badge className={getBiasColor(article.bias)}>{article.bias.toUpperCase()} BIAS</Badge>
      <ModalHeroCategory category={article.category} />
    </div>
  ),
  ModalHeroCategory = ({ category }: Readonly<{ category?: string }>) => {
    if (category === undefined || category === "") {
      return false;
    }
    return (
      <Badge variant="outline" className="text-xs uppercase">
        {category}
      </Badge>
    );
  },
  ModalHeroContent = (props: ModalHeroDetailsProps) => (
    <div className="relative flex min-h-[60dvh] flex-col justify-end pt-24 md:absolute md:inset-0 md:min-h-0 md:pt-0">
      <ModalHeroDetails
        article={props.article}
        isExpanded={props.isExpanded}
        layoutIdPrefix={props.layoutIdPrefix}
        reporterName={props.reporterName}
        onOpenSourceWiki={props.onOpenSourceWiki}
        onOpenReporterWiki={props.onOpenReporterWiki}
        onClose={props.onClose}
      />
    </div>
  ),
  ModalHeroDetails = ({
    article,
    isExpanded,
    layoutIdPrefix,
    reporterName,
    onOpenSourceWiki,
    onOpenReporterWiki,
    onClose,
  }: ModalHeroDetailsProps) => (
    <div className="mx-auto w-full max-w-6xl px-5 pb-2 md:px-8 md:pb-12">
      <ModalHeroBadges article={article} />
      <motion.h1
        layoutId={getModalHeroLayoutId(layoutIdPrefix, article.id, "title")}
        className={getModalHeroTitleClassName(isExpanded)}
      >
        {article.title}
      </motion.h1>
      <ModalHeroMeta
        article={article}
        reporterName={reporterName}
        onOpenSourceWiki={onOpenSourceWiki}
        onOpenReporterWiki={onOpenReporterWiki}
        onClose={onClose}
      />
    </div>
  ),
  ModalHeroMeta = ({
    article,
    reporterName,
    onOpenSourceWiki,
    onOpenReporterWiki,
    onClose,
  }: Readonly<{
    article: NewsArticle;
    reporterName: string;
    onOpenSourceWiki: () => void;
    onOpenReporterWiki: () => void;
    onClose: () => void;
  }>) => (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted-foreground max-md:flex-col max-md:items-start max-md:gap-y-2 max-md:font-mono max-md:text-xs max-md:uppercase max-md:tracking-wider">
      <span className="inline-flex items-center gap-3 max-md:basis-full">
        <ModalHeroSourceLinks
          article={article}
          onOpenSourceWiki={onOpenSourceWiki}
          onClose={onClose}
        />
      </span>
      <ModalHeroReporter
        reporterName={reporterName}
        onOpenReporterWiki={onOpenReporterWiki}
        onClose={onClose}
      />
      <ModalHeroAuthors article={article} reporterName={reporterName} />
      <span className="inline-flex flex-wrap items-center gap-x-3 gap-y-1">
        <span className="max-md:hidden">•</span>
        <span>{formatArticleDate(article.publishedAt)}</span>
        <span>•</span>
        <span>{article.country}</span>
        <ModalHeroTranslation article={article} />
      </span>
    </div>
  ),
  ModalHeroReporter = ({
    reporterName,
    onOpenReporterWiki,
    onClose,
  }: Readonly<{
    reporterName: string;
    onOpenReporterWiki: () => void;
    onClose: () => void;
  }>) => {
    const handleCloseLinkClick = useCallback(
        (event: PropagationClickEvent): void => {
          event.stopPropagation();
          onClose();
        },
        [onClose],
      ),
      handleReporterClick = useCallback(
        (event: PropagationClickEvent): void => {
          event.stopPropagation();
          onOpenReporterWiki();
        },
        [onOpenReporterWiki],
      );
    if (reporterName === "") {
      return false;
    }
    return (
      <span className="inline-flex items-center gap-3 max-md:basis-full">
        <span className="max-md:hidden">•</span>
        <button
          type="button"
          className="transition-colors hover:text-primary hover:underline max-md:-my-3 max-md:py-3 max-md:text-left max-md:uppercase"
          onClick={handleReporterClick}
          title="Open reporter wiki preview"
        >
          Reporter: {reporterName}
        </button>
        <Link
          href={`/wiki/reporters?search=${encodeURIComponent(reporterName)}`}
          className="text-muted-foreground transition-colors hover:text-primary max-md:-m-3.5 max-md:p-3.5"
          onClick={handleCloseLinkClick}
          title="Search reporter in wiki"
          aria-label="Search reporter in wiki"
        >
          <BookOpen className="h-3.5 w-3.5" />
        </Link>
      </span>
    );
  },
  ModalHeroTranslation = ({ article }: Readonly<{ article: NewsArticle }>) => {
    if (!article.translated) {
      return false;
    }
    return (
      <>
        <span>•</span>
        <Badge variant="outline" className="text-xs">
          Translated from {article.originalLanguage.toUpperCase()}
        </Badge>
      </>
    );
  },
  ModalPhoneProgress = ({ progress }: Readonly<{ progress: number }>) => {
    const style = useMemo(() => ({ transform: `scaleX(${progress})` }), [progress]);
    return (
      <div aria-hidden className="absolute inset-x-0 top-0 h-0.5 md:hidden">
        <div className="h-full origin-left bg-primary transition-transform duration-150" style={style} />
      </div>
    );
  },
  ModalProgressRail = ({
    trackRef,
    progress,
  }: Readonly<{
    trackRef: Readonly<RefObject<HTMLDivElement | null>>;
    progress: number;
  }>) => {
    const progressStyle = getProgressStyle(progress);
    return (
      <div
        ref={trackRef}
        role="scrollbar"
        aria-label="Article reading progress"
        aria-controls="article-detail-scroll-region"
        aria-valuemin={0}
        aria-valuemax={PROGRESS_MAX}
        aria-valuenow={Math.round(progress * PROGRESS_MAX)}
        className="absolute inset-y-24 right-2 z-10 hidden w-3 cursor-row-resize rounded-full bg-white/5 lg:block"
      >
        <div
          className="pointer-events-none w-full rounded-full bg-primary/80 transition-[height] duration-150"
          style={progressStyle}
        />
      </div>
    );
  },
  ModalSummaryQuote = ({
    summary,
    isExpanded,
  }: Readonly<{ summary: string; isExpanded: boolean }>) => (
    <div className={getSummaryClassName(isExpanded)}>
      <p
        className={`text-foreground/75 leading-normal md:text-foreground/80 md:leading-relaxed md:italic ${getSummaryTextClassName(isExpanded)}`}
      >
        {summary}
      </p>
    </div>
  ),
  PROGRESS_MAX = 100,
  PROGRESS_MINIMUM_HEIGHT = 8,
  getBiasColor = (bias: string): string => {
    switch (bias) {
      case "left": {
        return "bg-blue-500/20 text-blue-400 border-blue-500/30";
      }
      case "center": {
        return "bg-muted/20 text-muted-foreground border-border/30";
      }
      case "right": {
        return "bg-status-error/20 text-status-error border-status-error/30";
      }
      default: {
        return "bg-muted/20 text-muted-foreground border-border/30";
      }
    }
  },
  getCredibilityColor = (credibility: string): string => {
    switch (credibility) {
      case "high": {
        return "bg-primary/15 text-primary border-primary/30";
      }
      case "medium": {
        return "bg-status-warn/20 text-status-warn border-status-warn/30";
      }
      case "low": {
        return "bg-status-error/20 text-status-error border-status-error/30";
      }
      default: {
        return "bg-muted/20 text-muted-foreground border-border/30";
      }
    }
  },
  getExpandLabel = (isExpanded: boolean): string => {
    if (isExpanded) {
      return "Collapse article view";
    }
    return "Expand article view";
  },
  getHeroImage = (src?: string): string | undefined => {
    if (isUsableImage(src)) {
      return src;
    }
    return void 0;
  },
  getModalHeroClassName = (isExpanded: boolean, hasImage: boolean): string => {
    const classes = ["relative", "overflow-hidden"];
    if (isExpanded) {
      classes.push("md:min-h-96 md:h-[60vh]");
    }
    if (!isExpanded) {
      classes.push("md:h-56");
    }
    if (hasImage) {
      classes.push("bg-card");
    }
    if (!hasImage) {
      classes.push("editorial-modal-fallback");
    }
    return classes.join(" ");
  },
  getModalHeroLayoutId = (
    layoutIdPrefix: string | undefined,
    articleId: number,
    suffix: string,
  ): string | undefined => {
    if (layoutIdPrefix === undefined) {
      return void 0;
    }
    return `${layoutIdPrefix}-${suffix}-${articleId}`;
  },
  getModalHeroTitleClassName = (isExpanded: boolean): string => {
    if (isExpanded) {
      return "mb-5 font-serif text-[2.125rem] leading-[1.08] text-foreground text-balance md:mb-6 md:text-6xl md:leading-tight";
    }
    return "mb-5 font-serif text-[2rem] leading-[1.1] text-foreground text-balance md:mb-6 md:text-4xl md:leading-tight";
  },
  getProgressStyle = (progress: number) => ({
    height: `${Math.max(progress * PROGRESS_MAX, PROGRESS_MINIMUM_HEIGHT)}%`,
  }),
  getSummaryClassName = (isExpanded: boolean): string => {
    if (isExpanded) {
      return "mb-8 md:mb-12 md:border-l-4 md:border-primary md:bg-card/50 md:px-6 md:py-4";
    }
    // Phones: a plain lead paragraph, the first thing read after the headline.
    return "mb-8 md:border-l-4 md:border-primary md:bg-card/50 md:px-5 md:py-4";
  },
  getSummaryTextClassName = (isExpanded: boolean): string => {
    if (isExpanded) {
      return "text-xl md:text-2xl";
    }
    return "text-[1.1875rem] md:text-lg";
  };

export { ModalHeaderControls, ModalHero, ModalProgressRail, ModalSummaryQuote };

export { ModalArticleReader } from "./article-detail-modal-reader";
