import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { access } from "node:fs/promises";
import { promisify } from "node:util";
import { test } from "node:test";

const execute = promisify(execFile);

void test("test PostgreSQL is private, disposable, and preserves command failures", async () => {
  const env = { ...process.env };
  delete env.DATABASE_URL;
  const { stdout } = await execute("scripts/with-test-postgres", [
    "bash", "-c", "psql \"$DATABASE_URL\" -XAtc \"SELECT current_setting('data_directory'), current_setting('listen_addresses'), current_setting('fsync')\"",
  ], { env });
  const [directory, addresses, fsync] = stdout.trim().split("|");
  assert.match(directory, /^\/tmp\/thesis-test-pg\.[^/]+\/data$/u);
  assert.equal(addresses, "");
  assert.equal(fsync, "off");
  await assert.rejects(access(directory), { code: "ENOENT" });
  await assert.rejects(execute("scripts/with-test-postgres", ["bash", "-c", "exit 7"], { env }), { code: 7 });
});
