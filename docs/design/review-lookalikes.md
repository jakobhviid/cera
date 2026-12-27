# Review: the lookalike check (senders and links)

A review of how Cera tells a domain that passes itself off as one the person knows, as it stood on 2026-12-27
(`cera_core::senders::lookalike`, `cera_core::links::judge`), against prior work, with the design that replaced it.
The maintainer asked for it after an early beta said a message from a domain like `domain-name.com` came from
`name.com`: a false positive. The maintainer wants few false positives and few false negatives, built on what others
have learnt rather than invented.

The corpus the numbers come from is `shared/cera-core/src/lookalike_corpus.rs`: 123 cases, each a test of its own
(and three more, in its `deliberate` part, that pin what section 5 leaves on purpose),
against a known list shaped like a real person's (`paypal.com`, `danskebank.dk`, `proton.me`, `github.com`, and
short or common-word names on purpose: `name.com`, `x.com`, `go.dev`, `live.com`, `me.com`, `shop.dk`, `sdu.dk`).

## 1. Prior work

### Chromium's lookalike checks

`components/lookalikes/core/lookalike_url_util.cc` and `components/url_formatter/spoof_checks/` (BSD, The Chromium
Authors; read at `main` on 2026-12-27 from
[chromium.googlesource.com](https://chromium.googlesource.com/chromium/src/+/main/components/lookalikes/core/lookalike_url_util.cc)):

- **What is protected:** the sites the person uses (site engagement, `EngagementLevel::MEDIUM` and up) and a list
  of about 8,500 popular domains, of which the top 500 get the strictest checks. A site that is itself on either
  list is never checked.
- **Skeletons:** accents dropped, Chromium's own confusables (`ӏ`, `ı`, `ł`, `н`, `в`, `ь` and more), then ICU's
  UTS #39 skeleton; two names match if a skeleton is shared. Against an engaged site or the top 500, a full warning
  page ("Did you mean paypal.com?"); against the rest, a Safety Tip.
- **Edit distance:** at most one edit or one swap of neighbours, on skeletons, only where both names (without the
  suffix) have five characters or more (`kMinLengthForEditDistance = 5`). Against the top list it only records
  metrics ("Edit distance is too noisy"); against engaged sites, a Safety Tip. It drops as likely false positives:
  the same name under another suffix, names differing only in trailing digits (`site45`, `site35`), a difference only
  in the first character (`hank`, `tank`), and an inserted hyphen alone (`IsLikelyEditDistanceFalsePositive`).
- **Target embedding:** the host split on `.` and `-`, looking for a whole domain inside it (`google.com.evil.com`,
  `google-com.evil.com`, `googlecom-foo.com`), its name of five characters or more, and not a common English word
  (a list of 10,000). The embedded suffix need not match.
- **Combosquatting:** 50 hand-picked brands and engaged sites' names of five characters or more, with one of 13
  keywords (account, activate, admin, coin, crypto, login, logout, password, secure, security, signin, signout,
  wallet), hyphen or not, not overlapping the brand. Shown to a share of people only, as a Safety Tip.
- **The words:** never which test fired; "Did you mean $1?" and "Attackers sometimes mimic sites by making small,
  hard-to-see changes to the URL."

### Unicode UTS #39 and how browsers show a domain

[UTS #39](https://www.unicode.org/reports/tr39/): a skeleton is NFD, the confusables.txt prototype for each
character, NFD again; two strings are confusable when their skeletons match. Its ASCII mappings are only `1`, `I`
and `|` to `l`, `0` to `O`, and `m` to `rn`. Restriction levels: "highly restrictive" allows one script, or Latin
with Han and Kana, Han and Bopomofo, or Han and Hangul. Chromium ([idn.md](https://chromium.googlesource.com/chromium/src/+/main/docs/idn.md))
and Firefox (`nsIDNService.cpp`, `network.IDN.restriction_profile` "high" since Firefox 58) show a label as `xn--`
when it fails that level, and when it is a whole-script confusable: all its Cyrillic letters pass for Latin ones and
the suffix is not Cyrillic nor `bg by kz ru su ua uz`.

### dnstwist

[dnstwist](https://github.com/elceef/dnstwist)'s fuzzers on the name: addition, bitsquatting, cyrillic, homoglyph
(`0`/`o`, `1`/`l`, `rn`/`m`, `vv`/`w`, `cl`/`d`), hyphenation, insertion, omission, plural, repetition, replacement,
subdomain (a dot put in), transposition, vowel swap, dictionary (a word added, with or without a hyphen, before or
after), TLD swap, and "various" (`domaincom.com`, `domain-tld.com`).

### Combosquatting

Kintis et al., "Hiding in Plain Sight: A Longitudinal Study of Combosquatting Abuse", CCS 2017
([arXiv 1708.08519](https://arxiv.org/abs/1708.08519)): a brand's name with something added, hyphen or not. They
left out brands that are common words or short (apple as in applejuice, bing in plumbing, citi in citizen), 246 of
the top 500 remaining. They report no false-positive rate for a detector; of combosquatting pages they labelled, only
13% were malicious, so a brand's name alone in a domain is a weak signal. The words most often added, by category
(their Table 10), include bank, online, investment, service, account, card and update for financial brands, and
login and account for social networks.

### Studies of short names

Moore and Edelman (FC 2010) left out targets of four characters or less, "because even one-letter variations may
reflect intentional requests for other short domains"; one edit from five to fifteen was overwhelmingly a typo.
Szurdi et al. (USENIX Security 2014) also kept to five characters and more, and found length-based methods had a very
large false-positive rate for less popular names. Agten et al. (NDSS 2015) found most one-edit neighbours of short
popular names already registered: someone's real domain.

### Mail clients

- **Thunderbird** (`mail/modules/PhishingDetector.sys.mjs`): only a link whose text is a whole `http(s)` address
  with another base domain than the link's, and IP or encoded-IP hosts. No lookalike check.
- **Gmail:** no documented warning that a sender looks like a contact; Workspace has admin settings against domains
  like the organisation's own, off by default for existing customers as they "may cause false positives".
- **Apple Mail:** none documented.
- **Microsoft Defender for Office 365:** impersonation of the organisation's own domains and up to 50 chosen ones,
  not applied where the two have written to each other before; safety tips such as "This sender might be
  impersonating a domain that's associated with your organization."
- **Proton's web client** (`../proton-ref/WebClients`, at `321ec530`): no lookalike check of its own. Links ask
  before opening by the person's setting, or when Proton's server flagged the message as phishing ("This link leads
  to a website that might be trying to steal your information"), and show the address as `xn--` (`punycodeUrl`).

What they agree on: a name under five characters is never held to one edit or to words added; a word added counts
only if it is one of a short list of phishing words; what is protected is what the person really uses, and the
person's own correspondents are not suspects.

## 2. Where Cera differed, and the measure

The check before (`lookalike` as of `138fbf5`): a skeleton of Cera's own (with `i` read as `l`, which UTS #39 does
not do), one edit for known names of five letters or more, **any hyphen-separated part equal to a known name of four
letters or more**, and **any label in front of the organisation equal to a known name of four letters or more**. On
links, Latin mixed with Cyrillic or Greek only, and any text that parsed as a host taken for a site.

| Corpus part | Cases | Wrong before | Wrong after |
|---|---|---|---|
| Senders that must not warn | 39 | 8 false positives | 0 |
| Senders that must warn | 60 | 6 false negatives | 0 |
| Links (10 must warn, 14 must not) | 24 | 7 false positives, 3 false negatives | 0 |
| **All** | **123** | **24** | **0** |

### False positives before

| Case | Taken for | Cause |
|---|---|---|
| `domain-name.com` (the report) | name.com | a hyphen part equal to a known name of four letters: a common word |
| `my-name.com` | name.com | the same |
| `name-login.com` | name.com | the same; a four-letter name, below the five every source holds to (see 5) |
| `paypal-community.com` (PayPal's own) | paypal.com | any word added counted, not only phishing words |
| `github.mycompany.com` (GitHub Enterprise) | github.com | any label in front equal to a known name |
| `live.staticflickr.com` | live.com | the same, with a four-letter common word |
| `mail.com` | gmail.com | one edit from `gmail`; `mail.com` is a real provider of its own |
| `ymail.com` (Yahoo's) | gmail.com | one edit; a real provider |
| link to `files.example.net`, text `invoice.pdf` | (text) | a text parsing as a host on no known suffix taken for a site |
| link to github.com, text `README.md` | (text) | `.md` is Moldova's suffix: a file's name taken for a site |
| link to github.com, text `build.sh` | (text) | the same, `.sh` |
| links to `domain-name.com`, `github.mycompany.com`, `live.staticflickr.com`, `www.mail.com` | as above | the sender rules, used for links too |

### False negatives before

| Case | Cause |
|---|---|
| `paypal.com.evil.example` (sender and link) | a domain on a suffix not on the public list has no organisation, so nothing was checked |
| `paypal-com.evil.net` | the known domain written with a hyphen for its dot was not looked for |
| `paypalcom.net` | nor run together |
| `paypalsecure.com` | words added counted only with a hyphen |
| `pay.pal.com` | a dot put into the name (dnstwist's subdomain) was not read across labels |
| `x.com.evil.net` | the in-front rule skipped names under four letters, though the whole domain is written out |
| link to `gօogle.com` (Armenian օ) | only Cyrillic and Greek counted as another alphabet |
| link to `ѕсоре.com` (all Cyrillic) | a label wholly in Cyrillic lookalikes mixes nothing, and matched no known name |

A gap at the app's edge, outside the corpus: a sender whose domain had no DMARC record got initials before the
lookalike was looked at, so `paypa1.com` with no DMARC record, as fresh lookalike domains often are, was told only
for its links, never beside the sender. It is now told from what Cera keeps, with no request
(`an_unchecked_lookalike_is_told_with_nothing_asked`).

## 3. The design

### What a rule may hold a domain against

Only the person's known domains: their contacts' organisations, domains they wrote to or had mail from outside Spam
(asked of Proton at most daily, as before), and those Proton showed a verified logo for. Never a list of popular
sites: that is Chromium's engaged sites, Defender's chosen domains, and keeps the check from fetching anything. A
known domain, or one under it, is never a lookalike, whatever the order of the list; nor is a shared mail provider
(they are real providers of their own, `mail.com`, `ymail.com`), nor the same name under another suffix (`paypal.de`,
DESIGN.md's decision: no picture, being unknown, but no warning).

### The four tests, in order of certainty

1. **Letters:** the name reads the same as a known one, by a skeleton made for domains: accents dropped (Chromium's
   first step, by `unicode-normalization`), the confusables from UTS #39 and Chromium's additions that pass for a
   Latin letter (Cyrillic, Greek, Armenian, Latin's odd letters), `1`, `0`, `3` and `5` for `l`, `o`, `e` and `s`,
   and `rn` and `vv` for `m` and `w`. Any length: a skeleton match is specific. `i` is no longer read as `l` (not in
   UTS #39), so `mall` is not `mail`.
2. **Embedded:** the known domain written whole in front of the organisation's own (`paypal.com.evil.net`,
   `x.com.evil.net`), at any length since the whole domain must appear, label by label; with a hyphen for the dot
   or run together (`paypal-com.evil.net`, `paypal.com-login.net`, `paypalcom.net`) only for names of five letters
   or more (Chromium's embedding floor; `go-dev` and `x-com` occur in real names). A domain on a suffix not on the
   public list is read at its last two labels, so `.example` and new suffixes are not a way round.
3. **One character:** both names of five letters or more, one edit or one swap apart on their skeletons, or the
   known name with a hyphen or a dot put in at any length (`pay-pal.com`, `pay.pal.com`). This covers dnstwist's
   addition, bitsquatting, insertion, omission, plural, repetition, replacement, transposition and vowel swap.
   Not when only trailing digits differ (Chromium).
4. **Word added:** a known name of five letters or more with a word from a short list that asks for a password or
   money, with or without a hyphen, before or after, not overlapping the name (Chromium's 13 keywords, with
   update from Kintis et al.'s most common, and support, verify, verification, billing, confirm, recover, recovery,
   refund, unlock, auth, logon and signon, the account and payment words phishing pages ask with; Cera's choice); or the known name as a label in front of a
   domain with such a word (`paypal.secure-login.net`). Product and place words (online, mail, shop, cloud,
   community, service, card, bank) are left out: they make companies' real domains (`microsoftonline.com`,
   `paypal-community.com`, `amazonaws.com`).

Shared with links, and only there, the address tests browsers use before showing a domain in its own letters:
UTS #39's "highly restrictive" level per label (Latin mixed with Cyrillic, Greek, Armenian, Cherokee or another
script asks; Latin with Chinese, Japanese or Korean writing does not), and the whole-script lookalike (a label all in
Cyrillic letters that pass for Latin ones, under a suffix that is not Cyrillic). Scripts are told by Unicode blocks,
enough to say whether two letters share a script. And a link's text names a site only when it is a whole site name
or address on a suffix of the public list, and not a file's name on a suffix that is also an extension (`md`, `mov`,
`py`, `rs`, `sh`, `zip`) unless written as an address.

### How a warning says why

Unlike Chromium, the warning says which test fired, in one plain sentence after DESIGN.md's "This looks like
paypal.com, but is not.": "Some of its letters only look the same.", "Its name differs by a single character.", "It
adds “login” to the name.", "Its address is at evil.net, with paypal.com written in front." A link's question says
the same after "The link goes to …, which looks like … but is not." Saying why lets a person check it in the address
they see, and makes a false warning easier to tell, and to report.

### Requests and the Flatpak

The check fetches nothing: a pure function of the domain and the known list. For a suspect message (its links), the
store is asked first and Proton is asked whether the person knows the domain only when the store finds a lookalike,
which makes fewer requests than before. No Flatpak impact: no new crate (`unicode-normalization` was already in the
lock), nothing outside the sandbox.

## 4. Where Cera differs from Chromium on purpose

- **The first character and a lone hyphen count.** Chromium drops one-edit matches differing in the first character
  (`qaypal`, `ppaypal`) or by an inserted hyphen (`pay-pal`) because it holds edit distance against 8,500 popular
  sites, where such neighbours are mostly real. Cera's list is the person's own, far shorter and of names they use, and
  the five-letter floor stays; so these remain warnings (dnstwist's bitsquatting, repetition and hyphenation).
- **No common-word list.** Chromium exempts 10,000 English words from embedding; Cera has no such list, and a
  Danish person's common words would be others. The five-letter floor for hyphenated embedding, and the whole
  domain needed at any length, do that work.
- **The brand in front of a keyword domain** (`paypal.secure-login.net`) warns; Chromium looks for combosquatting in
  the organisation's name only.
- **Every warning is shown.** Chromium shows edit distance against popular sites to nobody and combosquatting to a
  share of people. Cera's targets are the person's own, so each test is shown, and each says why.

## 5. What is left, deliberately

- **`name-login.com` is not taken for `name.com`.** A known name under five letters gets only the letters and
  whole-domain tests. Every source holds words added and one edit to five letters and more; a four-letter name is
  too often a word. A real four-letter brand (`ebay`, `ikea`) with a phishing word is missed; the person still has
  Proton's own phishing verdict, the lock and the address.
- **The same name under another suffix** (`paypal.de`, `danskebank.com`) does not warn, as DESIGN.md decided. It gets
  no picture, being unknown. Chromium does the same.
- **Real one-edit neighbours of known names** (`norden.org` for one who knows `nordea.dk`) warn. Chromium accepts
  the same for engaged sites; the reason said ("differs by a single character") lets the person see it.
- **A brand inside a longer word with a phishing word** (`pineapple-login.com` for `apple.com`) warns, as in
  Chromium's substring match.
- **A link's text naming a site that redirects** (a newsletter's `www.shop.dk` going through its sender's tracker)
  still asks: that is exactly what a phishing link looks like, and Thunderbird asks too.
- **Confusables are a table of the letters that pass for Latin ones, not UTS #39's whole confusables.txt.** The full
  table would need a new crate (`unicode-security`, as rustc uses); left for the maintainer.

## 6. Decisions for the maintainer

1. Whether to keep the first-character and hyphen matches Chromium drops (section 4). Kept, for the smaller list.
2. Whether a four-letter known name may take words added when the person wrote to it (a stronger tie than a
   newsletter). Not done: no source does it.
3. Whether to take `unicode-security` for UTS #39's full confusables and script data in place of Cera's table and
   blocks.
4. Credits: the rules' constants and lists follow Chromium's (BSD, The Chromium Authors), credited in the code's
   comments; no code was copied. Whether that needs a line in CREDITS.md, once it exists.
