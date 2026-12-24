# Security

Please report security problems [in private](https://github.com/RemArrow/saphirre-os/security/advisories/new), not in a public issue.
Say what an attacker could do and how to see it. You get an answer within a week. This is a small project without money for rewards;
whoever finds something is named with the fix, if they want.

What is ours: everything in this repository, above all the installer, `saphirre-update`, `saphirre-snapshot`, `saphirre-bundle`,
`saphirre-rice` (rices of kind "theme" must not be able to run anything), the login session, and Facet's Rust code.

What is not: other packages come unchanged from Arch Linux. Report problems in them to [Arch](https://security.archlinux.org) or to their
makers. Problems that KWin has too belong to [KDE](https://kde.org/info/security/); tell us as well, because Facet needs the fix.

Good to know:

- Our packages and their lists are signed. The key's fingerprint is in `packages/saphirre-keyring/saphirre-trusted`.
- Updates follow Arch a few days behind. `tools/advance.sh --security` shows whether a serious fix waits, and then it goes out sooner.
- Secure Boot is not supported yet. The boot partition is never encrypted, so encryption protects against a stolen computer, not
  against someone who changes it and gives it back.
