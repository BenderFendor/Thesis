import type { ReactElement } from "react";
import { GlobalNavigation } from "@/components/global-navigation";

interface AppShellProps {
  readonly children: Readonly<ReactElement>;
}

/**
 * Page frame shared by every route: the navigation rail beside one document-scrolled column.
 * @param {AppShellProps} props The page content to frame.
 * @returns {ReactElement} The framed page.
 */
const AppShell = ({ children }: AppShellProps): ReactElement => (
  <div className="flex min-h-dvh bg-background text-foreground">
    <GlobalNavigation />
    <main className="min-w-0 flex-1">{children}</main>
  </div>
);

export { AppShell };
