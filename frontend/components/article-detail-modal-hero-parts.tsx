"use client";

import { BookOpen } from "lucide-react";
import Link from "next/link";
import { SafeImage } from "@/components/safe-image";
import type { NewsArticle } from "../lib/article-detail-modal-data";
import { useCallback } from "react";
import { sourceWikiHref } from "@/lib/routes";

type PropagationClickEvent = Readonly<{ stopPropagation: () => void }>;

const ModalHeroSourceLinks = ({
  article,
  onOpenSourceWiki,
  onClose,
}: Readonly<{
  article: NewsArticle;
  onOpenSourceWiki: () => void;
  onClose: () => void;
}>) => {
  const handleCloseLinkClick = useCallback(
    (event: PropagationClickEvent): void => {
      event.stopPropagation();
      onClose();
    },
    [onClose],
  );
  const handleSourceClick = useCallback(
    (event: PropagationClickEvent): void => {
      event.stopPropagation();
      onOpenSourceWiki();
    },
    [onOpenSourceWiki],
  );
  return (
    <>
      <button
        type="button"
        onClick={handleSourceClick}
        className="font-medium transition-colors hover:text-primary hover:underline max-md:-my-3 max-md:py-3 max-md:uppercase max-md:text-primary"
      >
        {article.source}
      </button>
      <Link href={sourceWikiHref(article.source)} className="text-muted-foreground transition-colors hover:text-primary max-md:-m-3.5 max-md:p-3.5" onClick={handleCloseLinkClick} title="Open source profile" aria-label="Open source profile"><BookOpen className="h-3.5 w-3.5" /></Link>
    </>
  );
};

const ModalHeroVisual = ({ image }: Readonly<{ image: string | undefined }>) => {
  if (image === undefined) {
    return <div className="editorial-modal-fallback absolute inset-0" />;
  }
  return (
    <>
      <SafeImage
        src={image}
        alt=""
        fill
        sizes="100vw"
        className="h-full w-full object-cover opacity-90 md:opacity-70"
      />
      <div className="absolute inset-0 bg-gradient-to-t from-background via-background/55 to-black/10 md:via-background/80 md:to-transparent" />
    </>
  );
};

export { ModalHeroSourceLinks, ModalHeroVisual };
