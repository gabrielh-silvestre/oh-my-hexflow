# Test rule: unit

A unit test exercises one unit in isolation. Classify a test by what it exercises, not by its folder; a project's own criterion, when declared, wins.

A unit test exists only for a critical spot. A spot is critical when it is:

1. logic with many branches or edge cases that integration tests cannot reach cheaply (parser, validator, calculation, state machine);
2. money, security or data loss;
3. the exact spot of a fixed bug;
4. a spot that changes often in the repository history.

How often a spot changes is evidence you read in the repository history and judge against the rest of the repository; there is no fixed numeric threshold.

A project may declare other critical spots in its instructions, which add to these criteria.
