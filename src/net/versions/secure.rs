use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use aes::Aes128;
use anyhow::{anyhow, ensure, Result};
use cfb8::{Decryptor, Encryptor};
use ring::{agreement, hkdf, hmac, rand::SystemRandom};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use valence::protocol::{Decode, Encode, PacketDecoder, PacketEncoder};

use super::super::{
    auth::{Online, Profile},
    read_packet, send,
};
use super::table::Table;

const SERVER_NAME: &str = "server";
const WRITE_LIMIT: usize = 8 * 1024;
const SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x03, 0x21, 0x00,
];
const SESSION_SALT: [i64; 3] = [
    3_195_254_534_265_565_831,
    8_302_438_179_253_405_948,
    6_794_457_759_077_931_664,
];

pub(in crate::net) struct Reader<R> {
    inner: R,
    cipher: Option<Decryptor<Aes128>>,
}

impl<R> Reader<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            cipher: None,
        }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for Reader<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let start = buf.filled().len();
        let result = Pin::new(&mut self.inner).poll_read(cx, buf);
        if matches!(result, Poll::Ready(Ok(()))) {
            if let Some(cipher) = &mut self.cipher {
                for byte in &mut buf.filled_mut()[start..] {
                    cipher.decrypt_block_mut(std::slice::from_mut(byte).into());
                }
            }
        }
        result
    }
}

pub(in crate::net) struct Writer<W> {
    inner: W,
    cipher: Option<Encryptor<Aes128>>,
}

impl<W> Writer<W> {
    pub fn new(inner: W) -> Self {
        Self {
            inner,
            cipher: None,
        }
    }
}

impl<W: AsyncWrite + Unpin> AsyncWrite for Writer<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let Some(cipher) = &self.cipher else {
            return Pin::new(&mut self.inner).poll_write(cx, bytes);
        };
        // TCP often accepts only part of a world's worth of chunks. Encrypting all
        // that is left on every attempt stalls the join, so offer a little at a time.
        let bytes = &bytes[..bytes.len().min(WRITE_LIMIT)];
        let mut next = cipher.clone();
        let mut ciphertext = bytes.to_vec();
        encrypt(&mut next, &mut ciphertext);
        let result = Pin::new(&mut self.inner).poll_write(cx, &ciphertext);
        if let Poll::Ready(Ok(written)) = result {
            if written == bytes.len() {
                self.cipher = Some(next);
            } else if let Some(cipher) = &mut self.cipher {
                // A partial write advances the live cipher only by the bytes accepted by TCP.
                ciphertext[..written].copy_from_slice(&bytes[..written]);
                encrypt(cipher, &mut ciphertext[..written]);
            }
        }
        result
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

fn encrypt(cipher: &mut Encryptor<Aes128>, bytes: &mut [u8]) {
    for byte in bytes {
        cipher.encrypt_block_mut(std::slice::from_mut(byte).into());
    }
}

