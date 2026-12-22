//! Tests of `login_fields.js`, which tells the fields of a login apart, on
//! the shapes forms have on the web. The script is run as it is, in QuickJS.

use rquickjs::{Context, Runtime};

const SCRIPT: &str = include_str!("login_fields.js");

/// A field, as a line of attributes: `password name=pw autocomplete=…`. The
/// first word is its type.
fn field(line: &str) -> serde_json::Value {
    let mut field = serde_json::json!({
        "type": "text", "autocomplete": "", "name": "", "id": "", "label": "",
        "maxlength": -1, "width": 240, "value": "", "masked": false, "inputmode": "",
    });
    for (at, part) in line.split_whitespace().enumerate() {
        match part.split_once('=') {
            Some((name @ ("maxlength" | "width"), value)) => {
                field[name] = value.parse::<i64>().expect("a number").into();
            }
            // Spaces of a value are written `_`, and `~` stands for `_`.
            Some((name, value)) => {
                field[name] = value.replace('_', " ").replace('~', "_").into();
            }
            None if at == 0 => field["type"] = part.into(),
            None => field["masked"] = true.into(),
        }
    }
    field
}

fn run(call: &str) -> String {
    let runtime = Runtime::new().expect("a runtime");
    let context = Context::full(&runtime).expect("a context");
    let script = format!("JSON.stringify((({SCRIPT})()).{call})");
    context.with(|cx| {
        cx.eval::<String, _>(script)
            .unwrap_or_else(|_| panic!("{call}: {:?}", cx.catch()))
    })
}

fn fields(lines: &[&str]) -> String {
    serde_json::Value::from(lines.iter().map(|line| field(line)).collect::<Vec<_>>()).to_string()
}

/// The kind of the form, then the places of its name, of its current
/// password, of the new one and of the new one again.
fn told(about: &str, lines: &[&str]) -> (String, [i64; 4]) {
    let about = serde_json::Value::from(about);
    let found: serde_json::Value =
        serde_json::from_str(&run(&format!("classify({}, {about})", fields(lines))))
            .expect("what was found");
    let place = |name: &str| found[name].as_i64().expect("a place");
    (
        found["kind"].as_str().expect("a kind").to_string(),
        ["username", "current", "fresh", "confirm"].map(place),
    )
}

#[track_caller]
fn is(about: &str, lines: &[&str], kind: &str, places: [i64; 4]) {
    assert_eq!(told(about, lines), (kind.to_string(), places), "{lines:?}");
}

#[test]
fn a_form_to_sign_in_has_a_name_and_a_password() {
    is(
        "Sign in",
        &[
            "email name=email autocomplete=username",
            "password name=password autocomplete=current-password",
        ],
        "signin",
        [0, 1, -1, -1],
    );
    // WordPress, and a form that says nothing of itself.
    is(
        "Log In",
        &["text name=log id=user~login", "password name=pwd"],
        "signin",
        [0, 1, -1, -1],
    );
    is("", &["text", "password"], "signin", [0, 1, -1, -1]);
    // Asked again for the password alone.
    is(
        "Confirm it is you",
        &["password name=password"],
        "signin",
        [-1, 0, -1, -1],
    );
    // The page shows the password: the field is of text now.
    is(
        "Log in",
        &["text name=user", "text masked name=pass"],
        "signin",
        [0, 1, -1, -1],
    );
    // A code asked with the password is no part of the name.
    is(
        "Sign in",
        &["text name=user", "text name=otp", "password name=pass"],
        "signin",
        [0, 2, -1, -1],
    );
}

#[test]
fn a_form_to_sign_up_asks_for_a_new_password() {
    is(
        "Create account",
        &[
            "text name=name",
            "email name=email",
            "password name=password autocomplete=new-password",
        ],
        "signup",
        [1, -1, 2, -1],
    );
    is(
        "Join",
        &[
            "text name=username",
            "password name=password1",
            "password name=password2 label=Password_confirmation",
        ],
        "signup",
        [0, -1, 1, 2],
    );
    is(
        "Register",
        &["email name=email", "password name=pass"],
        "signup",
        [0, -1, 1, -1],
    );
    is(
        "",
        &["email name=email", "password name=a", "password name=b"],
        "signup",
        [0, -1, 1, 2],
    );
    is(
        "",
        &[
            "email name=email autocomplete=username",
            "password name=p autocomplete=new-password",
            "password name=q autocomplete=new-password",
        ],
        "signup",
        [0, -1, 1, 2],
    );
    // A page that offers both is one to sign in: nothing is lost there.
    is(
        "Sign in or sign up",
        &["email name=email", "password name=pass"],
        "signin",
        [0, 1, -1, -1],
    );
    // A new password after "forgot it", with no name.
    is(
        "Reset your password",
        &[
            "password name=new-password",
            "password name=confirm-password",
        ],
        "signup",
        [-1, -1, 0, 1],
    );
}

