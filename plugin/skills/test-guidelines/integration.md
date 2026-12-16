# Test rule: integration

An integration test exercises the public interface inside the process, with the real local environment and test doubles for outside services. Classify a test by what it exercises, not by its folder; a project's own criterion, when declared, wins.

Each behavior of the spec (each CMP, derived from the premises) has at least one integration test, covering the happy path and each failure path the spec declares for it.

An integration test talks to nothing outside the process (network, provider, third-party service): that is replaced by a test double. The temporary local disk, local command-line tools (such as git) and the SQLite database are part of the environment and are used for real. By default, the network, providers, third-party services and servers with shared state (another database, a queue) are replaced by a test double.
