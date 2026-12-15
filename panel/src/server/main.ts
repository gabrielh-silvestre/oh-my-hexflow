import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import type { SeaApi, StaticSource } from './static.ts';

import type { SnapshotError } from '../contract/snapshot.ts';
import { ReaderError } from '../reader/error.ts';
import { resolveLaunchInputs } from '../reader/locate.ts';
import { readSnapshot } from '../reader/snapshot.ts';
import { createDiskSource, createSeaSource, createStaticHandler } from './static.ts';

const HOST = '127.0.0.1';
const STATIC_DIR = path.resolve(import.meta.dirname, '../../dist/browser/browser');

function sanitizeTerminalText(text: string): string {
  let out = '';
  for (const ch of text) {
    const code = ch.codePointAt(0);
    if (code !== undefined && ((code >= 0x00 && code <= 0x1f) || (code >= 0x7f && code <= 0x9f))) {
      out += `\\u${code.toString(16).padStart(4, '0')}`;
    } else {
      out += ch;
    }
  }
  return out;
}

function formatError(error: unknown): string {
  if (error instanceof ReaderError) {
    return `${error.code}: ${error.message}`;
  }
  return error instanceof Error ? error.message : String(error);
}

function sendJson(res: http.ServerResponse, statusCode: number, payload: unknown): void {
  const body = JSON.stringify(payload);
  res.writeHead(statusCode, {
    'Content-Type': 'application/json; charset=utf-8',
    'Content-Length': String(Buffer.byteLength(body)),
    'Cache-Control': 'no-store',
  });
  res.end(body);
}

function launchBrowser(command: string, url: string, onError?: () => void): void {
  try {
    const child = spawn(command, [url], { detached: true, stdio: 'ignore' });
    child.on('error', () => {
      onError?.();
    });
    child.unref();
  } catch {
    onError?.();
  }
}

function openBrowser(url: string): void {
  launchBrowser('explorer.exe', url, () => {
    launchBrowser('xdg-open', url);
  });
}

function resolveStaticSource(): StaticSource {
  const sea = process.getBuiltinModule('node:sea') as SeaApi | undefined;
  if (sea?.isSea() === true) {
    return createSeaSource(sea);
  }
  if (!fs.existsSync(path.join(STATIC_DIR, 'index.html'))) {
    console.error(`missing compiled browser assets in ${STATIC_DIR}; run npm run build first`);
    process.exit(1);
  }
  return createDiskSource(STATIC_DIR);
}

function main(): void {
  let config;
  try {
    config = resolveLaunchInputs(process.argv.slice(2), process.cwd(), process.env);
    // Validate that the database is readable before binding a port.
    readSnapshot(config);
  } catch (error) {
    console.error(sanitizeTerminalText(formatError(error)));
    process.exit(1);
  }

  const serveStatic = createStaticHandler(resolveStaticSource());
  let expectedHost = '';

  const server = http.createServer((req, res) => {
    if (req.headers.host !== expectedHost) {
      res.writeHead(403, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Forbidden');
      return;
    }

    if (req.method !== 'GET') {
      res.writeHead(405, {
        Allow: 'GET',
        'Content-Type': 'text/plain; charset=utf-8',
      });
      res.end('Method Not Allowed');
      return;
    }

    let pathname: string;
    try {
      pathname = new URL(req.url ?? '/', `http://${expectedHost}`).pathname;
    } catch {
      res.writeHead(400, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Bad Request');
      return;
    }

    if (pathname === '/api/snapshot') {
      try {
        const snapshot = readSnapshot(config);
        sendJson(res, 200, snapshot);
      } catch (error) {
        const errPayload: SnapshotError =
          error instanceof ReaderError
            ? { code: error.code, message: error.message }
            : { code: 'snapshot-error', message: formatError(error) };
        sendJson(res, 500, errPayload);
      }
      return;
    }

    serveStatic(pathname, res);
  });

  const shutdown = (): void => {
    server.close(() => {
      process.exit(0);
    });
    server.closeAllConnections();
  };

  process.on('SIGINT', shutdown);
  process.on('SIGTERM', shutdown);

  server.listen(0, HOST, () => {
    const address = server.address();
    if (address === null || typeof address === 'string') {
      console.error('failed to bind loopback address');
      process.exit(1);
    }
    expectedHost = `${HOST}:${String(address.port)}`;
    const url = `http://${expectedHost}`;
    console.log(url);
    openBrowser(url);
  });
}

main();
