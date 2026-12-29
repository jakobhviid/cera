//! An account's picture (`cera_core::account_picture`) against a fake Proton: one chosen in Cera first, kept on this
//! computer only; then the domain's (Proton's logo); then the person's own contact's photo; then initials.

use std::time::Duration;

use cera_core::account_picture::Source;

use crate::contacts::contacts_with_cards;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nchosen for the account";

/// The fake account's own card (its address is `rust_test@proton.ch`), with a photo, and another, so the fill takes
/// Proton's page, which carries each contact's addresses (the fake's own fetch of one contact carries none).
fn own_card() -> Vec<String> {
    vec![
        "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person 0\r\nEMAIL:rust_test@proton.ch\r\nPHOTO;ENCODING=b;TYPE=JPEG:/9j/4AEA\r\nEND:VCARD\r\n".to_owned(),
        "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Person 1\r\nEND:VCARD\r\n".to_owned(),
    ]
}

/// With no logo for its domain (proton.ch, a shared provider's, gets no website icon): the person's own contact's
/// photo; a picture chosen in Cera before it, asking nothing of Proton; removed, the photo again.
#[tokio::test(flavor = "multi_thread")]
async fn a_chosen_picture_comes_first_and_stays_on_this_computer() {
    let fake = contacts_with_cards(own_card()).await;
    let (_core, account) = fake.sign_in().await;
    assert_eq!(account.account_picture(false).await.source, Source::Initials, "no card kept yet");
    account.fill_contact_cards(Duration::ZERO).await.expect("the cards filled");
    let own = account.account_picture(false).await;
    assert_eq!(own.source, Source::Contact);
    assert_eq!(own.image.as_deref(), Some(&[0xFF, 0xD8, 0xFF, 0xE0, 0x01, 0x00][..]));

    let before = fake.server().received_requests().await.expect("recorded").len();
    assert!(account.choose_account_picture(b"GIF89a not a PNG").is_err(), "only the square PNG the window made");
    account.choose_account_picture(PNG).expect("kept");
    let chosen = account.account_picture(false).await;
    assert_eq!((chosen.source, chosen.image.as_deref()), (Source::Chosen, Some(PNG)));
    assert_eq!(fake.server().received_requests().await.expect("recorded").len(), before, "nothing sent to Proton");

    account.remove_account_picture();
    assert_eq!(account.account_picture(false).await.source, Source::Contact);
    assert_eq!(account.chosen_account_picture(), None);
}
