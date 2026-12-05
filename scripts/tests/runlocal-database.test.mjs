import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { access, mkdir, mkdtemp, readdir, rm, symlink, writeFile, copyFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { promisify } from 'node:util';
import { test } from 'node:test';

const execute = promisify(execFile);
const repository = resolve('.');

/**
 * Copy the launcher into a fresh tree so the repository's own backend/.env is not read; link
 * the converter and the migrations it needs from the repository.
 */
const launcherTree = async (directory, envFile) => {
  const tree = join(directory, 'tree');
  await mkdir(join(tree, 'scripts'), { recursive: true });
  await mkdir(join(tree, 'backend'), { recursive: true });
  await copyFile('scripts/runlocal-database', join(tree, 'scripts/runlocal-database'));
  await symlink(join(repository, 'tools'), join(tree, 'tools'));
  await symlink(join(repository, 'backend/crates'), join(tree, 'backend/crates'));
  if (envFile !== undefined) {
    await writeFile(join(tree, 'backend/.env'), envFile);
  }
  return join(tree, 'scripts/runlocal-database');
};

const launcherEnv = (directory) => {
  const env = { ...process.env, SCOOP_DATA_DIR: join(directory, 'data') };
  delete env.THESIS_RUST_DATABASE_URL;
  delete env.THESIS_DATABASE_URL;
  delete env.DATABASE_URL;
  return env;
};

void test('without a configured URL the launcher prints a SQLite path in the data directory', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'scoop-launch-db.'));
  try {
    const script = await launcherTree(directory, 'DATABASE_URL=\n# THESIS_RUST_DATABASE_URL=x.sqlite\n');
    const { stdout } = await execute('bash', [script], { env: launcherEnv(directory) });
    assert.equal(stdout.trim(), join(directory, 'data/thesis.sqlite'));
    await access(join(directory, 'data'));
    await assert.rejects(access(join(directory, 'data/thesis.sqlite')), 'the server creates the file');
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

void test('a configured URL, in backend/.env or exported, is left to the server', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'scoop-launch-env.'));
  try {
    const script = await launcherTree(directory, 'export THESIS_RUST_DATABASE_URL="/srv/scoop.sqlite"\n');
    const fromFile = await execute('bash', [script], { env: launcherEnv(directory) });
    assert.equal(fromFile.stdout, '');
    assert.match(fromFile.stderr, /Using the database URL configured in .*backend\/\.env/);
    const bare = await launcherTree(join(directory, 'second'));
    const exported = await execute('bash', [bare], {
      env: { ...launcherEnv(directory), THESIS_DATABASE_URL: 'sqlite:///srv/scoop.sqlite' },
    });
    assert.equal(exported.stdout, '');
    await assert.rejects(access(join(directory, 'data')));
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

void test('an earlier PostgreSQL database is copied once and its cluster is left stopped', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'scoop-launch-pg.'));
  const env = launcherEnv(directory);
  const { stdout: bindir } = await execute('pg_config', ['--bindir']);
  const tool = (name) => join(bindir.trim(), name);
  const cluster = join(directory, 'data/postgres/cluster');
  const socket = join(directory, 'socket');
  try {
    await mkdir(socket, { recursive: true });
    await execute(tool('initdb'), ['-D', cluster, '-A', 'trust', '--encoding=UTF8', '--no-sync']);
    // With -l the server does not hold this process's output pipe open.
    await execute(tool('pg_ctl'), ['-D', cluster, '-l', join(directory, 'postgres.log'), '-w', 'start',
      '-o', `-F -h '' -k ${socket}`]);
    await execute(tool('createdb'), ['-h', socket, 'newsdb']);
    const migrations = join(repository, 'backend/crates/thesis-db/migrations-postgres');
    for (const name of (await readdir(migrations)).toSorted()) {
      await execute(tool('psql'), ['-h', socket, '-d', 'newsdb', '-X', '-q', '-v', 'ON_ERROR_STOP=1',
        '-f', join(migrations, name)]);
    }
    await execute(tool('psql'), ['-h', socket, '-d', 'newsdb', '-X', '-v', 'ON_ERROR_STOP=1', '-c',
      "INSERT INTO job_runs (job, started_at, status) VALUES ('probe', '2026-10-02 10:00:00.123456+02', 'success')"]);
    await execute(tool('pg_ctl'), ['-D', cluster, '-m', 'fast', '-w', 'stop']);

    const script = await launcherTree(directory);
    const first = await execute('bash', [script], { env });
    const database = join(directory, 'data/thesis.sqlite');
    assert.equal(first.stdout.trim(), database);
    assert.match(first.stderr, /Copying the PostgreSQL database/);
    const status = await execute(tool('pg_ctl'), ['-D', cluster, 'status']).then(() => 0, (error) => error.code);
    assert.equal(status, 3, 'the launcher stops the cluster it started');

    const sqlite = new DatabaseSync(database, { readOnly: true });
    try {
      const row = sqlite.prepare("SELECT started_at, status FROM job_runs WHERE job = 'probe'").get();
      assert.deepEqual({ ...row }, { started_at: '2026-10-02 08:00:00.123456', status: 'success' });
    } finally {
      sqlite.close();
    }
    const second = await execute('bash', [script], { env });
    assert.equal(second.stdout.trim(), database);
    assert.doesNotMatch(second.stderr, /Copying/, 'an existing SQLite file is never replaced');
    await assert.rejects(access(`${database}.importing`));
  } finally {
    await execute(tool('pg_ctl'), ['-D', cluster, '-m', 'immediate', '-w', 'stop']).catch(() => {});
    await rm(directory, { recursive: true, force: true });
  }
});
