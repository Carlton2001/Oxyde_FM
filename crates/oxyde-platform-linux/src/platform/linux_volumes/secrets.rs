//! Passwords of encrypted volumes in the user's keyring, through the Secret Service. They are
//! kept as GVfs keeps them, so that Nautilus finds those Oxyde saved, and the other way round.
use crate::platform::PasswordSave;
use futures::future::{select, Either};
use futures::StreamExt;
use std::collections::HashMap;
use std::time::Duration;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::{Connection, Proxy};
use zeroize::Zeroizing;

const SERVICE: &str = "org.freedesktop.secrets";
const PATH: &str = "/org/freedesktop/secrets";
const MANAGER: &str = "org.freedesktop.Secret.Service";
const COLLECTION: &str = "org.freedesktop.Secret.Collection";
const ITEM: &str = "org.freedesktop.Secret.Item";
const PROMPT: &str = "org.freedesktop.Secret.Prompt";
/// GVfs's attribute for the UUID of the encrypted volume, and its schema.
const UUID: &str = "gvfs-luks-uuid";
const SCHEMA: (&str, &str) = ("xdg:schema", "org.gnome.GVfs.Luks.Password");
/// For the calls alone: the keyring's own window waits for the user as long as it takes.
const CALL_TIMEOUT: Duration = Duration::from_secs(25);

const NO_SESSION: &str = "This keyring keeps nothing for the session alone";

/// Whether `save` failed because the keyring, KeePassXC's for one, only keeps for good.
pub(super) fn keeps_for_good_only(error: &zbus::Error) -> bool {
    matches!(error, zbus::Error::Failure(detail) if detail == NO_SESSION)
}

/// Session, parameters, value and content type.
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

struct Keyring {
    connection: Connection,
    session: OwnedObjectPath,
}

/// The password kept for the volume `uuid`; the system may ask to unlock the keyring first.
/// Fails without a keyring.
pub(super) fn lookup(uuid: &str) -> zbus::Result<Option<Zeroizing<String>>> {
    async_io::block_on(async { Keyring::open().await?.password(uuid).await })
}

/// Keeps the password as `save` tells, in place of the one kept before; `Never` forgets it.
pub(super) fn save(
    uuid: &str,
    password: &str,
    save: PasswordSave,
    label: &str,
) -> zbus::Result<()> {
    async_io::block_on(async {
        let keyring = Keyring::open().await?;
        let (kept, _) = keyring.search(uuid).await?;
        let alias = match save {
            PasswordSave::Never => None,
            PasswordSave::Session => Some("session"),
            PasswordSave::Permanently => Some("default"),
        };
        let mut created = None;
        if let Some(alias) = alias {
            let collection = match keyring.collection(alias).await {
                // Nothing can be kept for the session: what was kept for good goes all the
                // same, or it would be tried again at each mount.
                Err(error) if save == PasswordSave::Session => {
                    keyring.delete(&kept).await?;
                    return Err(error);
                }
                collection => collection?,
            };
            let Some(collection) = collection else {
                // The user closed the keyring's window.
                return Ok(());
            };
            created = keyring.create(&collection, uuid, password, label).await?;
            if created.is_none() {
                return Ok(());
            }
        }
        let replaced = kept.iter().filter(|item| Some(*item) != created.as_ref());
        keyring.delete(replaced).await
    })
}

impl Keyring {
    async fn open() -> zbus::Result<Self> {
        let connection = zbus::connection::Builder::session()?
            .method_timeout(CALL_TIMEOUT)
            .build()
            .await?;
        // Unencrypted on the user's own bus, whose programs may all ask the keyring anyway.
        let (_, session): (OwnedValue, OwnedObjectPath) =
            Proxy::new(&connection, SERVICE, PATH, MANAGER)
                .await?
                .call("OpenSession", &("plain", Value::from("")))
                .await?;
        Ok(Self {
            connection,
            session,
        })
    }

