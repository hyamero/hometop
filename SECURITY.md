# Security

hometop reads usage logs from your machine, lists local processes and ports, and
can stop a dev server or remove a git worktree when you confirm it. If you find
a way it could leak data, run something it shouldn't, or act without that
confirmation, please report it privately.

## Reporting a vulnerability

Use GitHub's
[private vulnerability reporting](https://github.com/hyamero/hometop/security/advisories/new).
Please don't open a public issue. Include the version (`hometop -v`), your OS,
and the steps to reproduce.

You'll get a reply within a week. Once a fix is released, the advisory is
published with credit to you, unless you'd rather stay anonymous.

## Supported versions

Fixes go into the latest release. Update with `npm install -g hometop@latest`,
or run `npx hometop@latest`.
