export type GraphViewProps = {
  windowId: string | null;
  onOpenInConfig: (id: string) => void;
  onAskAgent: (prompt: string) => void;
};

export function GraphView({
  windowId: _windowId,
  onOpenInConfig: _onOpenInConfig,
  onAskAgent: _onAskAgent,
}: GraphViewProps) {
  return (
    <section
      className="graph-view-slot"
      data-testid="graph-view-slot"
      aria-hidden="true"
      hidden
    />
  );
}