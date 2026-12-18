# Pages are translated on the machine, with Firefox's engine and models

Chrome translates pages through Google's servers, a service CEF does not
have and that would send every page translated to Google. Helium and
Firefox translate on the machine. The browser does as Firefox does: with
**Bergamot**, Mozilla's translation engine (Marian, compiled to
WebAssembly), and the models Mozilla trains for Firefox, one pair of
languages each, downloaded the first time the user translates from a
language. Nothing of a page leaves the machine for it.

**Where it all comes from.** What Firefox is given, through Remote
Settings: anonymous, public listings, and files on Mozilla's CDN, the same
for every user.

- `https://firefox.settings.services.mozilla.com/v1/buckets/main/collections/translations-wasm/records`
  lists the engine, `bergamot-translator.wasm`, about 4.7 MB, MPL-2.0
  (release v0.6.0, listed as version 3.0, with its SHA-256).
- `…/collections/translations-models-v2/records` lists the models: per
  pair, the weights, a short list and the vocabulary, compressed with
  Zstandard, each with the SHA-256 of the file and of what it uncompresses
  to. French to English is 25 MB to download and 36 MB kept (version 3.0,
  "base-memory"); 115 pairs, every one to or from English. Two languages
  that are not English go through English, with two models.
- The files are at `https://firefox-settings-attachments.cdn.mozilla.net/`
  followed by each record's `location`.

The listings are read once a run, when the first pair is wanted, and only
then; the browser takes the newest released record of the major version its
script runs (3), for desktop systems, and refuses a file whose hash is not
the one listed, before and after uncompressing it.

**Licences.** The engine (`mozilla/bergamot-translator`, now in
`mozilla/translations`) and its script are MPL-2.0, and so are the models
(`mozilla/firefox-translations-models`, whose licence is MPL-2.0; their
training data are public corpora). MPL-2.0 is compatible with GPL-3.0
through its section 3.3: the files stay under the MPL, as files of their
own, and a larger work of them may be under the GPL. The script that loads
the engine, `bergamot-translator.js` from Firefox's tree
(`toolkit/components/translations/bergamot-translator/`), is small and
vendored unchanged in `vendor/bergamot/` with its licence; the engine and
the models are downloaded, never in the repository. NOTICE says so.

**How it runs.** Each window has a translator: a page of the browser's own
at `https://translations.navi.invalid/`, opened the first time it is needed
and never shown. The engine answers that origin for that page alone, from
the program (the page and its scripts) and from `<profile>/translations`
(the engine and the models): no server is reached, and no other page can
load those files (`engine::LocalFile`). The page runs Bergamot in its
own process, with the portable matrix code Firefox falls back to without
its built-in one (WebAssembly SIMD): about 450 words a second on a laptop
core. The page never takes the keyboard (`Engine::open_unseen_page`), and
Mozilla's attachments are asked for as `Mozilla/5.0`: their CDN refuses
Chromium's user agent. The page
to translate runs a script that cuts its text into units (a paragraph with
its links and emphasis, as markup whose elements are only numbered), hands
over those in view or near it, and puts back what they became into its own
elements, so links and listeners stay; text the page adds later is
translated as it comes. The window carries the units between the two pages
through the developer tools protocol, as reader view's scripts are run.

**Telling the language.** The `lang` of the page's root, which most pages
give and Chromium's own detector (CLD) would otherwise be asked for; CEF
does not expose CLD. A small detector in Rust checks it against a sample of
the text: the alphabet, and for those several languages share, the share
of each language's commonest little words. The page's word is taken unless
its text is plainly in another language; a page without `lang` is taken to
be in the language its text plainly is, or offers nothing.

## Considered options

- **Claude, through the chat or the API key**: works for every language and
  translates well, but sends the page's text to Anthropic, costs the user,
  and needs an account. Kept as what the user can already do in the chat on
  a page they choose to share; never the default, and never without the
  user asking.
- **Bergamot built natively** (C++ in the program): faster, with the native
  matrix code, but a large C++ build (Marian, intgemm, SentencePiece) for
  each system, for a feature WebAssembly runs well enough.
- **Firefox's language detector** (fastText, `lid.176.ftz`, CC BY-SA 3.0):
  better on short text, but 1.8 MB to download before anything can be
  offered, which is a download the user did not ask for. The small detector
  needs none.
- **The models' first collection** (`translations-models`, uncompressed):
  older Firefoxes read it and it still lists the same files, but it is
  frozen; v2 is what Firefox reads now, and downloads a third less.
- **Running the engine in the page translated**: its CSP may forbid
  WebAssembly or workers, and its scripts would share the engine's memory.

## Consequences

The first translation from a language waits for its download (25 MB from
French), shown in the address field's button; after that it works offline,
at once. Each window keeps its own translator, so two windows translating
hold the models twice. Quality and speed are Firefox's: good for European
languages, less for some others. The models are Mozilla's to change: a new
major version, or a change of the listings, needs a new script from
Firefox's tree. Deleting a language in the settings deletes its files, and
the engine with the last one.
