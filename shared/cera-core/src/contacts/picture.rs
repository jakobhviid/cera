//! A contact's picture on the web, loaded as Proton's web app loads it (`useLoadContactImage.ts`): shown at once only
//! when the person lets remote content load in mail, else on asking; through Proton's image proxy when the person
//! has it on, over `https`, so the site never sees who looks; and from the site itself only when the proxy could not
//! get it and the person asked again.

use mail_common::models::MailSettings;
use mail_common::{ImageLoaderError, ImagePolicy};

use crate::bodies::Picture;
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// How a window loads a contact's remote picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureLoad {
    /// Through Proton's image proxy when the person has it on (else from the site, as the web app does).
    AsSet,
    /// From the site itself, which then sees who looks: for when the proxy could not get it and the person asked.
    Direct,
}

impl OpenAccount {
    /// Whether a window shows a contact's remote picture without asking: the person lets remote content load in
    /// mail (`hasShowRemote`). Read from the SDK's store; asks Proton nothing.
    pub async fn shows_remote_pictures(&self) -> bool {
        let tether = self.context().user_stash().connection();
        !MailSettings::get_or_default(&tether).await.hide_remote_images
    }

    /// The remote picture at `url` ([`super::ContactPicture::Remote`]). `None` when Proton's proxy could not get it,
    /// so the window offers [`PictureLoad::Direct`]. Only `http` and `https` pictures load.
    pub async fn remote_contact_picture(&self, url: &str, how: PictureLoad) -> Result<Option<Picture>, MailError> {
        let parsed = url::Url::parse(url).map_err(sdk)?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(MailError::Sdk(format!("a contact's picture is not loaded from {}:", parsed.scheme())));
        }
        let policy = match how {
            PictureLoad::AsSet => ImagePolicy::Safe,
            PictureLoad::Direct => ImagePolicy::Unsafe,
        };
        let no_cid = async |_: &_| Err::<mail_common::models::AttachmentData, String>("no cid: in a card".to_owned());
        match self.context().image_loader().load(url, policy, no_cid).await {
            Ok(loaded) if loaded.data.is_empty() => Ok(None),
            Ok(loaded) => Ok(Some(Picture { data: loaded.data, mime: loaded.mime })),
            Err(ImageLoaderError::ProxyFailed) => Ok(None),
            Err(error) => Err(sdk(error)),
        }
    }
}
