"use client";

import { useCallback } from "react";
import type { ReactElement } from "react";
import { Content, Description, Overlay, Portal, Root, Title } from "@radix-ui/react-dialog";

import { useBackToClose } from "@/hooks/use-back-to-close";

type SheetChildren = Readonly<ReactElement> | readonly Readonly<ReactElement>[];

interface SheetTextProps {
  readonly description: string;
  readonly title: string;
}

interface SheetPanelProps extends SheetTextProps {
  readonly children: SheetChildren;
}

interface BottomSheetProps extends SheetPanelProps {
  readonly onOpenChange: (open: boolean) => void;
  readonly open: boolean;
}

const SheetHeading = ({ description, title }: Readonly<SheetTextProps>) => (
  <div className="px-5 pb-2 pt-4">
    <Title className="font-serif text-2xl text-foreground">{title}</Title>
    <Description className="mt-1 text-sm text-muted-foreground">{description}</Description>
  </div>
);

/**
 * Focus the panel itself when the sheet opens, as native sheets do: no row looks selected
 * and a screen reader starts at the title. Focus stays trapped inside the sheet.
 * @param {Event} event Radix's open auto-focus event, dispatched on the panel.
 */
const focusPanel = (event: Readonly<Event>): void => {
  event.preventDefault();
  if (event.currentTarget instanceof HTMLElement) {
    event.currentTarget.focus();
  }
};

const SheetPanel = ({ children, description, title }: Readonly<SheetPanelProps>) => (
  <Content onOpenAutoFocus={focusPanel} tabIndex={-1} className="fixed inset-x-0 bottom-0 z-[60] mx-auto flex max-h-[85dvh] max-w-lg flex-col rounded-t-3xl border-t border-white/10 bg-[var(--news-bg-secondary)] pb-[var(--safe-bottom)] shadow-2xl outline-none data-[state=closed]:animate-out data-[state=closed]:slide-out-to-bottom data-[state=open]:animate-in data-[state=open]:slide-in-from-bottom">
    <div aria-hidden className="mx-auto mt-2.5 h-1 w-10 shrink-0 rounded-full bg-white/20" />
    <SheetHeading description={description} title={title} />
    <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-3 pb-4 pt-1">{children}</div>
  </Content>
);

/**
 * A panel that slides up from the bottom edge, as phone apps show menus and filters: a grab
 * handle, a title, a one-line description and content that scrolls inside 85% of the screen.
 * The dialog traps focus; Escape, a tap on the dimmed page and the phone's Back gesture close it.
 * @param {Readonly<BottomSheetProps>} props Open state, its setter, the title, description and content.
 * @returns {ReactElement} The sheet, rendered in a portal while open.
 */
const BottomSheet = (props: Readonly<BottomSheetProps>): ReactElement => {
  const handleOpenChange = props.onOpenChange;
  const handleClose = useCallback(() => {
    handleOpenChange(false);
  }, [handleOpenChange]);
  useBackToClose(props.open, handleClose);
  return (
    <Root onOpenChange={handleOpenChange} open={props.open}>
      <Portal>
        <Overlay className="fixed inset-0 z-[60] bg-black/60 data-[state=closed]:animate-out data-[state=closed]:fade-out-0 data-[state=open]:animate-in data-[state=open]:fade-in-0" />
        <SheetPanel description={props.description} title={props.title}>
          {props.children}
        </SheetPanel>
      </Portal>
    </Root>
  );
};

export { BottomSheet, type SheetChildren };
