"use client";

import { ChevronLeft, Loader2 } from "lucide-react";
import Link from "next/link";
import { GlobalNavigation } from "@/components/global-navigation";
import type { ErrorStateProps, PageShellProps } from "./organization-wiki-view-types";
import { ATLAS_HREF, getErrorMessage } from "./organization-wiki-view-types";

const AmbientBackground = () => (
  <div className="fixed inset-0 pointer-events-none bg-[radial-gradient(ellipse_at_top_right,_var(--tw-gradient-stops))] from-primary/10 via-background to-background z-[-1]" />
);
const AtlasBackLink = () => (
  <Link
    href={ATLAS_HREF}
    className="inline-flex items-center gap-2 text-sm text-muted-foreground hover:text-foreground transition-colors"
  >
    <ChevronLeft className="h-4 w-4" />
    Back to Intelligence Atlas
  </Link>
);
const OrganizationPageShell = ({ children, contentClassName }: Readonly<PageShellProps>) => (
  <div className="flex bg-background min-h-screen text-foreground overflow-hidden">
    <GlobalNavigation />
    <div className={contentClassName}>
      <AmbientBackground />
      {children}
    </div>
  </div>
);
const OrganizationErrorState = ({ error }: ErrorStateProps) => (
  <OrganizationPageShell contentClassName="flex-1 p-6 relative z-10 custom-scrollbar">
    <AtlasBackLink />
    <div className="mt-16 text-center text-status-error font-mono text-sm">
      {getErrorMessage(error)}
    </div>
  </OrganizationPageShell>
);
const OrganizationLoadingState = () => (
  <OrganizationPageShell contentClassName="flex-1 flex min-h-screen items-center justify-center relative z-10 custom-scrollbar">
    <Loader2 className="h-6 w-6 animate-spin text-muted-foreground" />
  </OrganizationPageShell>
);

export { AtlasBackLink, OrganizationErrorState, OrganizationLoadingState, OrganizationPageShell };
