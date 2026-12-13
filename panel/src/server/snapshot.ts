import type {
  CitationIndex,
  GraphProjection,
  PanelConfig,
} from "../../web/src/state/types.ts";

export type RetainedCopy = { tmpDir: string; copyPath: string };

export type ServerSnapshot = {
  readonly identity?: object;
  config: PanelConfig;
  shownSeq: number | null;
  retainedCopy: RetainedCopy | null;
  graphProjection: GraphProjection;
  citationIndex: CitationIndex;
};