#[test]
fn a_form_to_change_a_password_asks_for_both() {
    let whole = [
        "password name=current autocomplete=current-password",
        "password name=new autocomplete=new-password",
        "password name=again autocomplete=new-password",
    ];
    is("Change password", &whole, "change", [-1, 0, 1, 2]);
    is(
        "",
        &["password name=a", "password name=b", "password name=c"],
        "change",
        [-1, 0, 1, 2],
    );
    is(
        "",
        &["password name=oldPassword", "password name=newPassword"],
        "change",
        [-1, 0, 1, -1],
    );
    is(
        "",
        &["password name=a", "password name=b"],
        "change",
        [-1, 0, 1, -1],
    );
    // The new one first, the current one last, as some sites ask it.
    is(
        "Update password",
        &[
            "password name=new~password",
            "password name=confirm~password",
            "password name=current~password",
        ],
        "change",
        [-1, 2, 0, 1],
    );
    is(
        "Changer le mot de passe",
        &[
            "password label=Ancien_mot_de_passe",
            "password label=Nouveau_mot_de_passe",
            "password label=Confirmer",
        ],
        "change",
        [-1, 0, 1, 2],
    );
    is(
        "Passwort ändern",
        &[
            "password label=Aktuelles_Passwort",
            "password label=Neues_Passwort",
            "password label=Neues_Passwort_wiederholen",
        ],
        "change",
        [-1, 0, 1, 2],
    );
}

#[test]
fn the_first_of_two_steps_asks_for_the_name_alone() {
    // Google, Microsoft, Amazon, Apple.
    is(
        "Sign in",
        &["email name=identifier id=identifierId autocomplete=username"],
        "name",
        [0, -1, -1, -1],
    );
    is(
        "Sign in",
        &["email name=loginfmt autocomplete=username_webauthn"],
        "name",
        [0, -1, -1, -1],
    );
    is(
        "Sign in",
        &["email name=email id=ap~email"],
        "name",
        [0, -1, -1, -1],
    );
    is(
        "Sign in to Apple Account",
        &["text id=account~name~text~field label=Email_or_Phone_Number"],
        "name",
        [0, -1, -1, -1],
    );
    for (about, line) in [
        ("Subscribe to our newsletter", "email name=email"),
        ("Search", "text name=q"),
        ("Contact us", "email name=email"),
        ("", "email name=email"),
        ("Log in to vote. Search", "text name=user-search"),
    ] {
        is(about, &[line], "", [-1, -1, -1, -1]);
    }
}

#[test]
fn what_is_masked_and_no_password_is_not_one() {
    is(
        "Pay",
        &["text name=cardnumber", "password name=cvc maxlength=4"],
        "",
        [-1, -1, -1, -1],
    );
    is(
        "Verify",
        &["password name=otp maxlength=6"],
        "",
        [-1, -1, -1, -1],
    );
    is("", &["password name=ssn"], "", [-1, -1, -1, -1]);
}

fn code(line: &str, others: &[&str]) -> bool {
    let mut all = vec![line];
    all.extend(others);
    run(&format!("isCode({}, {})", field(line), fields(&all))) == "true"
}

#[test]
fn a_field_for_a_code_says_so() {
    for line in [
        "text autocomplete=one-time-code",
        "password autocomplete=one-time-code",
        "text name=otp",
        "text name=otp1",
        "text name=otpCode",
        "text id=totpPin",
        "tel name=idvPin label=Enter_code",
        "text name=mfa~code",
        "text name=2fa",
        "text id=app~totp",
        "number name=verification~code",
        "text name=verificationCode",
        "text name=security-code",
        "text name=code",
        "text label=6-digit_code",
        "text name=token",
        "text label=Code_de_vérification",
        "text name=twoFactorCode",
    ] {
        assert!(code(line, &[]), "{line}");
    }
    for line in [
        "text name=postcode",
        "text name=postal~code",
        "text name=zipCode",
        "text name=promo~code",
        "text name=coupon",
        "text name=country~code",
        "text name=cvc label=Security_code_on_the_card",
        "text name=recovery~code",
        "text name=backupCode",
        "text name=captcha~code",
        "text name=referralCode",
        "email name=email",
        "text name=username",
        "text name=q",
        "text name=notes label=Notes",
        "text autocomplete=cc-csc name=security~code",
        "text name=barcode",
        "text name=encoder",
    ] {
        assert!(!code(line, &[]), "{line}");
    }
    // Beside a password it may be anything: only what says it is a code.
    assert!(!code("text name=code", &["password name=pass"]));
    assert!(code(
        "text name=code autocomplete=one-time-code",
        &["password name=pass"]
    ));
}

