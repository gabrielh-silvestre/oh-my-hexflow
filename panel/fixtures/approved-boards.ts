import { fixtureRecords, type FixtureId } from "./panel-ui-refinement.ts";

export type BoardId =
  | "ApDesktopReq"
  | "ApDesktopAgent"
  | "ApDesktopClosed"
  | "ApPaper"
  | "ApPhoneList"
  | "ApPhoneReq"
  | "ApPhoneAgent"
  | "ApPhoneDetail"
  | "ApGraphDark"
  | "ApGraphPaper";

export type BoardTabStorage = {
  "omhl.panel.leftTab": "request" | "agent" | null;
  "omhl.panel.rightTab": "summary" | "values" | "timeline" | null;
};

export type BoardState = {
  view: "list" | "graph";
  selectedId: string | null;
  leftOpen: boolean;
  leftTab: "request" | "agent";
  detailOpen: boolean;
  rightTab: "summary" | "values" | "timeline";
  sheet: "request" | "agent" | "detail" | null;
  vision: "trail" | "panorama" | null;
  trailRoot: string | null;
  trailLens: "chrono" | "retro" | null;
  filter: "all" | "empty";
};

export type BoardAction =
  | { type: "openList" }
  | { type: "selectRecord"; recordId: string }
  | { type: "setLeftPanel"; open: boolean }
  | { type: "setLeftTab"; tab: "request" | "agent" }
  | { type: "setDetailPanel"; open: boolean }
  | { type: "setSheet"; sheet: BoardState["sheet"] }
  | { type: "openGraph"; vision: "trail" | "panorama"; rootId: string | null }
  | { type: "setTrailLens"; lens: "chrono" | "retro" }
  | { type: "activateNode"; recordId: string };

export type BoardFixture = {
  id: BoardId;
  theme: "dark" | "light";
  viewport: { width: number; height: number };
  referenceViewport: { width: number; height: number };
  profileId: FixtureId;
  tabStorage: BoardTabStorage;
  initialState: BoardState;
  openingSequence: readonly BoardAction[];
};

const DESKTOP_VIEWPORT = { width: 1920, height: 1080 };
const DESKTOP_REF_VIEWPORT = { width: 1440, height: 900 };
const PHONE_VIEWPORT = { width: 390, height: 844 };

const CLEAR_TABS: BoardTabStorage = {
  "omhl.panel.leftTab": null,
  "omhl.panel.rightTab": null,
};

const AGENT_TAB_STORAGE: BoardTabStorage = {
  "omhl.panel.leftTab": "agent",
  "omhl.panel.rightTab": null,
};

