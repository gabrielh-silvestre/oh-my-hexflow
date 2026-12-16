import type http from 'node:http';

export function sendText(
  res: http.ServerResponse,
  statusCode: number,
  body: string,
  headers: http.OutgoingHttpHeaders = {},
): void {
  res.writeHead(statusCode, { ...headers, 'Content-Type': 'text/plain; charset=utf-8' });
  res.end(body);
}
