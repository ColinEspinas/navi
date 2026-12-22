//! The dialog that brings logins from elsewhere: it says how to export them
//! to a file there, then takes the file. No other program's own files are
//! read.

/// Where logins come from, and what to do there.
pub struct Source {
    pub name: &'static str,
    /// What to do there, in order, before the file is chosen here.
    pub steps: &'static [&'static str],
}

/// Read on 21 December 2026 in each maker's help, or in the code of those
/// that publish it. Arc documents none: its step says what to look for.
pub const SOURCES: &[Source] = &[
    Source {
        name: "Chrome",
        steps: &[
            "In Chrome, open Google Password Manager, then its Settings.",
            "Next to Export passwords, choose Download file.",
        ],
    },
    Source {
        name: "Safari and Apple Passwords",
        steps: &[
            "Open the Passwords app on your Mac.",
            "Choose File > Export All Passwords to File, then Export Passwords.",
        ],
    },
    Source {
        name: "Firefox",
        steps: &[
            "In Firefox, open the menu and choose Passwords.",
            "Open the ⋯ menu there and choose Export Passwords.",
        ],
    },
    Source {
        name: "Arc",
        steps: &["In Arc's password settings, look for Export passwords."],
    },
    Source {
        name: "Edge",
        steps: &[
            "In Edge, open the ⋯ menu and choose Passwords.",
            "Open the ⋯ menu there and choose Export passwords.",
        ],
    },
    Source {
        name: "1Password",
        steps: &[
            "In the 1Password app, choose Export, then your account. It is in the File menu on a \
             Mac, and in the ⋯ menu on Windows.",
            "Choose CSV, then Export Data.",
        ],
    },
    Source {
        name: "Bitwarden",
        steps: &[
            "In Bitwarden's web app, open Settings > Export.",
            "Choose .csv as the file format, not .json.",
        ],
    },
    Source {
        name: "Proton Pass",
        steps: &[
            "In Proton Pass, open Settings > Export.",
            "Choose CSV, then export.",
        ],
    },
    Source {
        name: "LastPass",
        steps: &[
            "In the LastPass extension, open Account > Fix a problem yourself > Export vault items.",
            "Choose Export data for use anywhere. One-time codes are not in the file.",
        ],
    },
    Source {
        name: "Dashlane",
        steps: &[
            "In Dashlane, open Settings > Export data and choose Export to CSV.",
            "Open the .zip it gives. The file to choose is credentials.csv.",
        ],
    },
    Source {
        name: "Keeper",
        steps: &[
            "In Keeper, open your account's Settings, then Export.",
            "Choose CSV, then Export Now.",
        ],
    },
    Source {
        name: "Somewhere else",
        steps: &["Export your logins there to a CSV file."],
    },
];

/// The last step of each.
pub const LAST_STEP: &str =
    "Choose the file here, then delete it: anyone who opens it can read your passwords.";

/// The name to say the logins came from, for the source at `chosen`: none
/// for the last, which names nothing.
pub fn named(chosen: usize) -> Option<&'static str> {
    (chosen + 1 < SOURCES.len())
        .then(|| SOURCES.get(chosen).map(|source| source.name))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_source_says_what_to_do_in_plain_words() {
        for source in SOURCES {
            assert!(!source.steps.is_empty());
            for step in source.steps {
                assert!(step.ends_with('.') && !step.contains("Navi"), "{step}");
            }
        }
        assert_eq!(named(0), Some("Chrome"));
        assert_eq!(named(SOURCES.len() - 1), None);
    }
}