export const approvedBoards: readonly BoardFixture[] = [
  {
    id: "ApDesktopReq",
    theme: "dark",
    viewport: DESKTOP_VIEWPORT,
    referenceViewport: DESKTOP_REF_VIEWPORT,
    profileId: "approved-list",
    tabStorage: CLEAR_TABS,
    initialState: {
      view: "list",
      selectedId: fixtureRecords.listSelection,
      leftOpen: true,
      leftTab: "request",
      detailOpen: true,
      rightTab: "summary",
      sheet: null,
      vision: null,
      trailRoot: null,
      trailLens: null,
      filter: "all",
    },
    openingSequence: [
      { type: "openList" },
      { type: "selectRecord", recordId: fixtureRecords.listSelection },
      { type: "setLeftPanel", open: true },
      { type: "setLeftTab", tab: "request" },
      { type: "setDetailPanel", open: true },
    ],
  },
  {
    id: "ApDesktopAgent",
    theme: "dark",
    viewport: DESKTOP_VIEWPORT,
    referenceViewport: DESKTOP_REF_VIEWPORT,
    profileId: "approved-list",
    tabStorage: AGENT_TAB_STORAGE,
    initialState: {
      view: "list",
      selectedId: fixtureRecords.listSelection,
      leftOpen: true,
      leftTab: "agent",
      detailOpen: true,
      rightTab: "summary",
      sheet: null,
      vision: null,
      trailRoot: null,
      trailLens: null,
      filter: "all",
    },
    openingSequence: [
      { type: "openList" },
      { type: "selectRecord", recordId: fixtureRecords.listSelection },
      { type: "setLeftPanel", open: true },
      { type: "setLeftTab", tab: "agent" },
      { type: "setDetailPanel", open: true },
    ],
  },
  {
    id: "ApDesktopClosed",
    theme: "dark",
    viewport: DESKTOP_VIEWPORT,
    referenceViewport: DESKTOP_REF_VIEWPORT,
    profileId: "approved-list",
    tabStorage: CLEAR_TABS,
    initialState: {
      view: "list",
      selectedId: fixtureRecords.listSelection,
      leftOpen: false,
      leftTab: "request",
      detailOpen: false,
      rightTab: "summary",
      sheet: null,
      vision: null,
      trailRoot: null,
      trailLens: null,
      filter: "all",
    },
    openingSequence: [
      { type: "openList" },
      { type: "selectRecord", recordId: fixtureRecords.listSelection },
      { type: "setLeftPanel", open: false },
      { type: "setDetailPanel", open: false },
    ],
  },
  {
    id: "ApPaper",
    theme: "light",
    viewport: DESKTOP_VIEWPORT,
    referenceViewport: DESKTOP_REF_VIEWPORT,
    profileId: "approved-list",
    tabStorage: AGENT_TAB_STORAGE,
    initialState: {
      view: "list",
      selectedId: fixtureRecords.listSelection,
      leftOpen: true,
      leftTab: "agent",
      detailOpen: true,
      rightTab: "summary",
      sheet: null,
      vision: null,
      trailRoot: null,
      trailLens: null,
      filter: "all",
    },
    openingSequence: [
      { type: "openList" },
      { type: "selectRecord", recordId: fixtureRecords.listSelection },
      { type: "setLeftPanel", open: true },
      { type: "setLeftTab", tab: "agent" },
      { type: "setDetailPanel", open: true },
    ],
  },
  {
    id: "ApPhoneList",
    theme: "dark",
    viewport: PHONE_VIEWPORT,
    referenceViewport: PHONE_VIEWPORT,
    profileId: "approved-list",
    tabStorage: CLEAR_TABS,
    initialState: {
      view: "list",
      selectedId: fixtureRecords.listSelection,
      leftOpen: false,
      leftTab: "request",
      detailOpen: false,
      rightTab: "summary",
      sheet: null,
      vision: null,
      trailRoot: null,
      trailLens: null,
      filter: "all",
    },
    openingSequence: [
      { type: "selectRecord", recordId: fixtureRecords.listSelection },
      { type: "openList" },
      { type: "setSheet", sheet: null },
    ],
  },
  {
    id: "ApPhoneReq",
    theme: "dark",
    viewport: PHONE_VIEWPORT,
    referenceViewport: PHONE_VIEWPORT,
    profileId: "approved-list",
    tabStorage: CLEAR_TABS,
    initialState: {
      view: "list",
      selectedId: fixtureRecords.listSelection,
      leftOpen: false,
      leftTab: "request",
      detailOpen: false,
      rightTab: "summary",
      sheet: "request",
      vision: null,
      trailRoot: null,
      trailLens: null,
      filter: "all",
    },
    openingSequence: [
      { type: "selectRecord", recordId: fixtureRecords.listSelection },
      { type: "setSheet", sheet: "request" },
    ],
  },
  {
    id: "ApPhoneAgent",
    theme: "dark",
    viewport: PHONE_VIEWPORT,
    referenceViewport: PHONE_VIEWPORT,
    profileId: "approved-list",
    tabStorage: CLEAR_TABS,
    initialState: {
      view: "list",
      selectedId: fixtureRecords.listSelection,
      leftOpen: false,
      leftTab: "agent",
      detailOpen: false,
      rightTab: "summary",
      sheet: "agent",
      vision: null,
      trailRoot: null,
      trailLens: null,
      filter: "all",
    },
    openingSequence: [
      { type: "selectRecord", recordId: fixtureRecords.listSelection },
      { type: "setSheet", sheet: "agent" },
    ],
  },
  {
    id: "ApPhoneDetail",
    theme: "dark",
    viewport: PHONE_VIEWPORT,
    referenceViewport: PHONE_VIEWPORT,
    profileId: "approved-list",
    tabStorage: CLEAR_TABS,
    initialState: {
      view: "list",
      selectedId: fixtureRecords.listSelection,
      leftOpen: false,
      leftTab: "request",
      detailOpen: false,
      rightTab: "summary",
      sheet: "detail",
      vision: null,
      trailRoot: null,
      trailLens: null,
      filter: "all",
    },
    openingSequence: [
      { type: "selectRecord", recordId: fixtureRecords.listSelection },
      { type: "setSheet", sheet: "detail" },
    ],
  },
  {
    id: "ApGraphDark",
    theme: "dark",
    viewport: DESKTOP_VIEWPORT,
    referenceViewport: DESKTOP_REF_VIEWPORT,
    profileId: "trail",
    tabStorage: CLEAR_TABS,
    initialState: {
      view: "graph",
      selectedId: null,
      leftOpen: false,
      leftTab: "request",
      detailOpen: false,
      rightTab: "summary",
      sheet: null,
      vision: "trail",
      trailRoot: fixtureRecords.trailRoot,
      trailLens: "chrono",
      filter: "all",
    },
    openingSequence: [
      { type: "openGraph", vision: "trail", rootId: fixtureRecords.trailRoot },
      { type: "setTrailLens", lens: "chrono" },
      { type: "setLeftPanel", open: false },
      { type: "setDetailPanel", open: false },
    ],
  },
  {
    id: "ApGraphPaper",
    theme: "light",
    viewport: DESKTOP_VIEWPORT,
    referenceViewport: DESKTOP_REF_VIEWPORT,
    profileId: "trail",
    tabStorage: CLEAR_TABS,
    initialState: {
      view: "graph",
      selectedId: null,
      leftOpen: false,
      leftTab: "request",
      detailOpen: false,
      rightTab: "summary",
      sheet: null,
      vision: "trail",
      trailRoot: fixtureRecords.trailRoot,
      trailLens: "chrono",
      filter: "all",
    },
    openingSequence: [
      { type: "openGraph", vision: "trail", rootId: fixtureRecords.trailRoot },
      { type: "setTrailLens", lens: "chrono" },
      { type: "setLeftPanel", open: false },
      { type: "setDetailPanel", open: false },
    ],
  },
];