/// The row of the field at `at`, as the places of its first and last box.
fn row(about: &str, at: usize, lines: &[String]) -> Option<(u64, u64)> {
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let about = serde_json::Value::from(about);
    let row: Option<Vec<u64>> =
        serde_json::from_str(&run(&format!("rowOf({}, {at}, {about})", fields(&lines))))
            .expect("a row");
    row.map(|row| (row[0], row[row.len() - 1]))
}

fn boxes(count: usize, of: &str) -> Vec<String> {
    (1..=count)
        .map(|at| of.replace('#', &at.to_string()))
        .collect()
}

#[test]
fn a_code_may_be_asked_in_a_row_of_boxes() {
    for of in [
        "text name=otp# maxlength=1",
        "text name=code# maxlength=1",
        "tel name=digit-# maxlength=1",
        "text name=d# maxlength=1 inputmode=numeric",
        "number id=input# maxlength=1",
        "password name=otp-# maxlength=1",
        "text label=Digit_#_of_6_of_the_verification_code maxlength=1",
        // Boxes that say nothing of their length, told by their size.
        "text name=otp-# width=44",
        "text autocomplete=one-time-code width=40",
    ] {
        for at in [0, 3, 5] {
            assert_eq!(row("", at, &boxes(6, of)), Some((0, 5)), "{of}");
        }
    }
    // Words around them say it, when they do not.
    assert_eq!(
        row(
            "Enter the verification code",
            0,
            &boxes(6, "text maxlength=1")
        ),
        Some((0, 5))
    );
    // The first takes the whole code, for one pasted there.
    let mut pasted = boxes(6, "text name=code-# maxlength=1 width=40");
    pasted[0] = "text name=code-1 maxlength=6 width=40".into();
    assert_eq!(row("", 0, &pasted), Some((0, 5)));
    // What stands beside them is no part of them.
    let mut beside = vec!["email name=email".to_string()];
    beside.extend(boxes(4, "tel name=otp# maxlength=1"));
    assert_eq!(row("", 2, &beside), Some((1, 4)));
}

#[test]
fn not_every_row_of_boxes_is_a_code() {
    for (about, count, of) in [
        // A card's number in four fields, and its other parts.
        ("Pay", 4, "tel name=card# maxlength=4 inputmode=numeric"),
        (
            "Card number",
            8,
            "tel name=n# maxlength=1 inputmode=numeric",
        ),
        ("", 3, "tel name=cvv# maxlength=1"),
        // A PIN to choose or to give, which no authenticator has.
        (
            "Enter your PIN",
            4,
            "password name=pin# maxlength=1 inputmode=numeric",
        ),
        (
            "Date of birth",
            8,
            "tel name=b# maxlength=1 inputmode=numeric",
        ),
        // A crossword.
        ("Today's puzzle", 5, "text name=cell# maxlength=1"),
        ("", 12, "tel name=x# maxlength=1 inputmode=numeric"),
        ("", 3, "tel name=otp# maxlength=1"),
    ] {
        assert_eq!(row(about, 0, &boxes(count, of)), None, "{about}: {of}");
    }
}

fn pattern(pattern: &str, min: i32, max: i32) -> String {
    let pattern = serde_json::Value::from(pattern);
    let rules = run(&format!("rulesOfPattern({pattern}, {min}, {max})"));
    serde_json::from_str(&rules).expect("rules")
}

#[test]
fn a_pattern_gives_the_rules_it_was_found_to_take() {
    // It takes the usual form: there is nothing to say.
    assert_eq!(pattern(r"(?=.*\d)(?=.*[a-z])(?=.*[A-Z]).{8,}", -1, -1), "");
    assert_eq!(pattern("", -1, -1), "");
    assert_eq!(pattern("(", -1, -1), "");
    assert_eq!(pattern("nothing like it", -1, -1), "");
    assert_eq!(
        pattern("[A-Za-z0-9]{8,16}", -1, -1),
        "minlength: 16; maxlength: 16; required: lower; required: upper; required: digit;"
    );
    assert_eq!(
        pattern(r"(?=.*[!@#$%])[A-Za-z\d!@#$%]{8,12}", -1, -1),
        "minlength: 12; maxlength: 12; required: lower; required: upper; required: digit; required: [!];"
    );
    assert_eq!(
        pattern(r"\d{4,6}", -1, -1),
        "minlength: 6; maxlength: 6; allowed: digit;"
    );
    assert!(pattern("[A-Za-z0-9]{8,}", 8, 10).starts_with("minlength: 10; maxlength: 10;"));
}
