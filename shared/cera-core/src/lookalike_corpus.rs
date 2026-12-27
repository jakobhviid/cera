//! The lookalike check's corpus (docs/design/review-lookalikes.md): real, unrelated domains that share words or
//! letters with ones the person knows and must not warn, and permutations of known names (dnstwist's classes,
//! homoglyphs, target embedding, combosquatting) that must. Each case is a test of its own, named for what it shows.
//! A case is never changed to pass: a deliberate gap is a case that says so in its name and in the review.

use crate::links::{Warning, judge};
use crate::senders::lookalike;

/// What the person knows, as the store gives it: their contacts' organisations, domains they wrote to or had mail
/// from, and those with Proton's verified logo. Short and common-word names on purpose (`name.com`, `x.com`,
/// `go.dev`, `live.com`, `shop.dk`), as a real person's list has them.
const KNOWN: &[&str] = &[
    "paypal.com",
    "danskebank.dk",
    "proton.me",
    "github.com",
    "name.com",
    "gmail.com",
    "live.com",
    "me.com",
    "x.com",
    "go.dev",
    "apple.com",
    "shop.dk",
    "amazon.co.uk",
    "sdu.dk",
    "nordea.dk",
    "microsoft.com",
];

/// The known domain a sender's domain passes for, if any. A domain written in Unicode is given in its `xn--` form,
/// as a message's address is read.
fn sender(domain: &str) -> Option<String> {
    let ascii = if domain.is_ascii() { domain.to_owned() } else { idna::domain_to_ascii(domain).expect("a domain") };
    lookalike(&ascii, KNOWN.iter().copied()).map(|found| found.like)
}

/// The kind of warning a link gets, if any, and the known domain a lookalike passes for.
fn link(href: &str, text: &str) -> Option<String> {
    let href = match url::Url::parse(href) {
        Ok(url) => url.to_string(),
        Err(_) => href.to_owned(),
    };
    judge(&href, Some(text), KNOWN.iter().copied()).map(|warning| match warning {
        Warning::TextNamesOther { .. } => "text".to_owned(),
        Warning::Lookalike { like, .. } => format!("lookalike {like}"),
        Warning::Deceptive { .. } => "deceptive".to_owned(),
        Warning::OtherApp { .. } => "app".to_owned(),
        Warning::SuspectMessage => "suspect".to_owned(),
        Warning::Asked => "asked".to_owned(),
    })
}

macro_rules! senders {
    ($($name:ident: $domain:expr => $like:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(sender($domain).as_deref(), $like, "{}", $domain);
            }
        )*
    };
}

macro_rules! links {
    ($($name:ident: $href:expr, $text:expr => $warning:expr;)*) => {
        $(
            #[test]
            fn $name() {
                assert_eq!(link($href, $text).as_deref(), $warning, "{} shown as {:?}", $href, $text);
            }
        )*
    };
}

/// Senders that must not warn: real domains of their own.
mod sender_negatives {
    use super::*;

    senders! {
        domain_name_com_is_not_name_com: "domain-name.com" => None;
        namecheap_com_is_not_name_com: "namecheap.com" => None;
        my_name_com_is_not_name_com: "my-name.com" => None;
        a_short_name_with_a_keyword_is_left: "name-login.com" => None;
        mail_com_is_not_gmail_com: "mail.com" => None;
        ymail_com_is_not_gmail_com: "ymail.com" => None;
        xbox_com_is_not_x_com: "xbox.com" => None;
        spacex_com_is_not_x_com: "spacex.com" => None;
        x_cart_com_is_not_x_com: "x-cart.com" => None;
        godaddy_com_is_not_go_dev: "godaddy.com" => None;
        golang_org_is_not_go_dev: "golang.org" => None;
        go_team_dev_is_not_go_dev: "go-team.dev" => None;
        paypal_de_is_the_same_name_elsewhere: "paypal.de" => None;
        paypal_co_uk_is_the_same_name_elsewhere: "paypal.co.uk" => None;
        amazon_de_is_the_same_name_elsewhere: "amazon.de" => None;
        danskebank_com_is_the_same_name_elsewhere: "danskebank.com" => None;
        apple_news_is_the_same_name_elsewhere: "apple.news" => None;
        sdu_edu_is_the_same_name_elsewhere: "sdu.edu" => None;
        a_subdomain_of_paypal_is_paypal: "mail.paypal.com" => None;
        a_subdomain_of_danskebank_is_danskebank: "www.danskebank.dk" => None;
        a_subdomain_of_amazon_co_uk_is_amazon: "news.amazon.co.uk" => None;
        uppercase_paypal_is_paypal: "PAYPAL.COM" => None;
        live_as_a_subdomain_elsewhere_is_not_live_com: "live.staticflickr.com" => None;
        github_enterprise_on_a_company_domain: "github.mycompany.com" => None;
        githubusercontent_com_is_not_github_com: "githubusercontent.com" => None;
        a_github_pages_site_is_its_own: "someone.github.io" => None;
        amazonaws_com_is_not_amazon: "amazonaws.com" => None;
        protonvpn_com_is_not_proton_me: "protonvpn.com" => None;
        protonmail_ch_is_not_proton_me: "protonmail.ch" => None;
        applebees_com_is_not_apple_com: "applebees.com" => None;
        pineapple_com_is_not_apple_com: "pineapple.com" => None;
        shopify_com_is_not_shop_dk: "shopify.com" => None;
        webshop_dk_is_not_shop_dk: "webshop.dk" => None;
        microsoftonline_com_is_not_microsoft_com: "microsoftonline.com" => None;
        paypal_community_com_is_not_paypal_com: "paypal-community.com" => None;
        dtu_dk_is_not_sdu_dk: "dtu.dk" => None;
        nordnet_dk_is_not_nordea_dk: "nordnet.dk" => None;
        danske_invest_dk_is_not_danskebank_dk: "danske-invest.dk" => None;
        an_unrelated_domain: "example.org" => None;
    }
}

