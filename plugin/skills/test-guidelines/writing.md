# Test rule: writing

- Each test checks one behavior only; several asserts are fine when they belong to the same behavior.
- The title follows "it should <behavior>" and is understood without outside context (no internal identifier, no ticket number). The title's language follows the neighboring tests and, with no neighbor, is English.
- The body has three blocks separated by a blank line (arrange, act, assert), with no comment marking the phase.
- The assert uses the library's ready-made matcher and asserts the observable result, without digging a value out of a mock or object.
- Before creating a mock or helper, reuse an existing one; a shared helper or setup is born only with 3 or more real repetitions.
- A comment in a test only explains the why that the code and the title do not show.
