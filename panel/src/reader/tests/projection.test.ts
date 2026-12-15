import type { CheckItem, GuidelineItem } from '../../contract/snapshot.ts';
import {
  check,
  createTempProject,
  dependsOn,
  expectSnapshotEqual,
  guideline,
  instantBeforeCall,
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
  checks: [
    checkItem('format', 'before-commit'),
    checkItem('lint', 'before-commit', [{ name: 'checks.typecheck', inPanel: true }]),
    checkItem('typecheck', 'before-push', [{ name: 'checks.compile', inPanel: false }]),
  ],
};
const expectedBeta: ExpectedSnapshot = {
  tenant: 'beta',
  guidelines: [{ ...commitPolicy, text: 'Beta text', transposition: 'not-transposed' }],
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

  it('should omit a guideline whose force is retired', () => {
    const snapshot = readAlpha();

    expect(snapshot.guidelines.map((item) => item.name)).toStrictEqual(guidelineNames);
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
});