/// Senders that must warn, by the class of change (dnstwist's fuzzers, combosquatting, target embedding).
mod sender_positives {
    use super::*;

    const PAYPAL: Option<&str> = Some("paypal.com");
    const DANSKEBANK: Option<&str> = Some("danskebank.dk");
    const PROTON: Option<&str> = Some("proton.me");
    const GITHUB: Option<&str> = Some("github.com");
    const APPLE: Option<&str> = Some("apple.com");
    const MICROSOFT: Option<&str> = Some("microsoft.com");
    const GMAIL: Option<&str> = Some("gmail.com");

    senders! {
        paypal_addition: "paypala.com" => PAYPAL;
        paypal_bitsquatting: "paypql.com" => PAYPAL;
        paypal_bitsquatting_first_letter: "qaypal.com" => PAYPAL;
        paypal_homoglyph_digit: "paypa1.com" => PAYPAL;
        paypal_homoglyph_cyrillic: "p\u{430}ypal.com" => PAYPAL;
        paypal_homoglyph_greek: "p\u{3b1}ypal.com" => PAYPAL;
        paypal_homoglyph_accent: "paypál.com" => PAYPAL;
        paypal_hyphenation: "pay-pal.com" => PAYPAL;
        paypal_insertion: "paytpal.com" => PAYPAL;
        paypal_omission: "pypal.com" => PAYPAL;
        paypal_repetition: "paypall.com" => PAYPAL;
        paypal_repetition_first_letter: "ppaypal.com" => PAYPAL;
        paypal_replacement: "paypak.com" => PAYPAL;
        paypal_subdomain: "pay.pal.com" => PAYPAL;
        paypal_transposition: "papyal.com" => PAYPAL;
        paypal_vowel_swap: "paypel.com" => PAYPAL;
        paypal_plural: "paypals.com" => PAYPAL;
        paypal_uppercase_homoglyph: "PAYPA1.COM" => PAYPAL;
        paypal_homoglyph_on_another_suffix: "paypa1.de" => PAYPAL;
        paypal_words_added: "paypal-support.com" => PAYPAL;
        paypal_keyword_after: "paypal-login.com" => PAYPAL;
        paypal_keyword_joined: "paypalsecure.com" => PAYPAL;
        paypal_keyword_before: "secure-paypal.com" => PAYPAL;
        paypal_two_keywords: "paypal-account-verify.com" => PAYPAL;
        paypal_homoglyph_and_keyword: "paypa1-login.com" => PAYPAL;
        paypal_in_front_of_a_keyword_domain: "paypal.secure-login.net" => PAYPAL;
        paypal_embedded_on_an_unlisted_suffix: "paypal.com.evil.example" => PAYPAL;
        paypal_embedded: "paypal.com.evil.net" => PAYPAL;
        paypal_embedded_with_a_hyphen: "paypal-com.evil.net" => PAYPAL;
        paypal_embedded_before_a_hyphen: "paypal.com-login.net" => PAYPAL;
        paypal_embedded_joined: "paypalcom.net" => PAYPAL;
        danskebank_replacement: "danskebamk.dk" => DANSKEBANK;
        danskebank_transposition: "dansekbank.dk" => DANSKEBANK;
        danskebank_omission: "danskbank.dk" => DANSKEBANK;
        danskebank_hyphenation: "danske-bank.dk" => DANSKEBANK;
        danskebank_keyword: "danskebank-login.com" => DANSKEBANK;
        danskebank_embedded: "danskebank.dk.secure-login.net" => DANSKEBANK;
        danskebank_embedded_with_a_hyphen: "danskebank-dk.com" => DANSKEBANK;
        proton_homoglyph: "prot0n.me" => PROTON;
        proton_replacement: "protom.me" => PROTON;
        proton_omission: "protn.me" => PROTON;
        proton_repetition: "protonn.me" => PROTON;
        proton_keyword: "proton-verify.com" => PROTON;
        proton_embedded: "proton.me.login-check.net" => PROTON;
        github_transposition: "githbu.com" => GITHUB;
        github_omission: "gihub.com" => GITHUB;
        github_repetition: "githubb.com" => GITHUB;
        github_homoglyph: "g1thub.com" => GITHUB;
        github_replacement: "githud.com" => GITHUB;
        github_keyword: "github-login.com" => GITHUB;
        github_embedded: "github.com.mycompany.com" => GITHUB;
        apple_homoglyph: "app1e.com" => APPLE;
        apple_whole_script_cyrillic: "\u{430}\u{440}\u{440}\u{4cf}\u{435}.com" => APPLE;
        apple_keywords: "apple-id-verify.com" => APPLE;
        microsoft_homoglyph_rn: "rnicrosoft.com" => MICROSOFT;
        microsoft_homoglyph_digit: "micros0ft.com" => MICROSOFT;
        microsoft_keyword: "microsoft-account.com" => MICROSOFT;
        gmail_homoglyph: "gmai1.com" => GMAIL;
        gmail_transposition: "gmial.com" => GMAIL;
        x_com_embedded: "x.com.evil.net" => Some("x.com");
    }
}

