import type { Item } from "../state/types.ts";

export type RetroIntent = Record<string, unknown> | null;

export type ChangeRequestPanelProps = {
  windowId: string | null;
  selectedItem: Item | null;
  retroIntent: RetroIntent;
  onClearIntent: () => void;
};

export function ChangeRequestPanel({
  windowId: _windowId,
  selectedItem: _selectedItem,
  retroIntent: _retroIntent,
  onClearIntent: _onClearIntent,
}: ChangeRequestPanelProps) {
  return (
    <section
      className="change-request-slot"
      data-testid="change-request-panel-slot"
      aria-hidden="true"
      hidden
    />
  );
}