Issue backlog for the General Bots Vibe CLI
==========================================

Each .md file in this directory is a self-contained specification for one
capability gap. A weak model should be able to implement a file top to bottom
without asking questions.

Filing
------

    GITHUB_TOKEN=... python3 scripts/file_issues.py
    python3 scripts/file_issues.py --dry-run

The script reads the first "# Title" line as the issue title and files the rest
as the body. It skips titles that already exist, so it is safe to re-run.

Order
-----

Start with P0 files, then P1, then P2/P3. Respect the "Depends on" line at the
top of each file. The machine-readable order is in manifest.json.

Definition of done for every issue
----------------------------------

- cargo build and cargo test are clean.
- No unwrap/expect/panic/todo in production paths.
- New behaviour is covered by the tests listed in the issue.
- The issue's acceptance checklist is fully ticked.
- Documentation and examples are updated with the change.

Existing issues
---------------

The repository already has issues 1-7 open. Several overlap with these specs
(TUI skeleton, command system, provider trait). Read them before starting and
close or fold them when the corresponding spec lands.
