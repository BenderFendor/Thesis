import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { test } from 'node:test';

const execute = promisify(execFile);

void test('local launcher creates, reuses and restarts a persistent database without a URL', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'scoop-launch-pg.'));
  const env = { ...process.env, SCOOP_DATA_DIR: directory };
  delete env.THESIS_RUST_DATABASE_URL;
  delete env.DATABASE_URL;
  const { stdout: bindir } = await execute('pg_config', ['--bindir']);
  const pgctl = join(bindir.trim(), 'pg_ctl');
  const cluster = join(directory, 'postgres/cluster');
  const launch = async () => (await execute('bash', ['scripts/runlocal-postgres'], { env })).stdout.trim();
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
