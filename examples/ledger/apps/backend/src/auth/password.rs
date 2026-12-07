//! Password hashing with Argon2id.

use std::sync::OnceLock;

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use hornero::prelude::*;

use super::AuthConfig;
use super::error::AuthError;

/// Hashes and verifies passwords. Argon2 is slow on purpose, so the work runs on the blocking
/// thread pool instead of holding up the async workers.
#[derive(Injectable)]
#[inject(hooks)]
pub struct Passwords {
    config: Arc<AuthConfig>,
    /// What unknown usernames are verified against, made at startup.
    #[inject(default)]
    decoy: OnceLock<String>,
}

impl Lifecycle for Passwords {
    /// Hashing once at startup also checks the configured parameters: bad ones stop the boot
    /// instead of failing every registration.
    async fn on_module_init(&self) -> Result<(), BoxError> {
        let decoy = self.hash("a password nobody has".into()).await?;
        let _ = self.decoy.set(decoy);
        Ok(())
    }
}

impl Passwords {
    fn argon2(&self) -> Result<Argon2<'static>, AuthError> {
        let config = &self.config.password;
        let params = Params::new(
            config.memory_kib,
            config.iterations,
            config.parallelism,
            None,
        )
        .map_err(|err| AuthError::Hashing(err.to_string()))?;
        Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
    }

    /// A PHC string with the algorithm, parameters and salt, so changing the configuration
    /// later does not lock anyone out.
    pub async fn hash(&self, password: String) -> Result<String, AuthError> {
        let argon2 = self.argon2()?;
        let mut salt = [0u8; 16];
        getrandom::fill(&mut salt).map_err(|err| AuthError::Hashing(err.to_string()))?;
        blocking(move || {
            let salt = SaltString::encode_b64(&salt)?;
            Ok(argon2
                .hash_password(password.as_bytes(), &salt)?
                .to_string())
        })
        .await
    }

    /// Whether `password` matches `hash`. Without a hash, for a username nobody has, it checks
    /// against a decoy and says no: both answers take as long, so timing tells nobody which
    /// usernames exist.
    pub async fn verify(&self, password: String, hash: Option<String>) -> Result<bool, AuthError> {
        let known = hash.is_some();
        let Some(hash) = hash.or_else(|| self.decoy.get().cloned()) else {
            return Err(AuthError::Hashing("the decoy hash is missing".into()));
        };
        let matches = blocking(move || {
            let hash = PasswordHash::new(&hash)?;
            // The parameters come from the PHC string, not from the configuration.
            Ok(Argon2::default()
                .verify_password(password.as_bytes(), &hash)
                .is_ok())
        })
        .await?;
        Ok(known && matches)
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, argon2::password_hash::Error> + Send + 'static,
) -> Result<T, AuthError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|err| AuthError::Hashing(err.to_string()))?
        .map_err(|err| AuthError::Hashing(err.to_string()))
}
