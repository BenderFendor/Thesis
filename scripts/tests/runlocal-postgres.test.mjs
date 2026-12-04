import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { access, copyFile, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { test } from 'node:test';

const execute = promisify(execFile);

/** Copy the launcher into a fresh tree so the repository's own backend/.env is not read. */
const launcherTree = async (directory, envFile) => {
  await mkdir(join(directory, 'tree/scripts'), { recursive: true });
  await mkdir(join(directory, 'tree/backend'), { recursive: true });
  await copyFile('scripts/runlocal-postgres', join(directory, 'tree/scripts/runlocal-postgres'));
  if (envFile !== undefined) {
    await writeFile(join(directory, 'tree/backend/.env'), envFile);
  }
  return join(directory, 'tree/scripts/runlocal-postgres');
};

const launcherEnv = (directory) => {
  const env = { ...process.env, SCOOP_DATA_DIR: directory };
  delete env.THESIS_RUST_DATABASE_URL;
  delete env.THESIS_DATABASE_URL;
  delete env.DATABASE_URL;
  return env;
};

void test('local launcher creates, reuses and restarts a persistent database when no URL is set', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'scoop-launch-pg.'));
  const env = launcherEnv(directory);
  const script = await launcherTree(
    directory,
    'DATABASE_URL=\n# THESIS_RUST_DATABASE_URL=postgres://db.invalid/x\nTHESIS_DATABASE_URL=""\n',
  );
  const { stdout: bindir } = await execute('pg_config', ['--bindir']);
  const pgctl = join(bindir.trim(), 'pg_ctl');
  const cluster = join(directory, 'postgres/cluster');
  const launch = async () => (await execute('bash', [script], { env })).stdout.trim();
  try {
    const url = await launch();
    await execute('psql', [url, '-X', '-v', 'ON_ERROR_STOP=1', '-c',
      'CREATE TABLE startup_probe (value int); INSERT INTO startup_probe VALUES (42)']);
    assert.equal(await launch(), url);
    await execute(pgctl, ['-D', cluster, '-m', 'fast', '-w', 'stop']);
    assert.equal(await launch(), url);
    const { stdout } = await execute('psql', [url, '-XAtc',
      "SELECT value, current_setting('fsync'), current_setting('listen_addresses') FROM startup_probe"]);
    assert.equal(stdout.trim(), '42|on|');
  } finally {
    await execute(pgctl, ['-D', cluster, '-m', 'fast', '-w', 'stop']).catch(() => {});
    await rm(directory, { recursive: true, force: true });
  }
});

void test('a database URL in backend/.env is left to the server and starts no local cluster', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'scoop-launch-env.'));
  try {
    const script = await launcherTree(directory, 'export THESIS_RUST_DATABASE_URL="postgres://db.invalid/scoop"\n');
    const { stdout, stderr } = await execute('bash', [script], { env: launcherEnv(directory) });
    assert.equal(stdout, '');
    assert.match(stderr, /Using the database URL configured in .*backend\/\.env/);
    await assert.rejects(access(join(directory, 'postgres')));
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

void test('an exported THESIS_DATABASE_URL is checked and starts no local cluster', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'scoop-launch-shell.'));
  const env = { ...launcherEnv(directory), THESIS_DATABASE_URL: 'postgresql:///newsdb?host=/nonexistent' };
  try {
    const script = await launcherTree(directory);
    const failure = await execute('bash', [script], { env }).then(() => null, (error) => error);
    assert.ok(failure, 'an unreachable configured database must fail the launcher');
    assert.equal(failure.stdout, '');
    await assert.rejects(access(join(directory, 'postgres')));
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});
