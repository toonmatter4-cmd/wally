# Rules for working on Wally

## The owner
The owner has no coding experience. Use plain English. When they must do something, give exact clicks or commands and say what they should see.

## How to work
- `SPEC.md` is the source of truth. Read it before every task.
- Build one step from section 9 at a time. Show a plan and wait for approval before writing code.
- Do not add features or change behaviour that SPEC.md does not ask for. If something is unclear, ask.
- `reference/` holds Sally and Tally. Read and port from them. Never edit or commit that folder.
- Old comments in Tally disagree about whether Panic wipes the audio buffer. Do not trust comments; prove behaviour with a test.

## Quality
- Before saying a step is done, run: `npm test`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
- Port the existing tests along with the code.
- End each step with: what was built, what was tested, what was NOT tested, and a short checklist the owner can follow by hand.
- Never claim capture hiding, a real phone or a real meeting works unless the owner confirmed it.

## Safety
- Never put API keys in code, files, logs or commits.
- Never save audio or screenshots to disk.
- Network calls only to the configured AI providers and the GitHub update check.
- Pin dependency versions.

## Git
- Commit after each approved step with a clear message.
- Use the Git identity already set in this folder. Do not change it.
- Ask before pushing. Never force-push.
