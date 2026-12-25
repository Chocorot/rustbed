use std::time::Duration;

use anyhow::{ensure, Context, Result};
use num_bigint::BigInt;
use rand::rngs::OsRng;
use rsa::{pkcs8::EncodePublicKey, Pkcs1v15Encrypt, RsaPrivateKey, RsaPublicKey};
use serde::Deserialize;
use sha1::{Digest, Sha1};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use valence::prelude::Uuid;
use valence::protocol::packets::login::{LoginHelloS2c, LoginKeyC2s};
use valence::protocol::profile::Property;
use valence::protocol::PacketEncoder;

use super::{read_packet, PacketDecoder};

#[derive(Deserialize)]
pub(super) struct Profile {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub properties: Vec<Property>,
}

impl Profile {
    pub fn offline(name: &str) -> Self {
        let digest = Sha256::digest(name);
        let id = Uuid::from_slice(&digest[..16]).expect("UUID length is 16 bytes");
        Self {
            id,
            name: name.to_owned(),
            properties: Vec::new(),
        }
    }
}

#[derive(Clone)]
pub(super) struct Online {
    key: RsaPrivateKey,
    public_key: Vec<u8>,
    http: reqwest::Client,
}

impl Online {
    pub fn new() -> Result<Self> {
        let key = RsaPrivateKey::new(&mut OsRng, 1024)?;
        let public_key = RsaPublicKey::from(&key).to_public_key_der()?.into_vec();
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(6))
            .build()?;
        Ok(Self {
            key,
            public_key,
            http,
        })
    }

    pub async fn verify(
        &self,
        username: &str,
        reader: &mut (impl AsyncRead + Unpin),
        writer: &mut (impl AsyncWrite + Unpin),
        decoder: &mut PacketDecoder,
        encoder: &mut PacketEncoder,
    ) -> Result<Profile> {
        let verify_token: [u8; 16] = rand::random();
        encoder.append_packet(&LoginHelloS2c {
            server_id: "".into(),
            public_key: &self.public_key,
            verify_token: &verify_token,
        })?;
        writer.write_all(&encoder.take()).await?;
        let frame = read_packet(reader, decoder).await?;
        let response = frame.decode::<LoginKeyC2s<'_>>()?;
        let secret =
            self.key
                .decrypt_blinded(&mut OsRng, Pkcs1v15Encrypt, response.shared_secret)?;
        let token = self
            .key
            .decrypt_blinded(&mut OsRng, Pkcs1v15Encrypt, response.verify_token)?;
        ensure!(
            bool::from(token.as_slice().ct_eq(&verify_token)),
            "invalid login response"
        );
        let secret: [u8; 16] = secret
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid session key"))?;

        decoder.enable_encryption(&secret);
        encoder.enable_encryption(&secret);
        let digest = Sha1::new()
            .chain_update(secret)
            .chain_update(&self.public_key)
            .finalize();
        let server_id = BigInt::from_signed_bytes_be(&digest).to_str_radix(16);
        self.authenticate(username, &server_id).await
    }

    pub async fn authenticate(&self, username: &str, server_id: &str) -> Result<Profile> {
        let profile = self
            .http
            .get("https://sessionserver.mojang.com/session/minecraft/hasJoined")
            .query(&[("username", username), ("serverId", server_id)])
            .send()
            .await?
            .error_for_status()?
            .json::<Profile>()
            .await
            .context("Minecraft session could not be verified")?;
        ensure!(
            profile.name.eq_ignore_ascii_case(username),
            "session username mismatch"
        );
        Ok(profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn online_login_requires_an_encryption_response() {
        let auth = Online::new().unwrap();
        let (server, mut client) = tokio::io::duplex(1024);
        let (mut reader, mut writer) = tokio::io::split(server);
        let mut inbound = PacketDecoder::new();
        let mut outbound = PacketEncoder::new();
        let verify = auth.verify(
            "Tester",
            &mut reader,
            &mut writer,
            &mut inbound,
            &mut outbound,
        );
        let inspect = async move {
            let mut decoder = PacketDecoder::new();
            let frame = read_packet(&mut client, &mut decoder).await.unwrap();
            let challenge = frame.decode::<LoginHelloS2c<'_>>().unwrap();
            assert!(challenge.server_id.0.is_empty());
            assert!(!challenge.public_key.is_empty());
            assert_eq!(challenge.verify_token.len(), 16);
        };
        let (result, ()) = tokio::join!(verify, inspect);
        assert!(result.is_err());
    }
}
