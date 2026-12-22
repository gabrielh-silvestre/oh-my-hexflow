import type { CheckItem, GuidelineItem, RetiredGuidelineItem } from '../../contract/snapshot.ts';
import {
  check,
  createTempProject,
  dependsOn,
  expectSnapshotEqual,
  guideline,
  instantBeforeCall,
  retiredRelationsOf,
  type ExpectedSnapshot,
  type JsonObject,
  type Json,
  type RecordSpec,
} from './fixture.ts';
import { readSnapshot } from '../snapshot.ts';

const confirmation = { question: 'Commit only after approval?', answer: 'Yes' };
const guidelineData = (text: string, extra: JsonObject = {}, confirmed = true): Json => ({
  ...(confirmed
    ? {
        confirmed_by: { answer: confirmation.answer, by: 'owner', question: confirmation.question },
      }
    : {}),
  force: 'in-force',
  kind: 'business',
  text,
  ...extra,
});
const checkData = (name: string, event: string): Json => ({
  blocking: true,
  how: `npm run ${name}`,
  when: { event, vocabulary: 'closed' },
});
const checkItem = (
  name: string,
  event: CheckItem['event'],
  afterList: CheckItem['after'] = [],
): CheckItem => ({
  name: `checks.${name}`,
  how: `npm run ${name}`,
  event,
  blocking: true,
  run: null,
  timeoutSecs: null,
  after: afterList,
});
const english: GuidelineItem = {
  name: 'guidelines.code-in-english',
  text: 'Code is in English',
  kind: 'architecture',
  transposition: 'not-transposed',
  confirmation: null,
};
const commitPolicy: GuidelineItem = {
  name: 'guidelines.commit-policy',
  text: 'Ask before committing',
  kind: 'business',
  transposition: 'transposed',
  confirmation,
};
const naming: GuidelineItem = {
  ...commitPolicy,
  name: 'guidelines.naming',
  text: 'Names are neutral',
  transposition: 'partially-transposed',
};
const forcedOut: RetiredGuidelineItem = {
  ...commitPolicy,
  name: 'guidelines.forced-out',
  text: 'Retired by force',
  transposition: 'not-transposed',
  retirement: { reason: null, at: '2026-12-15T10:00:00.123456789Z', successors: [] },
};
const guidelineNames = [english.name, commitPolicy.name, naming.name];
const checkNames = ['checks.format', 'checks.lint', 'checks.typecheck'];

// Both tenants use the same IDs, so a record of the wrong tenant would show in the result.
const overlapping: readonly RecordSpec[] = [
  guideline(
    'alpha',
    naming.name,
    guidelineData(naming.text, { transposition: naming.transposition }),
  ),
  guideline('alpha', 'guidelines.legacy', guidelineData('Superseded long ago')),
  guideline('alpha', 'guidelines.legacy', undefined, true),
  guideline('alpha', commitPolicy.name, guidelineData('Old text', { transposition: 'transposed' })),
  guideline(
    'alpha',
    commitPolicy.name,
    guidelineData(commitPolicy.text, { transposition: 'transposed' }),
  ),
  guideline(
    'alpha',
    'guidelines.forced-out',
    guidelineData('Retired by force', { force: 'retired' }),
  ),
  guideline('alpha', english.name, guidelineData(english.text, { kind: english.kind }, false)),
  check('alpha', 'checks.gone', checkData('gone', 'before-commit')),
  check('alpha', 'checks.gone', undefined, true),
  check('alpha', 'checks.typecheck', checkData('typecheck', 'before-push')),
  dependsOn('alpha', 'checks.typecheck', 'checks.compile', 'native'),
  check('alpha', 'checks.lint', checkData('lint', 'before-commit')),
  dependsOn('alpha', 'checks.lint', 'checks.typecheck'),
  check('alpha', 'checks.format', checkData('format', 'before-commit')),
  guideline('beta', commitPolicy.name, guidelineData('Beta text')),
  check('beta', 'checks.lint', checkData('lint', 'before-commit')),
];
const expectedAlpha: ExpectedSnapshot = {
  tenant: 'alpha',
  guidelines: [english, commitPolicy, naming],
  retiredGuidelines: [forcedOut],
  checks: [
    checkItem('format', 'before-commit'),
    checkItem('lint', 'before-commit', [{ name: 'checks.typecheck', inPanel: true }]),
    checkItem('typecheck', 'before-push', [{ name: 'checks.compile', inPanel: false }]),
  ],
};
const expectedBeta: ExpectedSnapshot = {
  tenant: 'beta',
  guidelines: [{ ...commitPolicy, text: 'Beta text', transposition: 'not-transposed' }],
  retiredGuidelines: [],
  checks: [checkItem('lint', 'before-commit')],
};

// ccc sorts after bbb, but it depends on the last placed check and so comes first.
const push = (name: string): string => `checks.push-${name}`;
const ordered: readonly RecordSpec[] = [
  check('gamma', push('ccc'), checkData('push-ccc', 'before-push')),
  dependsOn('gamma', push('ccc'), push('aaa')),
  check('gamma', push('bbb'), checkData('push-bbb', 'before-push')),
  dependsOn('gamma', push('bbb'), push('root')),
  check('gamma', push('aaa'), checkData('push-aaa', 'before-push')),
  dependsOn('gamma', push('aaa'), push('root')),
  check('gamma', push('root'), checkData('push-root', 'before-push')),
  check('gamma', 'checks.commit', checkData('commit', 'before-commit')),
];
const root = { name: push('root'), inPanel: true };
const expectedOrdered: ExpectedSnapshot = {
  tenant: 'gamma',
  guidelines: [],
  retiredGuidelines: [],
  checks: [
    checkItem('commit', 'before-commit'),
    checkItem('push-root', 'before-push'),
    checkItem('push-aaa', 'before-push', [root]),
    checkItem('push-ccc', 'before-push', [{ name: push('aaa'), inPanel: true }]),
    checkItem('push-bbb', 'before-push', [root]),
  ],
};

