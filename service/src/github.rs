use anyhow::Context;
use hmac::{Hmac, Mac};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde::Serialize;
use sha2::Sha256;

#[derive(Serialize)]
struct Claims {
    iss: String,
    iat: i64,
    exp: i64,
}

pub struct GitHubApp {
    app_id: String,
    private_key: EncodingKey,
    client: reqwest::Client,
}

impl GitHubApp {
    pub fn new(app_id: String, private_key_pem: &[u8]) -> anyhow::Result<Self> {
        let private_key =
            EncodingKey::from_rsa_pem(private_key_pem).context("invalid RSA private key")?;
        Ok(Self {
            app_id,
            private_key,
            client: reqwest::Client::new(),
        })
    }

    /// Create a JWT valid for ~9 minutes.
    fn generate_jwt(&self) -> anyhow::Result<String> {
        let now = chrono::Utc::now().timestamp();
        let claims = Claims {
            iss: self.app_id.clone(),
            iat: now - 60,
            exp: now + (9 * 60),
        };
        let header = Header::new(Algorithm::RS256);
        Ok(encode(&header, &claims, &self.private_key)?)
    }

    /// Get an installation access token for the given installation ID.
    pub async fn installation_token(&self, installation_id: u64) -> anyhow::Result<String> {
        let jwt = self.generate_jwt()?;
        let url =
            format!("https://api.github.com/app/installations/{installation_id}/access_tokens");
        let resp = self
            .client
            .post(&url)
            .header("Authorization", format!("Bearer {jwt}"))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "devcontainer-now-service")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .context("failed to request installation token")?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!("GitHub API error {status}: {body}");
        }

        let body: serde_json::Value = resp.json().await?;
        let token = body["token"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("missing token in response"))?
            .to_string();
        Ok(token)
    }
}

/// Verify a GitHub webhook signature (X-Hub-Signature-256 header).
pub fn verify_webhook_signature(secret: &[u8], body: &[u8], signature_header: &str) -> bool {
    let Some(hex_sig) = signature_header.strip_prefix("sha256=") else {
        return false;
    };

    let Ok(expected) = hex::decode(hex_sig) else {
        return false;
    };

    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC accepts any key size");
    mac.update(body);
    mac.verify_slice(&expected).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_valid_signature() {
        let secret = b"my-secret";
        let body = b"hello world";

        // Compute expected signature.
        let mut mac = Hmac::<Sha256>::new_from_slice(secret).unwrap();
        mac.update(body);
        let result = mac.finalize();
        let hex_sig = hex::encode(result.into_bytes());

        let header = format!("sha256={hex_sig}");
        assert!(verify_webhook_signature(secret, body, &header));
    }

    #[test]
    fn reject_invalid_signature() {
        assert!(!verify_webhook_signature(
            b"secret",
            b"body",
            "sha256=0000000000000000000000000000000000000000000000000000000000000000"
        ));
    }

    #[test]
    fn reject_missing_prefix() {
        assert!(!verify_webhook_signature(b"secret", b"body", "bad-header"));
    }

    #[test]
    fn reject_invalid_hex() {
        assert!(!verify_webhook_signature(
            b"secret",
            b"body",
            "sha256=not-valid-hex"
        ));
    }
}
