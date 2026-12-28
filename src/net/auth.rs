use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{ensure, Context, Result};
use getrandom::SysRng;
use num_bigint::BigInt;
use rsa::pkcs8::{DecodePublicKey, EncodePublicKey};
use rsa::{Pkcs1v15Encrypt, Pkcs1v15Sign, PrivateKey, PublicKey};
use serde::Deserialize;
use sha1::{Digest, Sha1};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout;
use valence::prelude::Uuid;
use valence::protocol::profile::Property;
use valence::protocol::{Decode, Encode, PacketEncoder};

use super::{read_packet, send, PacketDecoder};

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

/// How long a login waits for a skin.
const SKIN_WAIT: Duration = Duration::from_secs(3);
/// How long a skin that was found, or not, is used before it is looked up anew.
const SKIN_AGE: Duration = Duration::from_secs(600);
/// The most names whose skins are kept.
const MAX_SKINS: usize = 1000;

/// The skins of names, for logins that no account comes with.
#[derive(Default)]
pub(super) struct Skins {
    known: Mutex<HashMap<String, (Instant, Vec<Property>)>>,
}

impl Skins {
    /// The properties of the account of this name. Without one, or without an
    /// answer in time, the player gets a default skin.
    pub async fn of(&self, name: &str) -> Vec<Property> {
        let key = name.to_ascii_lowercase();
        if let Some((when, properties)) = self.known.lock().unwrap().get(&key) {
            if when.elapsed() < SKIN_AGE {
                return properties.clone();
            }
        }
        let found = match timeout(SKIN_WAIT, Self::ask(&key)).await {
            Ok(Ok(found)) => found,
            Ok(Err(error)) => {
                tracing::debug!(%error, "No skin");
                return Vec::new();
            }
            Err(_) => return Vec::new(),
        };
        let mut known = self.known.lock().unwrap();
        if known.len() >= MAX_SKINS {
            known.clear();
        }
        known.insert(key, (Instant::now(), found.clone()));
        found
    }

    async fn ask(name: &str) -> Result<Vec<Property>> {
        #[derive(Deserialize)]
        struct Account {
            id: Uuid,
        }
        let http = reqwest::Client::builder().timeout(SKIN_WAIT).build()?;
        let account = http
            .get(format!(
                "https://api.mojang.com/users/profiles/minecraft/{name}"
            ))
            .send()
            .await?;
        if matches!(account.status().as_u16(), 204 | 404) {
            return Ok(Vec::new()); // Nobody has the name.
        }
        let id = account.error_for_status()?.json::<Account>().await?.id;
        // 1.8 shows only signed skins.
        let profile = http
            .get(format!(
                "https://sessionserver.mojang.com/session/minecraft/profile/{}?unsigned=false",
                id.simple()
            ))
            .send()
            .await?
            .error_for_status()?
            .json::<Profile>()
            .await?;
        Ok(profile.properties)
    }
}

/// The signed skin of the account of a name, or `None` if nobody has the name.
pub fn skin_of(name: &str) -> Result<Option<Property>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    // Two questions, each with a limit of its own.
    let found = runtime.block_on(Skins::ask(name))?;
    let signed = |one: &Property| one.name == "textures" && one.signature.is_some();
    Ok(found.into_iter().find(signed))
}

/// The key an account signs with, used by clients from 1.19 to 1.19.2.
pub(super) struct PlayerKey(PublicKey);

impl PlayerKey {
    pub fn new(der: &[u8]) -> Result<Self> {
        Ok(Self(PublicKey::from_public_key_der(der)?))
    }
}

/// How the encryption request and its answer look in one release.
#[derive(Clone, Copy, Default)]
pub(super) struct Challenge<'a> {
    /// The request says whether to contact the session server.
    pub asks_to_authenticate: bool,
    /// The answer may carry a signature instead of the encrypted token.
    pub may_be_signed: bool,
    pub key: Option<&'a PlayerKey>,
}

#[derive(Clone)]
pub(super) struct Online {
    key: PrivateKey,
    public_key: Vec<u8>,
    http: reqwest::Client,
}

impl Online {
    pub fn new() -> Result<Self> {
        let key = PrivateKey::new(&mut SysRng, 1024)?;
        let public_key = PublicKey::from(&key).to_public_key_der()?.into_vec();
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
        challenge: Challenge<'_>,
        reader: &mut (impl AsyncRead + Unpin),
        writer: &mut (impl AsyncWrite + Unpin),
        decoder: &mut PacketDecoder,
        encoder: &mut PacketEncoder,
    ) -> Result<Profile> {
        let server_id = self
            .exchange(challenge, reader, writer, decoder, encoder)
            .await?;
        self.authenticate(username, &server_id).await
    }

