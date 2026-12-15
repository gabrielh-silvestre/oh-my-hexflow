import { resolvePaths, validateLlmStartup } from "./resolve.ts";
import { createAppContext } from "./app-context.ts";
import { createHttpServer } from "./http-server.ts";
import { logEvent } from "./log.ts";
import { installRequestInfrastructure } from "./routes-requests.ts";

async function main(): Promise<void> {
  const paths = resolvePaths();
  validateLlmStartup();
  const ctx = await createAppContext(paths);

  const server = createHttpServer(ctx);
  let exiting = false;
  const onSignal = () => {
    if (exiting) return;
    exiting = true;
    server.closeAllConnections();
    ctx.shutdown();
    server.close(() => {
      process.exit(0);
    });
  };
  process.once("SIGINT", onSignal);
  process.once("SIGTERM", onSignal);

  await new Promise<void>((resolve, reject) => {
    server.listen(paths.port, "127.0.0.1", () => resolve());
    server.on("error", reject);
  });
  const addr = server.address();
  const effectivePort =
    typeof addr === "object" && addr ? addr.port : paths.port;
  ctx.effectivePort = effectivePort;

  const changeRequestsPath = installRequestInfrastructure(paths.tenant);
  logEvent({
    event: "server_started",
    tenant: paths.tenant,
    port: effectivePort,
    dbPath: paths.effectiveDbPath,
    changeRequestsPath,
  });
  console.log(
    `claude mcp add --transport http omhl-panel-${paths.tenant} http://127.0.0.1:${effectivePort}/mcp`,
  );
}

main().catch((e) => {
  console.error(JSON.stringify({ error: { code: "startup-failed", message: String(e) } }));
  process.exit(1);
});