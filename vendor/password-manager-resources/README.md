# Apple's password manager resources

`password-rules.json` is `quirks/password-rules.json` of
<https://github.com/apple/password-manager-resources>, as it is there: what
sites ask of a password, for those that do not say it in their pages. It is
under the MIT licence in `LICENSE.md`. The password generator reads it: see
`crates/core/src/passwords/password_rules.rs`.

`shared-credentials.json` and `shared-credentials-historical.json` say which
sites share their accounts (`crates/core/src/passwords/linked.rs`), and
`change-password-URLs.json` where sites change passwords
(`crates/core/src/passwords/change_password.rs`).

They are of the commit in `COMMIT`. `sh scripts/update-password-rules.sh` takes
the latest, and the tests of `browser-core` check that every rule in it can
be read and met.
