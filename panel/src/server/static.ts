import fs from 'node:fs';
import type http from 'node:http';
import path from 'node:path';
export interface SeaApi {
  isSea(): boolean;
  getAssetKeys(): string[];
  getRawAsset(key: string): ArrayBuffer;
}

export interface StaticSource {
  readFile(relativePath: string): Uint8Array | null;
}

const MIME_TYPES: Record<string, string> = {
  '.css': 'text/css; charset=utf-8',
  '.html': 'text/html; charset=utf-8',
  '.ico': 'image/x-icon',
  '.js': 'application/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.mjs': 'application/javascript; charset=utf-8',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.ttf': 'font/ttf',
  '.txt': 'text/plain; charset=utf-8',
  '.woff': 'font/woff',
  '.woff2': 'font/woff2',
};

function contentTypeFor(filePath: string): string {
  const ext = path.extname(filePath).toLowerCase();
  return MIME_TYPES[ext] ?? 'application/octet-stream';
}

function isInsideRoot(root: string, target: string): boolean {
  return target === root || target.startsWith(root + path.sep);
}

function resolveRegularFile(root: string, candidate: string): string | null {
  try {
    const real = fs.realpathSync(candidate);
    if (!isInsideRoot(root, real)) {
      return null;
    }
    const stats = fs.statSync(real);
    return stats.isFile() ? real : null;
  } catch {
    return null;
  }
}

export function createDiskSource(staticDir: string): StaticSource {
  const resolvedRoot = fs.realpathSync(staticDir);
  return {
    readFile(relativePath: string): Uint8Array | null {
      const candidate = path.resolve(resolvedRoot, relativePath);
      if (!isInsideRoot(resolvedRoot, candidate)) {
        return null;
      }
      const existing = resolveRegularFile(resolvedRoot, candidate);
      return existing === null ? null : fs.readFileSync(existing);
    },
  };
}

export function createSeaSource(sea: SeaApi): StaticSource {
  const keys = new Set(sea.getAssetKeys());
  return {
    readFile(relativePath: string): Uint8Array | null {
      if (!keys.has(relativePath)) {
        return null;
      }
      return new Uint8Array(sea.getRawAsset(relativePath));
    },
  };
}

function sendBytes(res: http.ServerResponse, filePath: string, body: Uint8Array): void {
  res.writeHead(200, {
    'Content-Type': contentTypeFor(filePath),
    'Content-Length': String(body.byteLength),
    'Cache-Control': 'no-cache',
  });
  res.end(body);
}

export function createStaticHandler(
  source: StaticSource,
): (pathname: string, res: http.ServerResponse) => void {
  const indexBytes = source.readFile('index.html');
  if (indexBytes === null) {
    throw new Error('missing index.html in static source');
  }

  return (pathname: string, res: http.ServerResponse): void => {
    let decoded: string;
    try {
      decoded = decodeURIComponent(pathname);
    } catch {
      res.writeHead(400, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Bad Request');
      return;
    }

    if (decoded.includes('\0')) {
      res.writeHead(400, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Bad Request');
      return;
    }

    const relative = decoded.replace(/^\/+/, '');
    if (relative === '') {
      sendBytes(res, 'index.html', indexBytes);
      return;
    }

    const normalized = path.posix.normalize(relative);
    if (normalized === '..' || normalized.startsWith('../')) {
      res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Not Found');
      return;
    }

    const body = source.readFile(normalized);
    if (body !== null) {
      sendBytes(res, normalized, body);
      return;
    }

    // SPA routes (including segments with dots like /guidelines/a.b) fall back to index.html.
    sendBytes(res, 'index.html', indexBytes);
  };
}
