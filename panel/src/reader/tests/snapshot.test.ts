import { existsSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import type { Snapshot } from '../../contract/snapshot.ts';
import {
  check,
  createTempProject,
  expectSnapshotEqual,
  fileText,
  instantBeforeCall,
  PAIR_HUB,
  readerErrorOf,
  startPairWriter,
  userVersionOf,
  type ExpectedSnapshot,
  type Json,
} from './fixture.ts';
import { readSnapshot } from '../snapshot.ts';

const checkData = (name: string): Json => ({
  blocking: true,
  how: `npm run ${name}`,
  when: { event: 'before-commit', vocabulary: 'closed' },
});
const checkItem = (name: string): Snapshot['checks'][number] => ({
  name: `checks.${name}`,
  how: `npm run ${name}`,
  event: 'before-commit',
  blocking: true,
  run: null,
  timeoutSecs: null,
  after: [],
});
const tenantConfig = (dbPath: string, tenant = 'alpha') => ({ tenant, dbPath });
const byName = (left: { name: string }, right: { name: string }): number =>
  left.name < right.name ? -1 : 1;
const empty: ExpectedSnapshot = {
  tenant: 'alpha',
  guidelines: [],
  retiredGuidelines: [],
  checks: [],
};

function tempProject(): ReturnType<typeof createTempProject> {
  const project = createTempProject();
  onTestFinished(() => {
    project.remove();
  });
  return project;
}

describe('readSnapshot on a live database', () => {
  it('should leave the database and the existing WAL bytes unchanged after reading', () => {
    const project = tempProject();
    project.openDatabase().add([check('alpha', 'checks.base', checkData('base'))]);
    const walPath = `${project.dbPath}-wal`;
    expect(existsSync(walPath)).toBe(true);
    const dbBefore = fileText(project.dbPath);
    const walBefore = fileText(walPath);
    expect(walBefore.length).toBeGreaterThan(0);

    readSnapshot(tenantConfig(project.dbPath));

    expect(fileText(project.dbPath)).toBe(dbBefore);
    expect(fileText(walPath)).toBe(walBefore);
  });

  it('should refuse to write through the connection that readSnapshot opens', () => {
    const project = tempProject();
    project.openDatabase().add([check('alpha', 'checks.base', checkData('base'))]);
    const opened: DatabaseSync[] = [];
    // The reader closes its connection before returning, so it is kept open to be probed.
    const close = vi.spyOn(DatabaseSync.prototype, 'close');
    close.mockImplementation(function (this: DatabaseSync) {
      opened.push(this);
    });
    onTestFinished(() => {
      opened[0]?.close();
      close.mockRestore();
    });

    readSnapshot(tenantConfig(project.dbPath));
    const write = (): void => {
      // The schema blocks DELETE and UPDATE by trigger, so this write reaches the file itself.
      opened[0]?.exec('PRAGMA user_version = 2');
    };

    expect(write).toThrow('attempt to write a readonly database');
  });

  it('should read a record committed only to the WAL', () => {
    const project = tempProject();
    const database = project.openDatabase();
    database.add([check('alpha', 'checks.base', checkData('base'))]);
    database.add([check('alpha', 'checks.wal-only', checkData('wal-only'))]);
    expect(fileText(project.dbPath).includes('checks.wal-only')).toBe(false);
    expect(fileText(`${project.dbPath}-wal`).includes('checks.wal-only')).toBe(true);
    const before = instantBeforeCall();

    const snapshot = readSnapshot(tenantConfig(project.dbPath));

    expectSnapshotEqual(
      snapshot,
      { ...empty, checks: [checkItem('base'), checkItem('wal-only')] },
      before,
      new Date().toISOString(),
    );
  });
});

describe('readSnapshot against a concurrent writer', () => {
  it('should return complete pairs while a writer commits during the reads', async () => {
    const project = createTempProject();
    project.openDatabase().add([check('alpha', PAIR_HUB, checkData('hub'))]);
    const config = tenantConfig(project.dbPath);
    const done = new Int32Array(new SharedArrayBuffer(4));
    const worker = startPairWriter({ dbPath: project.dbPath, pairs: 200, done: done.buffer });
    const finished = new Promise<number>((resolve, reject) => {
      worker.once('exit', resolve);
      worker.once('error', reject);
    });
    onTestFinished(async () => {
      // A writer still committing would find the files gone.
      await worker.terminate();
      project.remove();
    });
    const deadline = Date.now() + 5000;

    // A writer that fails never raises the flag, so the reads also stop by themselves.
    const snapshots: Snapshot[] = [];
    while (Atomics.load(done, 0) === 0 && Date.now() < deadline) {
      snapshots.push(readSnapshot(config));
    }
    const exitCode = await finished;

    expect(exitCode).toBe(0);
    const sizes = new Set(snapshots.map((snapshot) => snapshot.checks.length));
    expect(sizes.size).toBeGreaterThan(1);
    for (const { checks } of snapshots) {
      const hub = checks.find((item) => item.name === PAIR_HUB);
      const added = checks.filter((item) => item.name !== PAIR_HUB);
      expect(hub?.after).toStrictEqual(
        added.map((item) => ({ name: item.name, inPanel: true })).sort(byName),
      );
    }
  });

  it('should show a commit made between two reads in the next read', () => {
    const project = tempProject();
    const database = project.openDatabase();
    database.add([check('alpha', 'checks.base', checkData('base'))]);
    const config = tenantConfig(project.dbPath);
    const beforeFirst = instantBeforeCall();
    const first = readSnapshot(config);
    const afterFirst = new Date().toISOString();
    database.commit([check('alpha', 'checks.added', checkData('added'))]);
    const beforeSecond = instantBeforeCall();

    const second = readSnapshot(config);

    expectSnapshotEqual(first, { ...empty, checks: [checkItem('base')] }, beforeFirst, afterFirst);
    expectSnapshotEqual(
      second,
      { ...empty, checks: [checkItem('added'), checkItem('base')] },
      beforeSecond,
      new Date().toISOString(),
    );
  });
});

describe('readSnapshot on an unsupported or empty database', () => {
  it('should fail when the schema version is not 1', () => {
    const project = tempProject();
    project
      .openDatabase(undefined, { userVersion: 2 })
      .add([check('alpha', 'checks.base', checkData('base'))]);
    expect(userVersionOf(project.dbPath)).toBe(2);

    readerErrorOf(() => readSnapshot(tenantConfig(project.dbPath)));
  });

  it('should return empty lists for a tenant without records', () => {
    const project = tempProject();
    project.openDatabase().add([check('beta', 'checks.base', checkData('base'))]);
    const before = instantBeforeCall();

    const snapshot = readSnapshot(tenantConfig(project.dbPath, 'lonely'));

    expectSnapshotEqual(
      snapshot,
      { tenant: 'lonely', guidelines: [], retiredGuidelines: [], checks: [] },
      before,
      new Date().toISOString(),
    );
  });
});
