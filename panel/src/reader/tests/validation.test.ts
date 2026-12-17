import {
  check,
  createTempProject,
  expectSnapshotEqual,
  guideline,
  instantBeforeCall,
  readerErrorOf,
  type Json,
  type RecordSpec,
} from './fixture.ts';
import { readSnapshot } from '../snapshot.ts';

const when: Json = { event: 'before-push', vocabulary: 'closed' };
const fineGuideline: RecordSpec = guideline('alpha', 'guidelines.fine', {
  kind: 'business',
  text: 'A valid guideline',
});
const fineCheck: RecordSpec = check('alpha', 'checks.fine', {
  blocking: true,
  how: 'npm run fine',
  when,
});

describe('readSnapshot of an unreadable record', () => {
  let project: ReturnType<typeof createTempProject>;

  beforeEach(() => {
    project = createTempProject();
  });
  afterEach(() => {
    project.remove();
  });

  function errorOfRead(broken: RecordSpec): ReturnType<typeof readerErrorOf> {
    project.openDatabase().add([fineGuideline, fineCheck, broken]);

    return readerErrorOf(() => readSnapshot({ tenant: 'alpha', dbPath: project.dbPath }));
  }

  it('should fail the whole read when a guideline has no text', () => {
    const error = errorOfRead(guideline('alpha', 'guidelines.no-text', { kind: 'business' }));

    expect(error.message).toContain('guidelines.no-text');
  });

  it('should fail the whole read when a guideline has no kind', () => {
    const error = errorOfRead(guideline('alpha', 'guidelines.no-kind', { text: 'No kind' }));

    expect(error.message).toContain('guidelines.no-kind');
  });

  it('should fail the whole read when a check has no event', () => {
    const error = errorOfRead(
      check('alpha', 'checks.no-event', { blocking: true, how: 'npm run x' }),
    );

    expect(error.message).toContain('checks.no-event');
  });

  it('should fail the whole read when a check has no how', () => {
    const error = errorOfRead(check('alpha', 'checks.no-how', { blocking: true, when }));

    expect(error.message).toContain('checks.no-how');
  });

  it('should fail the whole read when a check has no blocking', () => {
    const error = errorOfRead(check('alpha', 'checks.no-blocking', { how: 'npm run x', when }));

    expect(error.message).toContain('checks.no-blocking');
  });

  it.each([
    {
      field: 'kind',
      value: 'taste',
      broken: guideline('alpha', 'guidelines.unknown-kind', {
        kind: 'taste',
        text: 'Unknown kind',
      }),
    },
    {
      field: 'transposition',
      value: 'half',
      broken: guideline('alpha', 'guidelines.unknown-transposition', {
        kind: 'business',
        text: 'Unknown transposition',
        transposition: 'half',
      }),
    },
    {
      field: 'event',
      value: 'before-lunch',
      broken: check('alpha', 'checks.unknown-event', {
        blocking: true,
        how: 'npm run x',
        when: { event: 'before-lunch', vocabulary: 'closed' },
      }),
    },
  ])('should fail the whole read when the $field of a record is $value', ({ broken }) => {
    const error = errorOfRead(broken);

    expect(error.message).toContain(broken.name);
  });
});

describe('readSnapshot of an optional field', () => {
  const confirmation = { answer: 'Yes', question: 'Commit only after approval?' };
  let project: ReturnType<typeof createTempProject>;

  beforeAll(() => {
    project = createTempProject();
    project.openDatabase().add([
      guideline('alpha', 'guidelines.bare', {
        force: 'in-force',
        kind: 'architecture',
        text: 'Bare',
      }),
      guideline('alpha', 'guidelines.full', {
        confirmed_by: { by: 'owner', ...confirmation },
        force: 'in-force',
        kind: 'business',
        text: 'Full',
        transposition: 'transposed',
      }),
      check('alpha', 'checks.bare', { blocking: false, how: 'npm run bare', when }),
      check('alpha', 'checks.full', {
        blocking: true,
        how: 'npm run full',
        run: ['npm', 'run', 'full'],
        timeout_secs: 30,
        when,
      }),
    ]);
  });
  afterAll(() => {
    project.remove();
  });

  function read(): ReturnType<typeof readSnapshot> {
    return readSnapshot({ tenant: 'alpha', dbPath: project.dbPath });
  }

  it('should return null for an omitted confirmation', () => {
    const snapshot = read();

    expect(snapshot.guidelines[0]?.confirmation).toStrictEqual(null);
  });

  it('should return null for an omitted run', () => {
    const snapshot = read();

    expect(snapshot.checks[0]?.run).toStrictEqual(null);
  });

  it('should return null for an omitted timeout', () => {
    const snapshot = read();

    expect(snapshot.checks[0]?.timeoutSecs).toStrictEqual(null);
  });

  it("should assume 'not-transposed' for an omitted transposition", () => {
    const snapshot = read();

    expect(snapshot.guidelines[0]?.transposition).toStrictEqual('not-transposed');
  });

  it('should return the confirmation, run, timeout and transposition that are given', () => {
    const before = instantBeforeCall();

    const snapshot = read();

    expectSnapshotEqual(
      snapshot,
      {
        tenant: 'alpha',
        guidelines: [
          {
            name: 'guidelines.bare',
            text: 'Bare',
            kind: 'architecture',
            transposition: 'not-transposed',
            confirmation: null,
          },
          {
            name: 'guidelines.full',
            text: 'Full',
            kind: 'business',
            transposition: 'transposed',
            confirmation,
          },
        ],
        retiredGuidelines: [],
        checks: [
          {
            name: 'checks.bare',
            how: 'npm run bare',
            event: 'before-push',
            blocking: false,
            run: null,
            timeoutSecs: null,
            after: [],
          },
          {
            name: 'checks.full',
            how: 'npm run full',
            event: 'before-push',
            blocking: true,
            run: ['npm', 'run', 'full'],
            timeoutSecs: 30,
            after: [],
          },
        ],
      },
      before,
      new Date().toISOString(),
    );
  });
});