/// Links: the address and the text shown for it.
mod link_cases {
    use super::*;

    links! {
        text_names_a_lookalike: "https://paypa1-login.net/x", "paypal.com" => Some("text");
        text_names_the_shop_but_goes_to_a_tracker: "https://click.example-mail.net/c?u=1", "www.shop.dk" => Some("text");
        text_names_a_subdomain_of_the_same_site: "https://mail.shop.dk/x", "https://shop.dk" => None;
        a_file_name_is_not_a_site: "https://files.example.net/a/invoice.pdf", "invoice.pdf" => None;
        a_readme_is_not_a_site: "https://github.com/x/y/blob/main/README.md", "README.md" => None;
        a_script_name_is_not_a_site: "https://github.com/x/y/blob/main/build.sh", "build.sh" => None;
        a_site_on_a_file_like_suffix_written_as_an_address: "https://evil.example.net/", "https://shop.md" => Some("text");
        a_keyword_lookalike: "https://paypal-support.com/", "Log in" => Some("lookalike paypal.com");
        an_embedded_target: "https://paypal.com.evil.example/login", "Log in" => Some("lookalike paypal.com");
        latin_mixed_with_armenian: "https://g\u{585}ogle.com/", "Google" => Some("deceptive");
        latin_mixed_with_cyrillic: "https://p\u{430}ypal.com/", "PayPal" => Some("deceptive");
        cyrillic_letters_that_all_look_latin: "https://\u{455}\u{441}\u{43e}\u{440}\u{435}.com/", "Scope" => Some("deceptive");
        cyrillic_letters_spelling_a_known_name: "https://\u{430}\u{440}\u{440}\u{4cf}\u{435}.org/", "Apple" => Some("lookalike apple.com");
        cyrillic_words_stay_cyrillic: "https://\u{43c}\u{43e}\u{441}\u{43a}\u{432}\u{430}.com/", "Moscow" => None;
        a_cyrillic_site_under_a_cyrillic_suffix: "https://\u{43f}\u{440}\u{438}\u{43c}\u{435}\u{440}.\u{440}\u{444}/", "example" => None;
        a_greek_site: "https://\u{3b5}\u{3bb}\u{3bb}\u{3ac}\u{3b4}\u{3b1}.gr/", "Greece" => None;
        latin_with_han_is_allowed: "https://abc\u{4e2d}\u{6587}.com/", "a site" => None;
        a_german_site_with_an_umlaut: "https://bücher.de/", "Bücher" => None;
        live_as_a_subdomain_elsewhere: "https://live.staticflickr.com/1/2.jpg", "a photo" => None;
        github_enterprise: "https://github.mycompany.com/org/repo", "the repository" => None;
        mail_com_written_as_itself: "https://www.mail.com/", "mail.com" => None;
        domain_name_com: "https://domain-name.com/", "Domain Name" => None;
        microsoft_sign_in: "https://login.microsoftonline.com/common", "Sign in" => None;
        a_name_before_the_at_sign: "https://paypal.com@evil.example/", "PayPal" => Some("deceptive");
    }
}

/// What the design accepts knowingly (docs/design/review-lookalikes.md, "What is left, deliberately"): kept as cases
/// so a change to them is seen.
mod deliberate {
    use super::*;

    senders! {
        a_real_one_edit_neighbour_of_a_known_name_warns: "norden.org" => Some("nordea.dk");
        a_known_name_inside_a_word_with_a_phishing_word_warns: "pineapple-login.com" => Some("apple.com");
    }

    links! {
        a_newsletters_tracker_named_by_its_shop_asks: "https://t.newsletter.example/r?u=2", "https://www.shop.dk/sale" => Some("text");
    }
}
