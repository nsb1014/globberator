# Testing

- An error about someone's input is data first: a stable code, the path, the
  value received and what is allowed. The sentence is built for reading and can
  change at any time.
- Tests check the data and the effect: the code, path and values, and that nothing
  was written. No test matches a sentence.
- A test for a bug must fail without the fix. Its expected result comes from the
  exported file, known math or a second source, never from the code being tested.
- Test the exported file at every detail level and on both sides. Don't trust
  the report of the code you're testing.
- Passing tests do not prove visual quality. Review the result in motion and from
  useful angles against the requested asset. The owner judges looks.
- Compare creative trials fairly: same task, model/effort, time and comparable
  references; separate first install, build/review, authoring, and final quality.
- Test what changed. Group small fixes, so the full suite runs once per batch.
- Never skip or loosen a test to get a pass.