/// The key exchange that replaced the RSA login in 26.4.
pub(super) async fn login(
    table: &Table,
    online: &Online,
    username: &str,
    reader: &mut Reader<impl AsyncRead + Unpin>,
    writer: &mut Writer<impl AsyncWrite + Unpin>,
    decoder: &mut PacketDecoder,
    encoder: &mut PacketEncoder,
) -> Result<Profile> {
    let private =
        agreement::EphemeralPrivateKey::generate(&agreement::X25519, &SystemRandom::new())
            .map_err(|_| anyhow!("cannot generate a Minecraft session key"))?;
    let public = private
        .compute_public_key()
        .map_err(|_| anyhow!("cannot export the Minecraft session key"))?;
    let mut server_key = SPKI_PREFIX.to_vec();
    server_key.extend_from_slice(public.as_ref());
    let salt: i64 = rand::random();
    send(writer, encoder, 1, |out| {
        salt.encode(&mut *out)?;
        SERVER_NAME.encode(&mut *out)?;
        server_key.as_slice().encode(&mut *out)?;
        true.encode(out)
    })
    .await?;

    let response = read_packet(reader, decoder).await?;
    ensure!(response.id == 1, "expected Minecraft key exchange");
    let mut body = response.body.as_ref();
    let client_key = <&[u8]>::decode(&mut body)?;
    let signature = <[u8; 32]>::decode(&mut body)?;
    ensure!(body.is_empty(), "malformed key exchange");
    let peer = client_key
        .strip_prefix(&SPKI_PREFIX)
        .filter(|key| key.len() == 32)
        .ok_or_else(|| anyhow!("invalid Minecraft public key"))?;
    let peer = agreement::UnparsedPublicKey::new(&agreement::X25519, peer);
    let keys = agreement::agree_ephemeral(private, &peer, |secret| {
        session_keys(
            table.protocol,
            secret,
            salt,
            username,
            &server_key,
            client_key,
            &signature,
        )
    })
    .map_err(|_| anyhow!("invalid Minecraft public key"))??;

    let profile = online.authenticate(username, &keys.session_id).await?;
    send(writer, encoder, 6, |out| 1u8.encode(out)).await?;
    let ack = read_packet(reader, decoder).await?;
    ensure!(
        ack.id == 5 && ack.body.is_empty(),
        "expected encryption acknowledgement"
    );

    reader.cipher = Some(Decryptor::new(
        &keys.inbound_key.into(),
        &keys.inbound_iv.into(),
    ));
    writer.cipher = Some(Encryptor::new(
        &keys.outbound_key.into(),
        &keys.outbound_iv.into(),
    ));
    Ok(profile)
}

struct Session {
    session_id: String,
    inbound_key: [u8; 16],
    outbound_key: [u8; 16],
    inbound_iv: [u8; 16],
    outbound_iv: [u8; 16],
}

struct Length(usize);

impl hkdf::KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}

fn session_keys(
    protocol: i32,
    secret: &[u8],
    salt: i64,
    name: &str,
    server: &[u8],
    client: &[u8],
    proof: &[u8; 32],
) -> Result<Session> {
    let salt_bytes = salt.to_be_bytes();
    let material: Vec<_> = [salt, SESSION_SALT[0], SESSION_SALT[1], SESSION_SALT[2]]
        .into_iter()
        .flat_map(i64::to_be_bytes)
        .collect();
    let key = hkdf::Salt::new(hkdf::HKDF_SHA256, &material).extract(secret);
    let parties = format!("a={SERVER_NAME};b={name}");
    let connection = format!("{parties};protocol={protocol}");
    let expand = |info: &str, out: &mut [u8]| {
        key.expand(&[info.as_bytes()], Length(out.len()))
            .and_then(|okm| okm.fill(out))
            .map_err(|_| anyhow!("cannot derive Minecraft session keys"))
    };

    let mut verify = [0; 32];
    expand(&format!("verify;{parties}"), &mut verify)?;
    let transcript = [
        &protocol.to_be_bytes()[..],
        &salt_bytes,
        &[1],
        SERVER_NAME.as_bytes(),
        server,
        name.as_bytes(),
        client,
    ]
    .join(&b"+"[..]);
    hmac::verify(
        &hmac::Key::new(hmac::HMAC_SHA256, &verify),
        &transcript,
        proof,
    )
    .map_err(|_| anyhow!("Minecraft session integrity verification failed"))?;

    let mut authenticate = [0; 32];
    expand(&format!("authenticate;{parties}"), &mut authenticate)?;
    let keys = [server, client].join(&b"+"[..]);
    let ticket = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, &authenticate), &keys);
    let mut session = Session {
        session_id: base32_hex(&ticket.as_ref()[..25]),
        inbound_key: [0; 16],
        outbound_key: [0; 16],
        inbound_iv: [0; 16],
        outbound_iv: [0; 16],
    };
    expand(&format!("a_to_b;{connection}"), &mut session.outbound_key)?;
    expand(&format!("b_to_a;{connection}"), &mut session.inbound_key)?;
    let [outbound, inbound] = initialization_vectors(proof);
    session.outbound_iv = outbound;
    session.inbound_iv = inbound;
    Ok(session)
}

fn base32_hex(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHIJKLMNOPQRSTUV";
    let mut output = String::with_capacity(bytes.len() * 8 / 5);
    for chunk in bytes.as_chunks::<5>().0 {
        let number = chunk
            .iter()
            .fold(0u64, |value, byte| value << 8 | u64::from(*byte));
        for shift in (0..8).rev() {
            output.push(char::from(
                ALPHABET[((number >> (shift * 5)) & 31) as usize],
            ));
        }
    }
    output
}

