# Security policy

## Report a problem

Do not open a public issue for a security problem.

1. Open the **Security** tab of this repository.
2. Click **Report a vulnerability**.
3. Describe the problem and how to repeat it.

Do not attach real bank statements or real account data. Use made-up data.

You get a first reply in 7 days. We tell you when the fix is ready. We name you in the release notes if you want it.

## Supported versions

Only the latest release gets security fixes.

## What Bahi does with your data

- Bahi runs on your computer. It sends no data to a server.
- Bahi keeps your rows in a SQLite database file. The database is not encrypted.
- Bahi never saves a statement password. It holds the password only until it reads the file.
- A backup file (`bahi_backup.toml`) has full account numbers. It is not encrypted. Keep it private.

## In scope

- A bug that makes Bahi write a statement password to disk, to a log, or to the network.
- A bug that makes Bahi send data off your computer.
- A malformed PDF or TXT statement that crashes Bahi or runs code.
- A malformed backup file that damages data or runs code.
- A flaw in the release build that puts wrong or unsafe files in a release.

## Out of scope

- Access to the database or a backup by a person who already has access to your user account.
- The fact that the database and backups are not encrypted. This is a known limit.
- A problem in a dependency with no way to reach it from Bahi.
