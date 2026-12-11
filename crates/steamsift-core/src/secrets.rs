//! The Web API key and the family token, kept in Windows Credential Manager (spec 002,
//! section 2), never in the cache or in plain files.

const SERVICE: &str = "SteamSift";

/// A stored secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Secret {
    ApiKey,
    FamilyToken,
}

impl Secret {
    fn entry_name(self) -> &'static str {
        match self {
            Secret::ApiKey => "steam-web-api-key",
            Secret::FamilyToken => "steam-family-token",
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("credential store error: {0}")]
pub struct SecretError(String);

fn entry(secret: Secret) -> Result<keyring::Entry, SecretError> {
    keyring::Entry::new(SERVICE, secret.entry_name()).map_err(|e| SecretError(e.to_string()))
}

/// The stored value, or `None` when nothing is stored.
pub fn load(secret: Secret) -> Result<Option<String>, SecretError> {
    match entry(secret)?.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(SecretError(e.to_string())),
    }
}

pub fn save(secret: Secret, value: &str) -> Result<(), SecretError> {
    entry(secret)?
        .set_password(value)
        .map_err(|e| SecretError(e.to_string()))
}

pub fn delete(secret: Secret) -> Result<(), SecretError> {
    match entry(secret)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(SecretError(e.to_string())),
    }
}
