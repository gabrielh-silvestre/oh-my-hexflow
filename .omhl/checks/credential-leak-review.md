Have the `oh-my-hexflow:security-reviewer` trace every credential the change touches: where it comes from, who receives it and where it may be written. Flag a credential that:
- is hard-coded in code, tests, fixtures, examples or configuration, or is present in the commits of the change;
- reaches a child process that does not need it, including by inheriting the whole environment;
- is passed as a command-line argument, where other processes can read it;
- appears in a log, an error message, a stored output, a report or a record of the graph;
- is sent to a host other than the one the action needs.

Report the file, the line and the kind of credential, never its value. Fix every finding before the PR; a credential that was already pushed is also revoked.
