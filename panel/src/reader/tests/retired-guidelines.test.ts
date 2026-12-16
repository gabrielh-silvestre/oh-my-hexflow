import type { RetiredGuidelineItem } from '../../contract/snapshot.ts';
import { readSnapshot } from '../snapshot.ts';
import {
  check,
  createTempProject,
  guideline,
  readerErrorOf,
  supersedes,
  type JsonObject,
  type RecordSpec,
} from './fixture.ts';

const OLD = 'guidelines.old';
const FIRST_DAY = '2026-12-15T10:00:00.123456789Z';
const SECOND_DAY = '2026-12-16T10:00:00.123456789Z';

const inForce = (name: string, extra: JsonObject = {}): RecordSpec =>
  guideline('alpha', name, {
    force: 'in-force',
    kind: 'architecture',
    text: `Text of ${name}`,
    ...extra,
  });
const retired = (name: string, extra: JsonObject = {}): RecordSpec =>
  inForce(name, { force: 'retired', ...extra });
const gate = check('alpha', 'checks.gate', {
  blocking: true,
  how: 'npm run gate',
  when: { event: 'before-push', vocabulary: 'closed' },
});

describe('readSnapshot retired guidelines', () => {
  function read(records: readonly RecordSpec[]): ReturnType<typeof readSnapshot> {
    const project = createTempProject();
    onTestFinished(() => {
      project.remove();
    });
    project.openDatabase().add(records);
    return readSnapshot({ tenant: 'alpha', dbPath: project.dbPath });
  }

  it('should return the reason, the date and the successor of a retired guideline', () => {
    const records = [
      inForce('guidelines.new'),
      retired(OLD, { retirement_reason: 'Covered by the new one' }),
      supersedes('alpha', 'guidelines.new', OLD),
    ];

    const snapshot = read(records);

    expect(snapshot.retiredGuidelines).toStrictEqual<RetiredGuidelineItem[]>([
      {
        name: OLD,
        text: `Text of ${OLD}`,
        kind: 'architecture',
        transposition: 'not-transposed',
        confirmation: null,
        retirement: {
          reason: 'Covered by the new one',
          at: FIRST_DAY,
          successors: [{ name: 'guidelines.new', retired: false, inPanel: true }],
        },
      },
    ]);
  });

  it('should keep a retired guideline out of the guidelines in force', () => {
    const records = [inForce('guidelines.new'), retired(OLD)];

    const snapshot = read(records);

    expect(snapshot.guidelines).toStrictEqual([
      expect.objectContaining({ name: 'guidelines.new' }),
    ]);
  });

  it('should return no successor when only the reason was recorded', () => {
    const records = [retired(OLD, { retirement_reason: 'The model already does it' })];

    const snapshot = read(records);

    expect(snapshot.retiredGuidelines).toMatchObject([
      { retirement: { reason: 'The model already does it', successors: [] } },
    ]);
  });

  it('should return a null reason when the database has none', () => {
    const records = [retired(OLD)];

    const snapshot = read(records);

    expect(snapshot.retiredGuidelines).toMatchObject([
      { retirement: { reason: null, successors: [] } },
    ]);
  });

  it.each([
    {
      title: 'a check in the database',
      records: [gate, supersedes('alpha', 'checks.gate', OLD)],
      successor: { name: 'checks.gate', retired: false, inPanel: true },
    },
    {
      title: 'a retired check',
      records: [
        gate,
        supersedes('alpha', 'checks.gate', OLD),
        check('alpha', 'checks.gate', undefined, true),
      ],
      successor: { name: 'checks.gate', retired: true, inPanel: false },
    },
    {
      title: 'a native check',
      records: [supersedes('alpha', 'checks.ci-green-before-merge', OLD, 'native')],
      successor: { name: 'checks.ci-green-before-merge', retired: false, inPanel: false },
    },
    {
      title: 'a retired guideline',
      records: [retired('guidelines.new'), supersedes('alpha', 'guidelines.new', OLD)],
      successor: { name: 'guidelines.new', retired: true, inPanel: true },
    },
  ])('should describe $title as the successor', ({ records, successor }) => {
    const all = [retired(OLD), ...records];

    const snapshot = read(all);

    expect(snapshot.retiredGuidelines).toContainEqual(
      expect.objectContaining({
        name: OLD,
        retirement: { reason: null, at: FIRST_DAY, successors: [successor] },
      }),
    );
  });

  it('should sort several successors by name', () => {
    const records = [
      retired(OLD),
      gate,
      inForce('guidelines.new'),
      supersedes('alpha', 'guidelines.new', OLD),
      supersedes('alpha', 'checks.gate', OLD),
    ];

    const snapshot = read(records);

    expect(snapshot.retiredGuidelines).toMatchObject([
      { retirement: { successors: [{ name: 'checks.gate' }, { name: 'guidelines.new' }] } },
    ]);
  });

  it('should ignore a successor whose relation was retired', () => {
    const link = supersedes('alpha', 'guidelines.new', OLD);
    const records = [retired(OLD), inForce('guidelines.new'), link, { ...link, retired: true }];

    const snapshot = read(records);

    expect(snapshot.retiredGuidelines).toMatchObject([{ retirement: { successors: [] } }]);
  });

  it('should keep the retirement date when a later revision fills in the reason', () => {
    const records = [
      inForce(OLD),
      { ...retired(OLD), at: FIRST_DAY },
      { ...retired(OLD, { retirement_reason: 'Filled in later' }), at: SECOND_DAY },
    ];

    const snapshot = read(records);

    expect(snapshot.retiredGuidelines).toMatchObject([
      { retirement: { at: FIRST_DAY, reason: 'Filled in later' } },
    ]);
  });

  it('should use the last retirement when the guideline went back in force between two', () => {
    const records = [
      { ...retired(OLD), at: FIRST_DAY },
      { ...inForce(OLD), at: FIRST_DAY },
      { ...retired(OLD), at: SECOND_DAY },
    ];

    const snapshot = read(records);

    expect(snapshot.retiredGuidelines).toMatchObject([{ retirement: { at: SECOND_DAY } }]);
  });

  it('should list the most recent retirement first, even after the older one is revised', () => {
    const records = [
      retired('guidelines.aaa'),
      retired('guidelines.bbb'),
      retired('guidelines.aaa', { retirement_reason: 'Filled in later' }),
    ];

    const snapshot = read(records);

    expect(snapshot.retiredGuidelines).toMatchObject([
      { name: 'guidelines.bbb' },
      { name: 'guidelines.aaa' },
    ]);
  });

  it.each([{ reason: '' }, { reason: 7 }, { reason: null }])(
    'should refuse the retirement reason $reason',
    ({ reason }) => {
      const records = [retired(OLD, { retirement_reason: reason })];

      const error = readerErrorOf(() => read(records));

      expect(error).toMatchObject({
        code: 'invalid-record',
        message: `${OLD}: invalid retirement_reason`,
      });
    },
  );
});
