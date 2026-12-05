import type { ReactElement, ReactNode } from "react";
import type { ReadonlyNewsArticle } from "@/lib/api";
import type { SavedWorkspaceController } from "@/app/saved/use-saved-workspace-controller";
import type { DeepReadonly } from "@/lib/deep-readonly";

interface IconProps {
  readonly "aria-hidden"?: "true";
  readonly className?: string;
}

type IconComponent = (props: IconProps) => ReactNode;

type SavedController = DeepReadonly<SavedWorkspaceController>;
type SavedReadonlyNewsArticle = ReadonlyNewsArticle;

interface ControllerProps {
  readonly controller: SavedController;
}

interface EmptyStateProps {
  readonly description: string;
  readonly icon: IconComponent;
  readonly showBrowseLink?: boolean;
  readonly title: string;
}

/** One article in a Saved list: the row opens the reader; its children are the actions. */
interface SavedArticleRowProps {
  readonly article: SavedReadonlyNewsArticle;
  readonly children: Readonly<ReactElement> | readonly Readonly<ReactElement>[];
  readonly onOpen: (article: SavedReadonlyNewsArticle) => void;
  readonly position?: number;
}

interface ArticleRowProps {
  readonly article: SavedReadonlyNewsArticle;
  readonly controller: SavedController;
}

interface QueueRowProps extends ArticleRowProps {
  readonly position: number;
}

/** A round icon button with a spoken label; pressed when it shows a state that is on. */
interface IconActionProps {
  readonly icon: IconComponent;
  readonly label: string;
  readonly onClick: () => void;
  readonly pressed?: boolean;
  readonly tone?: "like" | "save" | "plain";
}

interface SectionDefinition {
  readonly count: number;
  readonly label: string;
  readonly value: string;
}

export type {
  ArticleRowProps,
  ControllerProps,
  EmptyStateProps,
  IconActionProps,
  QueueRowProps,
  SavedArticleRowProps,
  SavedController,
  SavedReadonlyNewsArticle,
  SectionDefinition,
};
