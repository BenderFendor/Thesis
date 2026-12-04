import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chmod, copyFile, mkdir, mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

/** A launcher tree whose `npm` only listens on the requested port, so no app is built. */
const launcherTree = async (directory) => {
  const tree = join(directory, 'tree');
  await mkdir(join(tree, 'frontend/node_modules'), { recursive: true });
  await mkdir(join(directory, 'bin'), { recursive: true });
  await copyFile('runlocal.sh', join(tree, 'runlocal.sh'));
  const npm = join(directory, 'bin/npm');
  await writeFile(npm, `#!/usr/bin/env bash
exec node -e 'require("node:http").createServer((_, res) => res.end()).listen(Number(process.argv[1]), "127.0.0.1")' "\${@: -1}"
`);
  await chmod(npm, 0o755);
  return tree;
};

const freePort = () => new Promise((resolve) => {
  const server = createServer().listen(0, '127.0.0.1', () => {
    const { port } = server.address();
    server.close(() => resolve(port));
  });
});

const isListening = (port) => fetch(`http://127.0.0.1:${port}/`).then(() => true, () => false);

const waitFor = async (predicate, label) => {
  for (let attempt = 0; attempt < 100; attempt += 1) {
    if (await predicate()) {
      return;
    }
    await new Promise((resolve) => { setTimeout(resolve, 100); });
  }
  assert.fail(`timed out waiting for ${label}`);
};

const startLauncher = (tree, env) => {
  const child = spawn('bash', [join(tree, 'runlocal.sh'), 'frontend'], { env, stdio: ['ignore', 'ignore', 'pipe'] });
  let stderr = '';
  child.stderr.on('data', (chunk) => { stderr += chunk; });
  const exited = new Promise((resolve) => { child.once('exit', (code) => resolve({ code, stderr })); });
  return { child, exited };
};

void test('a second launch stops the earlier run and takes over its port', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'scoop-runlocal-restart.'));
  const port = await freePort();
  const tree = await launcherTree(directory);
  const env = {
    ...process.env,
    FRONTEND_PORT: String(port),
    PATH: `${join(directory, 'bin')}:${process.env.PATH}`,
    RUNLOCAL_STATE_DIR: join(directory, 'state'),
  };
  const first = startLauncher(tree, env);
  let second;
  try {
    await waitFor(() => isListening(port), 'the first run to listen');
    second = startLauncher(tree, env);
    const firstExit = await first.exited;
    assert.notEqual(firstExit.code, null, 'the first launcher exits once its server is stopped');
    await waitFor(() => isListening(port), 'the second run to listen');
    const records = await readdir(join(directory, 'state'));
    assert.deepEqual(records, [`${second.child.pid}.pids`], 'only the live run keeps a record');
  } finally {
    first.child.kill('SIGTERM');
    second?.child.kill('SIGTERM');
    await second?.exited;
    await rm(directory, { recursive: true, force: true });
  }
});

void test('a port held by another program fails with its owner instead of half-starting', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'scoop-runlocal-busy.'));
  const port = await freePort();
  const tree = await launcherTree(directory);
  const blocker = createServer().listen(port, '127.0.0.1');
  try {
    const { exited } = startLauncher(tree, {
      ...process.env,
      FRONTEND_PORT: String(port),
      PATH: `${join(directory, 'bin')}:${process.env.PATH}`,
      RUNLOCAL_STATE_DIR: join(directory, 'state'),
    });
    const { code, stderr } = await exited;
    assert.equal(code, 1);
    assert.match(stderr, new RegExp(`Port ${port} for the frontend is in use`, 'u'));
  } finally {
    blocker.close();
    await rm(directory, { recursive: true, force: true });
  }
});