describe('readSnapshot projection', () => {
  let project: ReturnType<typeof createTempProject>;

  beforeAll(() => {
    project = createTempProject();
    project.openDatabase().add(overlapping);
  });
  afterAll(() => {
    project.remove();
  });

  function readAlpha(): ReturnType<typeof readSnapshot> {
    return readSnapshot({ tenant: 'alpha', dbPath: project.dbPath });
  }

  it('should return only the records of the requested tenant when IDs overlap', () => {
    const before = instantBeforeCall();

    const snapshot = readAlpha();

    expectSnapshotEqual(snapshot, expectedAlpha, before, new Date().toISOString());
  });

  it('should return the records of the other tenant for the same IDs', () => {
    const before = instantBeforeCall();

    const snapshot = readSnapshot({ tenant: 'beta', dbPath: project.dbPath });

    expectSnapshotEqual(snapshot, expectedBeta, before, new Date().toISOString());
  });

  it('should return the latest revision of a revised record', () => {
    const snapshot = readAlpha();

    expect(snapshot.guidelines).toStrictEqual([english, commitPolicy, naming]);
  });

  it('should omit a record whose latest record is a retirement', () => {
    const snapshot = readAlpha();

    expect(snapshot.guidelines.map((item) => item.name)).toStrictEqual(guidelineNames);
    expect(snapshot.checks.map((item) => item.name)).toStrictEqual(checkNames);
  });

  it('should omit an after relation whose latest record is a retirement', () => {
    const project = createTempProject();
    onTestFinished(() => {
      project.remove();
    });
    const kept = dependsOn('alpha', 'checks.aaa', 'checks.root');
    const retired = dependsOn('alpha', 'checks.bbb', 'checks.root');
    project
      .openDatabase()
      .add([
        check('alpha', 'checks.root', checkData('root', 'before-commit')),
        check('alpha', 'checks.aaa', checkData('aaa', 'before-commit')),
        check('alpha', 'checks.bbb', checkData('bbb', 'before-commit')),
        kept,
        retired,
        { ...retired, retired: true },
      ]);
    expect(retiredRelationsOf(project.dbPath)).toStrictEqual(['after|checks.bbb|checks.root']);
    const before = instantBeforeCall();

    const snapshot = readSnapshot({ tenant: 'alpha', dbPath: project.dbPath });

    expectSnapshotEqual(
      snapshot,
      {
        tenant: 'alpha',
        guidelines: [],
        retiredGuidelines: [],
        checks: [
          checkItem('root', 'before-commit'),
          checkItem('aaa', 'before-commit', [{ name: 'checks.root', inPanel: true }]),
          checkItem('bbb', 'before-commit'),
        ],
      },
      before,
      new Date().toISOString(),
    );
  });

  it('should list only the checks persisted in the tenant, without native checks', () => {
    const snapshot = readAlpha();

    expect(snapshot.checks.map((item) => item.name)).toStrictEqual(checkNames);
  });

  it('should keep an after target outside the panel with inPanel false', () => {
    const snapshot = readAlpha();

    expect(snapshot.checks[2]?.after).toStrictEqual([{ name: 'checks.compile', inPanel: false }]);
  });

  it('should sort the guidelines alphabetically by name', () => {
    const snapshot = readAlpha();

    expect(snapshot.guidelines.map((item) => item.name)).toStrictEqual(guidelineNames);
  });
});

describe('readSnapshot check ordering', () => {
  it('should order the checks by event and then by dependency on the last placed check', () => {
    const project = createTempProject();
    onTestFinished(() => {
      project.remove();
    });
    project.openDatabase().add(ordered);
    const before = instantBeforeCall();

    const snapshot = readSnapshot({ tenant: 'gamma', dbPath: project.dbPath });

    expectSnapshotEqual(snapshot, expectedOrdered, before, new Date().toISOString());
  });

  it('should order by name two checks that both depend on the last placed check', () => {
    const project = createTempProject();
    onTestFinished(() => {
      project.remove();
    });
    const name = (suffix: string): string => `checks.${suffix}`;
    project
      .openDatabase()
      .add([
        check('gamma', name('ccc'), checkData('ccc', 'before-push')),
        dependsOn('gamma', name('ccc'), name('bbb')),
        check('gamma', name('bbb'), checkData('bbb', 'before-push')),
        dependsOn('gamma', name('bbb'), name('root')),
        check('gamma', name('aaa'), checkData('aaa', 'before-push')),
        dependsOn('gamma', name('aaa'), name('root')),
        check('gamma', name('root'), checkData('root', 'before-push')),
      ]);
    const before = instantBeforeCall();

    const snapshot = readSnapshot({ tenant: 'gamma', dbPath: project.dbPath });

    expectSnapshotEqual(
      snapshot,
      {
        tenant: 'gamma',
        guidelines: [],
        retiredGuidelines: [],
        checks: [
          checkItem('root', 'before-push'),
          checkItem('aaa', 'before-push', [{ name: name('root'), inPanel: true }]),
          checkItem('bbb', 'before-push', [{ name: name('root'), inPanel: true }]),
          checkItem('ccc', 'before-push', [{ name: name('bbb'), inPanel: true }]),
        ],
      },
      before,
      new Date().toISOString(),
    );
  });
});
