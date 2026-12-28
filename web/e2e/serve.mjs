// Builds the program, makes a demo chain, and serves it until stopped.
import { execFileSync, spawn } from 'node:child_process';
import { rmSync } from 'node:fs';
import path from 'node:path';

const port = process.argv[2];
const root = path.resolve(import.meta.dirname, '../..');
const work = path.join(root, 'target/e2e');
const run = (...args) => execFileSync('cargo', args, { cwd: root, stdio: 'inherit' });

execFileSync('pnpm', ['build'], { cwd: path.join(root, 'web'), stdio: 'inherit', shell: process.platform === 'win32' });
run('build', '--bin', 'blockreader');
rmSync(work, { recursive: true, force: true });
run('run', '--example', 'demo_chain', '--', path.join(work, 'blocks'));

const program = path.join(root, 'target/debug', process.platform === 'win32' ? 'blockreader.exe' : 'blockreader');
const options = { blocks: path.join(work, 'blocks'), data: path.join(work, 'data'), network: 'regtest', listen: `0.0.0.0:${port}`, poll: '1' };
const child = spawn(
  program,
  Object.entries(options).flatMap(([name, value]) => [`--${name}`, value]),
  { stdio: 'inherit' },
);
for (const signal of ['SIGTERM', 'SIGINT']) process.on(signal, () => child.kill('SIGTERM'));
child.on('exit', code => process.exit(code ?? 0));
