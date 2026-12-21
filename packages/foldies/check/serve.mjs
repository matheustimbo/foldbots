// Builds the gallery and serves it on a free local port, for the capture and frame checks.
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createServer } from 'node:net';
import { fileURLToPath } from 'node:url';

const dir = fileURLToPath(new URL('..', import.meta.url));
const vite = fileURLToPath(new URL('../node_modules/vite/bin/vite.js', import.meta.url));

async function freePort() {
  const probe = createServer().listen(0, '127.0.0.1');
  await once(probe, 'listening');
  const { port } = probe.address();
  probe.close();
  await once(probe, 'close');
  return port;
}

async function run(args) {
  const child = spawn(process.execPath, [vite, ...args], { cwd: dir, stdio: 'inherit' });
  const [code] = await once(child, 'exit');
  if (code !== 0) throw new Error(`vite ${args[0]} exited with ${code}`);
}

export async function serveGallery() {
  await run(['build', '--logLevel', 'warn']);
  const port = await freePort();
  const server = spawn(process.execPath, [vite, 'preview', '--port', String(port), '--strictPort'], { cwd: dir, stdio: 'ignore' });
  const url = `http://127.0.0.1:${port}/`;
  const stop = async () => {
    if (server.exitCode !== null) return;
    server.kill('SIGTERM');
    await once(server, 'exit');
  };
  for (let i = 0; i < 100; i++) {
    try {
      if ((await fetch(url)).ok) return { url, stop };
    } catch {
      await new Promise(r => setTimeout(r, 100));
    }
  }
  await stop();
  throw new Error(`the gallery did not answer at ${url}`);
}

export function chromiumPath() {
  const path = process.env.FOLDIES_CHROMIUM;
  if (!path) throw new Error('Set FOLDIES_CHROMIUM to a Chromium or Chrome binary, for example /usr/bin/chromium');
  return path;
}