    /// Agrees on a session key, turns on encryption, and returns the ID under
    /// which the client told Mojang about this session.
    async fn exchange(
        &self,
        challenge: Challenge<'_>,
        reader: &mut (impl AsyncRead + Unpin),
        writer: &mut (impl AsyncWrite + Unpin),
        decoder: &mut PacketDecoder,
        encoder: &mut PacketEncoder,
    ) -> Result<String> {
        let verify_token: [u8; 16] = rand::random();
        send(writer, encoder, 1, |out| {
            "".encode(&mut *out)?; // Server ID, unused since 1.7.
            self.public_key.as_slice().encode(&mut *out)?;
            verify_token.as_slice().encode(&mut *out)?;
            if challenge.asks_to_authenticate {
                true.encode(out)?;
            }
            Ok(())
        })
        .await?;
        let response = read_packet(reader, decoder).await?;
        ensure!(response.id == 1, "expected an encryption response");
        let mut body = response.body.as_ref();
        // What was not encrypted for this key comes out as other bytes and not as an
        // error, which would help to find the key. The token below tells.
        let decrypt = |data: &[u8]| self.key.decrypt(Pkcs1v15Encrypt, data);
        let secret = decrypt(<&[u8]>::decode(&mut body)?)?;
        if challenge.may_be_signed && !bool::decode(&mut body)? {
            let salt = i64::decode(&mut body)?;
            let signature = <&[u8]>::decode(&mut body)?;
            let key = challenge.key.context("signed login without a key")?;
            let digest = Sha256::new()
                .chain_update(verify_token)
                .chain_update(salt.to_be_bytes())
                .finalize();
            key.0
                .verify(Pkcs1v15Sign::new::<rsa::sha2::Sha256>(), &digest, signature)
                .context("invalid login signature")?;
        } else {
            let token = decrypt(<&[u8]>::decode(&mut body)?)?;
            ensure!(
                bool::from(token.as_slice().ct_eq(&verify_token)),
                "invalid login response"
            );
        }
        ensure!(body.is_empty(), "unexpected login data");
        let secret: [u8; 16] = secret
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid session key"))?;

        decoder.enable_encryption(&secret);
        encoder.enable_encryption(&secret);
        let digest = Sha1::new()
            .chain_update(secret)
            .chain_update(&self.public_key)
            .finalize();
        Ok(BigInt::from_signed_bytes_be(&digest).to_str_radix(16))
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

    /// What a client answers instead of the token it was sent.
    #[derive(Clone, Copy, PartialEq)]
    enum Token {
        Right,
        Wrong,
        /// Not encrypted for the key of the server.
        Broken,
    }
    use Token::*;

    /// Answers the challenge like a client would. The session server is never
    /// reached: a correct answer ends in encryption and then a closed socket.
    async fn answer(
        challenge: Challenge<'_>,
        signer: Option<&PrivateKey>,
        token_sent: Token,
    ) -> Result<()> {
        let auth = Online::new().unwrap();
        let (server, mut client) = tokio::io::duplex(1024);
        let (mut reader, mut writer) = tokio::io::split(server);
        let mut inbound = PacketDecoder::new();
        let mut outbound = PacketEncoder::new();
        let server = async {
            let respond = auth.exchange(
                challenge,
                &mut reader,
                &mut writer,
                &mut inbound,
                &mut outbound,
            );
            respond.await.map(|_| ())
        };
        let client = async move {
            let mut decoder = PacketDecoder::new();
            let frame = read_packet(&mut client, &mut decoder).await.unwrap();
            assert_eq!(frame.id, 1);
            let mut body = frame.body.as_ref();
            assert_eq!(<&str>::decode(&mut body).unwrap(), "");
            let key = <&[u8]>::decode(&mut body).unwrap();
            let key = PublicKey::from_public_key_der(key).unwrap();
            let mut token = <&[u8]>::decode(&mut body).unwrap().to_vec();
            assert_eq!(token.len(), 16);
            assert_eq!(
                body,
                if challenge.asks_to_authenticate {
                    &[1][..]
                } else {
                    &[]
                }
            );
            if token_sent == Wrong {
                token[0] ^= 1;
            }
            let encrypt = |data: &[u8]| key.encrypt(&mut SysRng, Pkcs1v15Encrypt, data).unwrap();
            send(&mut client, &mut PacketEncoder::new(), 1, |out| {
                encrypt(&[7; 16]).as_slice().encode(&mut *out)?;
                if challenge.may_be_signed {
                    signer.is_none().encode(&mut *out)?;
                }
                if token_sent == Broken {
                    return [5; 128].as_slice().encode(out);
                }
                let Some(signer) = signer else {
                    return encrypt(&token).as_slice().encode(out);
                };
                5i64.encode(&mut *out)?;
                let digest = Sha256::new()
                    .chain_update(&token)
                    .chain_update(5i64.to_be_bytes())
                    .finalize();
                let signature = signer.sign(Pkcs1v15Sign::new::<rsa::sha2::Sha256>(), &digest)?;
                signature.as_slice().encode(out)
            })
            .await
            .unwrap();
        };
        tokio::join!(server, client).0
    }

    #[tokio::test]
    async fn online_login_checks_the_encrypted_token() {
        for asks_to_authenticate in [false, true] {
            let challenge = Challenge {
                asks_to_authenticate,
                ..Challenge::default()
            };
            answer(challenge, None, Right).await.unwrap();
            assert!(answer(challenge, None, Wrong).await.is_err());
        }
    }

    /// Who can tell the two apart can use the server to decrypt what others sent.
    #[tokio::test]
    async fn a_badly_encrypted_token_is_refused_just_like_a_wrong_one() {
        for may_be_signed in [false, true] {
            let challenge = Challenge {
                may_be_signed,
                ..Challenge::default()
            };
            for token in [Wrong, Broken] {
                let error = answer(challenge, None, token).await.unwrap_err();
                assert_eq!(error.to_string(), "invalid login response");
            }
        }
    }

    #[tokio::test]
    async fn online_login_checks_the_signed_token() {
        let signer = PrivateKey::new(&mut SysRng, 1024).unwrap();
        let key = PlayerKey(PublicKey::from(&signer));
        let challenge = Challenge {
            may_be_signed: true,
            key: Some(&key),
            ..Challenge::default()
        };
        answer(challenge, Some(&signer), Right).await.unwrap();
        assert!(answer(challenge, Some(&signer), Wrong).await.is_err());
        answer(challenge, None, Right).await.unwrap();
        let unknown = Challenge {
            key: None,
            ..challenge
        };
        assert!(answer(unknown, Some(&signer), Right).await.is_err());
    }
}