fn initialization_vectors(proof: &[u8; 32]) -> [[u8; 16]; 2] {
    // The protocol uses Java's Arrays.hashCode followed by Random.nextBytes.
    let seed = proof.iter().fold(1i32, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(i32::from(*byte as i8))
    });
    const MULTIPLIER: u64 = 0x5deece66d;
    const MASK: u64 = (1 << 48) - 1;
    let mut state = (seed as i64 as u64 ^ MULTIPLIER) & MASK;
    std::array::from_fn(|_| {
        let mut iv = [0; 16];
        for block in iv.as_chunks_mut::<4>().0 {
            state = (state.wrapping_mul(MULTIPLIER).wrapping_add(11)) & MASK;
            block.copy_from_slice(&((state >> 16) as u32).to_le_bytes());
        }
        iv
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn hex<const N: usize>(text: &str) -> [u8; N] {
        std::array::from_fn(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).unwrap())
    }

    /// Values produced by the key exchange classes of the official 26.4.1 jar.
    #[test]
    fn session_keys_match_the_official_client() {
        let secret: [u8; 32] =
            hex("9e987ceba4cede9ae70f5a2d80e7fc4b73374e743cc27c190e553644a0c8ba3e");
        let server: [u8; 44] = hex("302a300506032b656e032100373daa4784c2110742ce2638c4860347981af78559b3eca7fab0186959447d38");
        let client: [u8; 44] = hex("302a300506032b656e032100051a6a1ca0d8bbe701e91bc20607c436a2ba80097fdc1dc16e7fb8776f1e8d2d");
        let proof: [u8; 32] =
            hex("051fbb9f6016882d4de1f0113a102ae89d1b8c22094e886e3b8fb85173646fd3");
        let salt = 0x0123_4567_89ab_cdef;
        let keys = session_keys(779, &secret, salt, "Alpha", &server, &client, &proof).unwrap();
        assert_eq!(keys.session_id, "LQV5FT6SU20TR1RFVPR5AK683VOEL8C29CORBNKO");
        assert_eq!(keys.outbound_key, hex("cfb5fd8719eb06916c4390806bbc542d"));
        assert_eq!(keys.inbound_key, hex("2a91b25ef1cd5c387ca82ba771a6a484"));
        assert_eq!(keys.outbound_iv, hex("1cdea22b639f6f038fc314122de46241"));
        assert_eq!(keys.inbound_iv, hex("710cdad6fb7b0971db881d741ea6902a"));

        let mut forged = proof;
        forged[0] ^= 1;
        assert!(session_keys(779, &secret, salt, "Alpha", &server, &client, &forged).is_err());
        assert!(session_keys(779, &secret, salt, "Mallory", &server, &client, &proof).is_err());
    }

    #[tokio::test]
    async fn encryption_survives_partial_writes() {
        // The pipe only takes seven bytes at a time, so every write is partial.
        let (near, far) = tokio::io::duplex(7);
        let (key, iv) = ([3u8; 16], [9u8; 16]);
        let mut writer = Writer::new(near);
        writer.cipher = Some(Encryptor::new(&key.into(), &iv.into()));
        let mut reader = Reader::new(far);
        reader.cipher = Some(Decryptor::new(&key.into(), &iv.into()));
        let message: Vec<u8> = (0..=255).collect();
        let sent = message.clone();
        let task = tokio::spawn(async move { writer.write_all(&sent).await.unwrap() });
        let mut received = vec![0; message.len()];
        reader.read_exact(&mut received).await.unwrap();
        task.await.unwrap();
        assert_eq!(received, message);
    }

    #[tokio::test]
    async fn encryption_takes_large_writes_in_pieces() {
        let (near, _far) = tokio::io::duplex(4 * WRITE_LIMIT);
        let mut writer = Writer::new(near);
        writer.cipher = Some(Encryptor::new(&[3; 16].into(), &[9; 16].into()));
        let written = writer.write(&vec![0; 3 * WRITE_LIMIT]).await.unwrap();
        assert_eq!(written, WRITE_LIMIT);
    }
}
