// What the fields of a form are to a login: its name, its password, the
// password it is to have and that one again, or a one-time code.
//
// Nothing here touches the document: `logins.js` describes the fields it
// sees, and these tell from the descriptions. So the tests run it as it is,
// on the shapes real forms have (`login_fields.rs`).
//
// A field is `{ type, autocomplete, name, id, label, maxlength, width,
// value, masked, inputmode }`: `label` is all that names it to the user
// (its label, `aria-label` and placeholder); `maxlength` is -1 when it has
// none; `masked` says it was a password's before the page showed what is in
// it. `about` is what the form says around its fields: its heading, its
// buttons, its address.
//
// Where the browsers and managers differ:
// - What a site declares (`autocomplete`) is believed first, by all.
// - Of two passwords that say nothing, Chrome takes the second for the new
//   one, to fill the first rather than miss it. Here, a name asked above
//   them makes it a form to sign up: one to change a password has the user
//   signed in, and does not ask who they are.
// - Bitwarden finds codes by words alone, Chrome by words and by rows of
//   short fields. Both are done here.
() => {
  'use strict';

  // The words of a name or a label: `otpCode1`, `otp-code-1` and
  // `OTP code 1` all give `otp code 1`.
  const words = (...texts) =>
    texts
      .filter(Boolean)
      .join(' ')
      .replace(/(\p{Ll})(\p{Lu})/gu, '$1 $2')
      .replace(/(\p{L})(\d)/gu, '$1 $2')
      .replace(/[^\p{L}\p{N}]+/gu, ' ')
      .trim()
      .toLowerCase();

  // Whole words, or beginnings of words, in any script.
  const word = (list) => new RegExp(`(?:^| )(?:${list})(?= |$)`, 'u');

  const NAMED = /user|login|e ?mail|account|identifi|phone|benutzer|konto|usuario|utente|identifiant|courriel|member|customer/;
  const CODE = new RegExp(
    [
      word('otp|otc|totp|mfa|2 ?fa|two ?fa|token|code|codes|otpcode|passcode|onetimecode|authcode|smscode|pincode|verifycode').source,
      'one ?time|2 ?fa|mfa ?code|totp|otp ?(code|pin|input|digit|field|box)|two ?(factor|step)|second ?factor|2 ?step',
      'verif(y|ication|ikation|icación)? ?(code|pin|number|token)|(security|auth\\w*|confirmation|access|login|sms|email|mail|digit) ?code',
      'einmal(code|passwort)|bestätigungscode|code de (vérification|sécurité|confirmation)|código',
    ].join('|'),
    'u',
  );
  // What reads as a code and is not one: part of a card, of an address, of
  // an offer, or the codes kept to get back in, which are typed whole.
  const NOT_CODE = /card|cvc|cvv|csc|iban|postal|post ?code|zip|promo|coupon|voucher|discount|gift|country|area|region|dial|captcha|invit|referr|recovery|backup|language|currency|sort ?code|tax|birth|qr ?code|source|error ?code|product|licen[cs]e|serial/;
  const NOT_CODE_NAME = /^(e ?mail|phone|user ?name|tel)( |$)/;
  // The parts of a date or of a number of one's own, in boxes.
  const NOT_BOXES = /birth|date|\bday\b|\bmonth\b|\byear\b|phone|social|\bssn\b|account ?number|passport/;
  const PIN = /(?:^| )(pin|geheimzahl)(?= |$)/;

  const NOT_PASSWORD = /card|cvc|cvv|csc|security ?code|\bssn\b|social ?security|captcha|answer|hint|\biban\b|account ?number/;
  const FRESH = /\bnew|create|choose|sign ?up|regist|desired|\bset ?(a|your)? ?pass|nouveau|neue|nuev[ao]|nuova|novo|nova|新/;
  const CONFIRM = /confirm|again|repeat|retype|re ?enter|re ?type|verif|\bconf\b|pass(word|wd)? ?(2|two|bis)\b|second|wiederhol|bestätig|répét|repite|repet|ripeti|確認/;
  const CURRENT = /current|\bold|existing|present|actuel|ancien|aktuell|\balt|actual|antigua|vecchia|attuale|現在/;
  const SIGN_UP = /sign ?up|regist|create ?(an? ?|your ?|my ?)?(new ?)?account|join|get started|enrol|inscri|s ?inscrire|registrier|konto erstellen|crear|criar|iscriv|新規/;
  const SIGN_IN = /sign ?in|log ?in|log ?on|signin|connexion|se connecter|anmeld|einlogg|iniciar|acced|entrar|ログイン/;
  const CHANGE = /(change|update|reset|modif\w*|edit)( your| my| the)? ?pass|pass(word|wd)? ?(change|reset|update)|mot de passe|kennwort ändern|passwort ändern/;
  const NOT_FIRST_STEP = /newsletter|subscri|search|unsub|mailing|contact|comment|coupon|quote|checkout|guest/;

  const says = (field, value) => field.autocomplete.split(/\s+/).includes(value);
  const named = (field) => words(field.name, field.id);
  const called = (field) => words(field.name, field.id, field.label);

  const TYPES_OF_TEXT = ['text', 'email', 'tel', '', 'url'];
  const isText = (field) => TYPES_OF_TEXT.includes(field.type) && !field.masked;

  // A field of one character. Some take more in the first, for a code
  // pasted there, and some say nothing of it: those are told by their size.
  const NARROW = 72;
  const isBox = (field) => {
    if (!['text', 'tel', 'number', 'password', ''].includes(field.type)) return false;
    if (field.maxlength === 1) return true;
    const narrow = field.width > 0 && field.width <= NARROW && field.maxlength !== 0;
    return narrow
      && (field.maxlength === -1 || (field.maxlength >= 4 && field.maxlength <= 8))
      && (says(field, 'one-time-code') || CODE.test(called(field)) || /digit|\d$/.test(named(field)));
  };

  // The row of boxes the field at `at` is in, as places in `fields`, when
  // it is one for a code: 4 to 8 boxes in a row that say so, or that
  // take digits and say nothing else. Years and card numbers are asked in
  // fields of more than one character; a PIN to choose is masked and says
  // it is one.
  const rowOf = (fields, at, about) => {
    if (!isBox(fields[at])) return null;
    let first = at;
    let last = at;
    while (first > 0 && isBox(fields[first - 1])) first -= 1;
    while (last + 1 < fields.length && isBox(fields[last + 1])) last += 1;
    const row = [];
    for (let i = first; i <= last; i += 1) row.push(i);
    if (row.length < 4 || row.length > 8) return null;
    const boxes = row.map((i) => fields[i]);
    if (boxes.some((box) => says(box, 'one-time-code'))) return row;
    const all = words(...boxes.map(called));
    if (NOT_CODE.test(all) || NOT_BOXES.test(all)) return null;
    const around = words(about);
    if (CODE.test(all)) return row;
    if (PIN.test(`${all} ${around}`) && !CODE.test(around)) return null;
    if (CODE.test(around)) return NOT_CODE.test(around) && !/verif|one ?time|digit/.test(around) ? null : row;
    const digits = boxes.every(
      (box) => box.inputmode === 'numeric' || box.type === 'tel' || box.type === 'number',
    );
    return digits && !NOT_CODE.test(around) && !NOT_BOXES.test(around) ? row : null;
  };

  const isPassword = (field) => {
    if (says(field, 'one-time-code') || field.maxlength === 1) return false;
    if (says(field, 'current-password') || says(field, 'new-password')) return true;
    if (field.type !== 'password' && !field.masked) return false;
    if (NOT_PASSWORD.test(called(field)) || field.autocomplete.includes('cc-')) return false;
    // A code asked under bullets.
    return !(CODE.test(named(field)) && !/pass(word|wd)|pwd/.test(named(field)));
  };

  // A field that asks for a whole code.
  const isCode = (field, fields) => {
    if (!['text', 'tel', 'number', '', 'password'].includes(field.type)) return false;
    if (says(field, 'one-time-code')) return true;
    if (field.type === 'password' && isPassword(field)) return false;
    if (field.autocomplete && !['off', 'on', 'nope', 'false'].includes(field.autocomplete)) return false;
    const name = named(field);
    const call = called(field);
    if (NOT_CODE.test(call) || (NOT_CODE_NAME.test(name) && !CODE.test(name))) return false;
    return CODE.test(call) && !fields.some(isPassword);
  };

  const usernameBefore = (fields, end) => {
    const candidates = [];
    for (let i = 0; i < end; i += 1) {
      const field = fields[i];
      if (isText(field) && !isPassword(field) && !isCode(field, []) && !/captcha|search/.test(called(field))) {
        candidates.push(i);
      }
    }
    // What the site calls the username, wherever it is; else the field of
    // text nearest above the password, as every manager has it.
    const said = candidates.filter((i) => says(fields[i], 'username'));
    return said.length > 0 ? said[said.length - 1] : (candidates[candidates.length - 1] ?? -1);
  };

  // What each field is, as places in `fields`, -1 for none. `kind` is what
  // the form does: `signin`, `signup`, `change`, `name` (the first of two
  // steps), or '' for none of them.
  const classify = (fields, about) => {
    const found = { username: -1, current: -1, fresh: -1, confirm: -1, kind: '' };
    const around = words(about);
    const passwords = fields.map((_, i) => i).filter((i) => isPassword(fields[i]));

    if (passwords.length === 0) {
      const at = fields.findIndex((field) => {
        if (!isText(field) || isCode(field, fields)) return false;
        if (says(field, 'username')) return true;
        if (NOT_FIRST_STEP.test(`${around} ${called(field)}`)) return false;
        return NAMED.test(called(field)) && SIGN_IN.test(around) && !SIGN_UP.test(called(field));
      });
      // One question, and maybe a box to tick: a form with more to fill is
      // one of another kind.
      if (at < 0 || (fields.filter(isText).length > 2 && !says(fields[at], 'username'))) return found;
      return { ...found, username: at, kind: 'name' };
    }

    found.username = usernameBefore(fields, passwords[0]);
    const isConfirm = (i) => CONFIRM.test(called(fields[i])) && !says(fields[i], 'current-password');
    const isFresh = (i) => says(fields[i], 'new-password') || (!says(fields[i], 'current-password') && FRESH.test(called(fields[i])));
    const isCurrent = (i) => says(fields[i], 'current-password') || (!says(fields[i], 'new-password') && CURRENT.test(called(fields[i])));

    const current = passwords.find((i) => isCurrent(i) && !isConfirm(i));
    const fresh = passwords.find((i) => i !== current && isFresh(i) && !isConfirm(i));
    const [one, two, three] = passwords;
    if (passwords.length === 1) {
      const signsUp = SIGN_UP.test(around) && !SIGN_IN.test(around);
      if (fresh !== undefined || (current === undefined && signsUp)) found.fresh = one;
      else found.current = one;
    } else if (fresh !== undefined) {
      found.fresh = fresh;
      const after = passwords.filter((i) => i > fresh);
      found.confirm = after.find(isConfirm) ?? after.find((i) => isFresh(i) && i !== current) ?? -1;
      const rest = passwords.find((i) => i !== fresh && i !== found.confirm);
      if (current !== undefined) found.current = current;
      else if (rest !== undefined && rest < fresh) found.current = rest;
      // Nothing is left to be the current one: it is the same again.
      else if (rest !== undefined && found.confirm < 0) found.confirm = rest;
    } else if (passwords.length === 2) {
      const twice = fields[one].value && fields[one].value === fields[two].value;
      if (current === undefined && (isConfirm(two) || twice || (found.username >= 0 && !CHANGE.test(around)))) {
        found.fresh = one;
        found.confirm = two;
      } else {
        found.current = one;
        found.fresh = two;
      }
    } else {
      [found.current, found.fresh, found.confirm] = [one, two, three];
    }
    if (found.fresh < 0) found.kind = 'signin';
    else found.kind = found.current < 0 ? 'signup' : 'change';
    return found;
  };

  // A `pattern` is a program and not a list of rules: it is tried on
  // passwords of the forms the generator has, and the first it takes gives
  // the rules, in Apple's format. '' when it takes none, or says nothing.
  const rulesOfPattern = (pattern, min, max) => {
    if (!pattern || pattern.length > 1024) return '';
    let expression;
    try {
      expression = new RegExp(`^(?:${pattern})$`, 'v');
    } catch (_) {
      try {
        expression = new RegExp(`^(?:${pattern})$`, 'u');
      } catch (_) {
        return '';
      }
    }
    if (expression.test('xifbeg-4unrid-Kovwaq') && expression.test('Tabwik-rovfuz-hozce7')) return '';
    const sets = [
      ['aB3', 'required: lower; required: upper; required: digit;'],
      ...['-', '!', '@', '#', '$', '%', '*', '_', '.'].map((sign) => [
        `aB3${sign}`,
        `required: lower; required: upper; required: digit; required: [${sign}];`,
      ]),
      ['a3', 'required: lower; required: digit;'],
      ['3', 'allowed: digit;'],
    ];
    for (const length of [20, 18, 16, 15, 14, 12, 10, 8, 6, 4]) {
      if ((min > 0 && length < min) || (max > 0 && length > max)) continue;
      for (const [signs, rules] of sets) {
        // The kinds in one order, then in the other: it is no accident of
        // where they stand.
        const tried = [signs, [...signs].reverse().join('')].map((kinds) => {
          let made = '';
          for (let i = 0; made.length < length; i += 1) {
            const kind = kinds[i % kinds.length];
            if (kind === 'a') made += 'bdfhkmpr'[i % 8];
            else if (kind === 'B') made += 'CGJNQTVX'[i % 8];
            else if (kind === '3') made += '24756983'[i % 8];
            else made += kind;
          }
          return made;
        });
        if (tried.every((password) => expression.test(password))) {
          return `minlength: ${length}; maxlength: ${length}; ${rules}`;
        }
      }
    }
    return '';
  };

  return { classify, rowOf, isCode, isPassword, rulesOfPattern };
}
