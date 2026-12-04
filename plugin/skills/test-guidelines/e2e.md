# Test rule: e2e

An e2e test goes through the system's real entry point (CLI, API, UI) along a journey that chains several behaviors of the spec. Classify a test by what it exercises, not by its folder; a project's own criterion, when declared, wins.

It covers the happy path of each journey and the errors the spec already declares as expected; it does not try to cover every failure, but to lock the behavior against regression.

It uses the infrastructure the project controls (database, files, its own services); only a third-party service outside the project's control is replaced by a test double or sandbox.
