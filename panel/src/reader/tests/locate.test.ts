import { existsSync } from 'node:fs';
import { join } from 'node:path';
import { createTempProject, readerErrorOf, writeMarker } from './fixture.ts';
import { resolveLaunchInputs } from '../locate.ts';

function tempProject(): ReturnType<typeof createTempProject> {
  const project = createTempProject();
  onTestFinished(() => {
    project.remove();
  });
  return project;
}

function defaultDatabase(project: ReturnType<typeof createTempProject>): string {
  const dbPath = join(project.home, '.local', 'share', 'omhl', 'omhl.db');
  project.openDatabase(dbPath);
  return dbPath;
}

describe('resolveLaunchInputs', () => {
  it('should take the tenant from the marker and the database from the default folder', () => {
    const project = tempProject();
    const projectDir = join(project.root, 'project');
    writeMarker(projectDir);
    const defaultDb = defaultDatabase(project);
    const elsewhere = join(project.root, 'elsewhere');

    const config = resolveLaunchInputs(['--project-dir', projectDir], elsewhere, {
      HOME: project.home,
    });

    expect(config).toStrictEqual({ tenant: 'alpha', dbPath: defaultDb });
  });

  it('should use the database given with --db', () => {
    const project = tempProject();
    const projectDir = join(project.root, 'project');
    writeMarker(projectDir);
    const dbPath = join(project.root, 'data', 'custom.db');
    project.openDatabase(dbPath);

    const config = resolveLaunchInputs(['--db', dbPath], projectDir, { HOME: project.home });

    expect(config).toStrictEqual({ tenant: 'alpha', dbPath });
  });

  it('should resolve a relative --db path from the cwd', () => {
    const project = tempProject();
    writeMarker(project.root);
    project.openDatabase();

    const config = resolveLaunchInputs(['--db', 'omhl.db'], project.root, { HOME: project.home });

    expect(config).toStrictEqual({ tenant: 'alpha', dbPath: project.dbPath });
  });

  it('should resolve a relative --project-dir from the cwd', () => {
    const project = tempProject();
    writeMarker(join(project.root, 'project'));
    const dbPath = defaultDatabase(project);

    const config = resolveLaunchInputs(['--project-dir', 'project'], project.root, {
      HOME: project.home,
    });

    expect(config).toStrictEqual({ tenant: 'alpha', dbPath });
  });

  it('should use XDG_DATA_HOME when it is absolute', () => {
    const project = tempProject();
    const projectDir = join(project.root, 'project');
    writeMarker(projectDir);
    const dbPath = join(project.root, 'xdg', 'omhl', 'omhl.db');
    project.openDatabase(dbPath);

    const config = resolveLaunchInputs(['--project-dir', projectDir], project.root, {
      XDG_DATA_HOME: join(project.root, 'xdg'),
    });

    expect(config).toStrictEqual({ tenant: 'alpha', dbPath });
  });

  it('should fall back to HOME when XDG_DATA_HOME is unset', () => {
    const project = tempProject();
    writeMarker(project.root);
    const dbPath = defaultDatabase(project);

    const config = resolveLaunchInputs([], project.root, { HOME: project.home });

    expect(config).toStrictEqual({ tenant: 'alpha', dbPath });
  });

  it('should fall back to HOME when XDG_DATA_HOME is relative', () => {
    const project = tempProject();
    writeMarker(project.root);
    const dbPath = defaultDatabase(project);

    const config = resolveLaunchInputs([], project.root, {
      HOME: project.home,
      XDG_DATA_HOME: 'relative-data',
    });

    expect(config).toStrictEqual({ tenant: 'alpha', dbPath });
  });

  it('should find the marker of the parent project from a nested folder', () => {
    const project = tempProject();
    writeMarker(join(project.root, 'project'));
    project.openDatabase();
    const nested = join(project.root, 'project', 'packages', 'core', 'src');
    const defaultDb = defaultDatabase(project);

    const config = resolveLaunchInputs([], nested, { HOME: project.home });

    expect(config).toStrictEqual({ tenant: 'alpha', dbPath: defaultDb });
  });

  it('should fail on the nearest invalid marker even with a valid one above', () => {
    const project = tempProject();
    writeMarker(project.root);
    const invalid = writeMarker(join(project.root, 'inner'), 'version = 2\ntenant = "alpha"\n');
    project.openDatabase();

    const error = readerErrorOf(() =>
      resolveLaunchInputs([], join(project.root, 'inner'), { HOME: project.home }),
    );

    expect(error.message).toContain(invalid);
  });

  it.each(['version = 1.0', 'version = 1e0'])(
    'should refuse a marker whose version is a float written as %s',
    (version) => {
      const project = tempProject();
      writeMarker(project.root, `${version}\ntenant = "alpha"\n`);
      project.openDatabase();

      const error = readerErrorOf(() =>
        resolveLaunchInputs([], project.root, { HOME: project.home }),
      );

      expect(error.code).toBe('invalid-marker');
    },
  );

  it('should fail naming the database file when it is absent', () => {
    const project = tempProject();
    writeMarker(project.root);
    const dbPath = join(project.home, '.local', 'share', 'omhl', 'omhl.db');
    expect(existsSync(dbPath)).toBe(false);

    const error = readerErrorOf(() =>
      resolveLaunchInputs([], project.root, { HOME: project.home }),
    );

    expect(error.message).toContain(dbPath);
  });

  it('should create no directory nor database when the database is absent', () => {
    const project = tempProject();
    writeMarker(project.root);
    const dataHome = join(project.home, '.local');
    expect(existsSync(dataHome)).toBe(false);

    readerErrorOf(() => resolveLaunchInputs([], project.root, { HOME: project.home }));

    expect(existsSync(dataHome)).toBe(false);
  });
});
