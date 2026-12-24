# Contributing

Thanks for helping make archives safer.

- Write everything in English: user interface text, command output,
  documentation, examples, comments and commit messages.
- Keep examples generic. Never commit real archives, credentials or personal data.
- Safety changes need a test with a malicious fixture (path escape, link,
  duplicate, bomb) plus a benign control that still extracts.
- Format changes need a create → list → test → extract round-trip test.
- Never weaken an extraction guard to make an archive pass. Report the
  refusal instead; strictness is the feature.
- Run `cargo test` before opening a pull request.
