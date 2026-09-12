# Security Policy

## Reporting a Vulnerability

Report privately through [GitHub Security Advisories](https://github.com/lumina-rs/lumina-builder/security/advisories/new) — the **Report a vulnerability** button on the Security tab. Please don't open a public issue for a security problem.

Include what you'd want if you were fixing it: what happens, the smallest input or sequence that triggers it, and what you think the impact is. A proof of concept helps and is never required.

This is a small project, so expect a person rather than a process: an acknowledgement within a few days, and an honest answer about severity and timing rather than a promised SLA. If a report turns out to be a plain bug, it moves to the public tracker with credit.

## What Counts

The builder opens project files it did not create — they are deserialized as JSON — and drives a real build of the project it has open. Treat as a vulnerability:

- **Anything a project file can do beyond describing a UI.** Opening someone else's `.json` project should never execute code, read files outside the project, or write outside it.
- **Deserialization that panics or over-allocates** on a malformed or hostile project file.
- **Escapes from the project directory** in asset paths, export paths, or anything else a project file can name.
- **Anything reachable from a build the builder starts** on behalf of an opened project.

Reports that don't count: a crash from a project file you wrote yourself and can edit, and anything requiring you to already be running arbitrary code as the same user.

## Supported Versions

Pre-1.0 and unreleased. Fixes land on `main`; there are no maintained release branches to backport to.