    async fn proxy<'a>(
        &'a self,
        path: &'a OwnedObjectPath,
        interface: &'static str,
    ) -> zbus::Result<Proxy<'a>> {
        Proxy::new(&self.connection, SERVICE, path, interface).await
    }

    async fn manager(&self) -> zbus::Result<Proxy<'_>> {
        Proxy::new(&self.connection, SERVICE, PATH, MANAGER).await
    }

    /// The items kept for `uuid`, readable and locked.
    async fn search(
        &self,
        uuid: &str,
    ) -> zbus::Result<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>)> {
        let attributes = HashMap::from([(UUID, uuid)]);
        (self.manager().await?)
            .call("SearchItems", &(attributes,))
            .await
    }

    async fn delete(&self, items: impl IntoIterator<Item = &OwnedObjectPath>) -> zbus::Result<()> {
        for item in items {
            let prompt: OwnedObjectPath =
                (self.proxy(item, ITEM).await?.call("Delete", &())).await?;
            self.confirm(&prompt).await?;
        }
        Ok(())
    }

    async fn password(&self, uuid: &str) -> zbus::Result<Option<Zeroizing<String>>> {
        let (readable, locked) = self.search(uuid).await?;
        let item = match (readable.into_iter().next(), locked.into_iter().next()) {
            (Some(item), _) => item,
            (None, Some(item)) if self.unlock(&item).await? => item,
            _ => return Ok(None),
        };
        let (secret,): (Secret,) = (self.proxy(&item, ITEM).await?)
            .call("GetSecret", &(&self.session,))
            .await?;
        let value = Zeroizing::new(secret.2);
        Ok(std::str::from_utf8(&value)
            .ok()
            .map(|password| Zeroizing::new(password.to_owned())))
    }

    /// Unlocks a collection or the one of an item; false when the user refused.
    async fn unlock(&self, path: &OwnedObjectPath) -> zbus::Result<bool> {
        let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = (self.manager().await?)
            .call("Unlock", &(vec![path],))
            .await?;
        Ok(self.confirm(&prompt).await?.is_some())
    }

    /// The collection an alias names, unlocked; the default one is created when the user has
    /// none. That of the session never is: another keyring than GNOME's, which has one, would
    /// keep for good what it holds. `None` when the user refused.
    async fn collection(&self, alias: &str) -> zbus::Result<Option<OwnedObjectPath>> {
        let manager = self.manager().await?;
        let collection: OwnedObjectPath = manager.call("ReadAlias", &(alias,)).await?;
        if collection.as_str() != "/" {
            return Ok(self.unlock(&collection).await?.then_some(collection));
        }
        if alias != "default" {
            return Err(zbus::Error::Failure(NO_SESSION.into()));
        }
        let properties = HashMap::from([(
            "org.freedesktop.Secret.Collection.Label",
            Value::from("Default"),
        )]);
        let created: (OwnedObjectPath, OwnedObjectPath) = manager
            .call("CreateCollection", &(properties, alias))
            .await?;
        self.created(created).await
    }

    async fn create(
        &self,
        collection: &OwnedObjectPath,
        uuid: &str,
        password: &str,
        label: &str,
    ) -> zbus::Result<Option<OwnedObjectPath>> {
        let attributes = HashMap::from([(UUID, uuid), SCHEMA]);
        let properties = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Value::from(label)),
            (
                "org.freedesktop.Secret.Item.Attributes",
                Value::from(attributes),
            ),
        ]);
        let secret = (
            &self.session,
            &[][..] as &[u8],
            password.as_bytes(),
            "text/plain",
        );
        let created = (self.proxy(collection, COLLECTION).await?)
            .call("CreateItem", &(properties, secret, true))
            .await?;
        self.created(created).await
    }

    /// What a creation gives: at once, or at the end of the keyring's window.
    async fn created(
        &self,
        (path, prompt): (OwnedObjectPath, OwnedObjectPath),
    ) -> zbus::Result<Option<OwnedObjectPath>> {
        let Some(result) = self.confirm(&prompt).await? else {
            return Ok(None);
        };
        if path.as_str() != "/" {
            return Ok(Some(path));
        }
        let path: ObjectPath = result.downcast_ref()?;
        Ok(Some(path.to_owned().into()))
    }

    /// Shows the keyring's own window, if `prompt` names one, and waits for its answer: `None`
    /// when the user closed it, or when the keyring quit.
    async fn confirm(&self, prompt: &OwnedObjectPath) -> zbus::Result<Option<OwnedValue>> {
        if prompt.as_str() == "/" {
            return Ok(Some(Value::from("").try_into()?));
        }
        let proxy = self.proxy(prompt, PROMPT).await?;
        let mut completed = proxy.receive_signal("Completed").await?;
        let bus = zbus::fdo::DBusProxy::new(&self.connection).await?;
        let mut owner = bus
            .receive_name_owner_changed_with_args(&[(0, SERVICE)])
            .await?;
        proxy.call::<_, _, ()>("Prompt", &("",)).await?;
        match select(completed.next(), owner.next()).await {
            Either::Left((Some(message), _)) => {
                let (dismissed, result): (bool, OwnedValue) = message.body().deserialize()?;
                Ok((!dismissed).then_some(result))
            }
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
#[path = "tests/secrets.rs"]
mod tests;
