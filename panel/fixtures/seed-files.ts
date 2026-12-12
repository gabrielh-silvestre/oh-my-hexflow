export const TENANT = "panel-fixture";
export const OTHER_TENANT = "other-tenant";

export const MARKER = `version = 1\ntenant = "${TENANT}"\n`;

export const OTHER_MARKER = `version = 1\ntenant = "${OTHER_TENANT}"\n`;

export const WORKFLOW = `version = 1\n[native]\nchecks = ["checks.ci-green-before-merge"]\n`;

const CHECK_TAIL = `run = ["sh", "-c", "exit 0"]\n[when]\nevent = "before-commit"\n[[expect]]\nexit = 0\noutcome = "passed"\n`;

export const CHECKS = {
  "aligned-check": `blocking = false\nhow = "Always passes"\ntimeout_secs = 30\n${CHECK_TAIL}`,
  "dirty-timeout": `blocking = true\nhow = "Dirty timeout check"\ntimeout_secs = 60\n${CHECK_TAIL}`,
  "after-only": `blocking = false\nhow = "After-only check"\ntimeout_secs = 30\nafter = []\n${CHECK_TAIL}`,
  "after-remove": `blocking = false\nhow = "After-remove check"\ntimeout_secs = 30\nafter = ["checks.aligned-check"]\n${CHECK_TAIL}`,
  "after-timeline": `blocking = false\nhow = "After-timeline check"\ntimeout_secs = 30\nafter = []\n${CHECK_TAIL}`,
  "deleted-orphan": `blocking = false\nhow = "Orphan check"\ntimeout_secs = 30\n${CHECK_TAIL}`,
  "retired-check": `blocking = false\nhow = "Retired check"\ntimeout_secs = 30\n${CHECK_TAIL}`,
} as const;

const AFTER_TIMELINE_V2 = `blocking = false\nhow = "After-timeline check v2"\ntimeout_secs = 45\nafter = ["checks.aligned-check"]\n${CHECK_TAIL}`;
const AFTER_TIMELINE_V3 = `blocking = false\nhow = "After-timeline check v3"\ntimeout_secs = 45\nafter = []\n${CHECK_TAIL}`;
const DIRTY_TIMEOUT_120 = `blocking = true\nhow = "Dirty timeout check"\ntimeout_secs = 120\n${CHECK_TAIL}`;
const DIRTY_TIMEOUT_LOOSENED = `blocking = false\nhow = "Dirty timeout check"\ntimeout_secs = 60\n${CHECK_TAIL}`;
const AFTER_ONLY_WITH_EDGE = `blocking = false\nhow = "After-only check"\ntimeout_secs = 30\nafter = ["checks.aligned-check"]\n${CHECK_TAIL}`;
const AFTER_REMOVE_WITHOUT_EDGE = `blocking = false\nhow = "After-remove check"\ntimeout_secs = 30\n${CHECK_TAIL}`;

export const GUIDELINES = {
  "arch-rule": `kind = "architecture"\ntext = "Keep adapters isolated."\n`,
  "business-rule": `kind = "business"\ntext = "Keep domain terms consistent."\n`,
  "retired-rule": `kind = "business"\ntext = "Legacy rule."\n`,
} as const;

const BUSINESS_RULE_V2 = `kind = "business"\ntext = "Keep domain terms consistent across every module."\n`;

export const OTHER_TENANT_CHECK = `blocking = false\nhow = "Other tenant check"\ntimeout_secs = 30\n${CHECK_TAIL}`;

export const BROKEN_CHECK = `blocking = [invalid`;

export const INITIAL_EXTENSIONS = [
  "checks.after-only",
  "checks.after-remove",
  "checks.after-timeline",
  "checks.aligned-check",
  "checks.deleted-orphan",
  "checks.dirty-timeout",
  "checks.retired-check",
  "guidelines.arch-rule",
  "guidelines.business-rule",
  "guidelines.retired-rule",
];

export const FROZEN_FINAL_DRY_RUN = {
  created: [],
  dry_run: true,
  orphan_relations: [{ from: "checks.after-remove", to: "checks.aligned-check" }],
  orphans: ["checks.deleted-orphan"],
  relations_created: [{ from: "checks.after-only", to: "checks.aligned-check" }],
  revised: ["checks.dirty-timeout"],
  skipped: [{ code: "extension-retired", id: "guidelines.retired-rule" }],
  tenant: TENANT,
  unchanged: [
    "checks.after-only",
    "checks.after-remove",
    "checks.after-timeline",
    "checks.aligned-check",
    "guidelines.arch-rule",
    "guidelines.business-rule",
  ],
  warnings: [],
};

export const DB_ONLY_CHECK_APPEND = {
  key: "fixture-db-only-check",
  items: [
    {
      body: {
        kind: "node",
        id: "checks.db-only-check",
        type: "check",
        data: { blocking: false, how: "DB-only check", when: { vocabulary: "closed", event: "before-commit" } },
      },
    },
  ],
};

export const AFTER_TIMELINE_EDGE = {
  kind: "relation",
  relation_type: "after",
  from: "checks.after-timeline",
  to: "checks.aligned-check",
};

export const PHASE_C_EDITS = {
  "dirty-timeout": DIRTY_TIMEOUT_120,
  "after-only": AFTER_ONLY_WITH_EDGE,
  "after-remove": AFTER_REMOVE_WITHOUT_EDGE,
};

export const LOOSENING_EDITS = {
  "dirty-timeout": DIRTY_TIMEOUT_LOOSENED,
};

export const BUSINESS_RULE_V2_FILE = BUSINESS_RULE_V2;
export const AFTER_TIMELINE_REVISIONS = { 2: AFTER_TIMELINE_V2, 3: AFTER_TIMELINE_V3 };
