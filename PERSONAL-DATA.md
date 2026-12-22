# Personal data

No personal data stands in this repository: not a person's name, handle or account id, not a mail address,
telephone number, home path under a person's account, host name, domain, device or private network address,
not a room member's display name or id, not a company's name, not a line of an actual conversation, and not
the name of a file on an actual disk. None of them stands in code, a comment, a document, a test fixture or a
commit message.

## What to write instead

- **A value belongs to the installation that holds it.** An address, a host, a path, a port and a credential
  are read from a settings file or the environment; the code that reads one never carries its value.
- **An example is neutral and takes no such form.** A person is `member-a` or `tester`, an account is a small
  number such as `2`, an agent is `agent-a`, and a title is written for the test (`Pilot`, `Trailer`). A sample
  mail address, telephone number, home path or token is not written at all, even with a made-up value.
- **A credential is never committed.** A token, a key and a password are configuration; one that has leaked
  is replaced and is not quoted in a document, a test or a commit message.

## The values the repository allows

None. No name, address, path or credential is admitted as an exception; what differs by person, room, host
or deployment is configuration its consumer passes in.

## The check

The testbed's `personal-data` check, declared under `[check] quick` in `testbed.toml`, reads every file git
tracks or would track for the forms its policy names; the testbed's `docs/checks.md` states them and what they
let stand. The rule above is wider than the check, and a writer follows the rule itself.
