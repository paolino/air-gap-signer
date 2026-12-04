//! Cardano wallet keys without an operating system: the CIP-3 (Icarus)
//! master key, BIP32-Ed25519 child derivation (scheme V2, the one Shelley
//! wallets use along CIP-1852 paths), Ed25519 signing with a 64-byte
//! extended key, and Shelley enterprise and base addresses.
//!
//! The same code runs on the development machine (`cardano-keys-host`) and
//! on the STM32H573 (`cardano-keys-firmware`).
//!
//! Secret arithmetic goes through `curve25519-dalek` scalars and the
//! byte-wise carry loops below; none of them branches on, or indexes memory
//! by, a secret value.
#![cfg_attr(not(test), no_std)]

use blake2::digest::consts::U28;
use blake2::{Blake2b, Digest};
use curve25519_dalek::edwards::EdwardsPoint;
use curve25519_dalek::scalar::Scalar;
use ed25519_dalek::hazmat::{raw_sign, ExpandedSecretKey};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use hmac::{Hmac, Mac};
use sha2::Sha512;
use zeroize::{Zeroize, ZeroizeOnDrop};

/// Index offset of hardened children (`2^31`).
pub const HARDENED: u32 = 0x8000_0000;

/// CIP-3 PBKDF2 iteration count.
pub const PBKDF2_ROUNDS: u32 = 4096;

/// A Cardano extended private key: the 32-byte scalar `kL`, the 32-byte
/// nonce prefix `kR`, and the 32-byte chain code. This 96-byte layout is
/// the one `cardano-address` encodes as `root_xsk`, `acct_xsk`, `addr_xsk`.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct XPrv {
    pub kl: [u8; 32],
    pub kr: [u8; 32],
    pub cc: [u8; 32],
}

/// Recovery phrase could not be decoded.
#[derive(Debug, PartialEq, Eq)]
pub struct PhraseError;

impl XPrv {
    /// The 96 bytes `kL || kR || chain code`.
    pub fn to_bytes(&self) -> [u8; 96] {
        let mut out = [0u8; 96];
        out[..32].copy_from_slice(&self.kl);
        out[32..64].copy_from_slice(&self.kr);
        out[64..].copy_from_slice(&self.cc);
        out
    }

    /// Public key `A = kL · B`.
    pub fn public_key(&self) -> [u8; 32] {
        public_key(&self.kl)
    }

    /// Public key followed by chain code, as `cardano-address` encodes `*_xvk`.
    pub fn xpub(&self) -> [u8; 64] {
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&self.public_key());
        out[32..].copy_from_slice(&self.cc);
        out
    }

    /// Child key at `index` (hardened when `index >= HARDENED`).
    pub fn derive(&self, index: u32) -> XPrv {
        derive_private(self, index)
    }

    /// Follow a path of indexes from this key.
    pub fn derive_path(&self, path: &[u32]) -> XPrv {
        let mut k = self.clone();
        for &i in path {
            k = k.derive(i);
        }
        k
    }

    /// Ed25519 signature of `msg` with this extended key: the nonce comes
    /// from `kR`, the scalar is `kL` taken modulo the group order without
    /// clamping (a derived `kL` is not in clamped form).
    pub fn sign(&self, msg: &[u8]) -> [u8; 64] {
        let esk = expanded(self);
        let vk = VerifyingKey::from(&esk);
        raw_sign::<Sha512>(&esk, msg, &vk).to_bytes()
    }
}

fn expanded(k: &XPrv) -> ExpandedSecretKey {
    ExpandedSecretKey {
        scalar: Scalar::from_bytes_mod_order(k.kl),
        hash_prefix: k.kr,
    }
}

/// Entropy of an English BIP-39 recovery phrase (checksum verified).
/// Returns the number of entropy bytes written into `out`.
pub fn entropy_from_phrase(phrase: &str, out: &mut [u8; 32]) -> Result<usize, PhraseError> {
    let m = bip39::Mnemonic::parse_in_normalized(bip39::Language::English, phrase)
        .map_err(|_| PhraseError)?;
    let (mut full, len) = m.to_entropy_array();
    out[..len].copy_from_slice(&full[..len]);
    full.zeroize();
    Ok(len)
}

/// CIP-3 Icarus master key: PBKDF2-HMAC-SHA512 with the passphrase as
/// password, the entropy as salt, 4096 rounds and 96 output bytes, then the
/// bit tweak on the scalar half.
pub fn master_from_entropy(entropy: &[u8], passphrase: &[u8]) -> XPrv {
    let mut data = [0u8; 96];
    pbkdf2::pbkdf2_hmac::<Sha512>(passphrase, entropy, PBKDF2_ROUNDS, &mut data);
    data[0] &= 0b1111_1000;
    data[31] &= 0b0001_1111;
    data[31] |= 0b0100_0000;
    let mut k = XPrv {
        kl: [0; 32],
        kr: [0; 32],
        cc: [0; 32],
    };
    k.kl.copy_from_slice(&data[..32]);
    k.kr.copy_from_slice(&data[32..64]);
    k.cc.copy_from_slice(&data[64..]);
    data.zeroize();
    k
}

/// `A = kL · B`, with `kL` reduced modulo the group order (equal to the
/// unreduced product because `B` has that order).
pub fn public_key(kl: &[u8; 32]) -> [u8; 32] {
    let mut s = Scalar::from_bytes_mod_order(*kl);
    let a = EdwardsPoint::mul_base(&s).compress().to_bytes();
    s.zeroize();
    a
}

type HmacSha512 = Hmac<Sha512>;

fn hmac2(key: &[u8; 32], tag: u8, body: &[u8], index: u32) -> [u8; 64] {
    let mut mac = <HmacSha512 as Mac>::new_from_slice(key).expect("HMAC takes any key length");
    mac.update(&[tag]);
    mac.update(body);
    mac.update(&index.to_le_bytes());
    mac.finalize().into_bytes().into()
}

/// BIP32-Ed25519 private child derivation, scheme V2 (carry propagated over
/// all 32 bytes of `kL`), as in `cardano-crypto` `deriveXPrv DerivationScheme2`.
pub fn derive_private(parent: &XPrv, index: u32) -> XPrv {
    let hardened = index >= HARDENED;
    let mut body = [0u8; 64];
    let (z_tag, c_tag, body_len) = if hardened {
        body[..32].copy_from_slice(&parent.kl);
        body[32..].copy_from_slice(&parent.kr);
        (0x00, 0x01, 64)
    } else {
        body[..32].copy_from_slice(&parent.public_key());
        (0x02, 0x03, 32)
    };
    let mut z = hmac2(&parent.cc, z_tag, &body[..body_len], index);
    let mut i = hmac2(&parent.cc, c_tag, &body[..body_len], index);
    body.zeroize();

    let mut child = XPrv {
        kl: [0; 32],
        kr: [0; 32],
        cc: [0; 32],
    };
    // kL' = kL + 8 * zL, zL = first 28 bytes of Z.
    let mut carry: u16 = 0;
    for n in 0..32 {
        let zl = if n < 28 { (z[n] as u16) << 3 } else { 0 };
        let r = parent.kl[n] as u16 + zl + carry;
        child.kl[n] = r as u8;
        carry = r >> 8;
    }
    // kR' = kR + zR mod 2^256, zR = last 32 bytes of Z.
    carry = 0;
    for n in 0..32 {
        let r = parent.kr[n] as u16 + z[32 + n] as u16 + carry;
        child.kr[n] = r as u8;
        carry = r >> 8;
    }
    child.cc.copy_from_slice(&i[32..]);
    z.zeroize();
    i.zeroize();
    child
}

/// Check an Ed25519 signature (public data only).
pub fn verify(public_key: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    match VerifyingKey::from_bytes(public_key) {
        Ok(vk) => vk.verify(msg, &Signature::from_bytes(sig)).is_ok(),
        Err(_) => false,
    }
}

/// Blake2b-224 of a public key: the key hash inside Shelley addresses.
pub fn key_hash(public_key: &[u8; 32]) -> [u8; 28] {
    Blake2b::<U28>::digest(public_key).into()
}

/// Shelley enterprise address (header type 6) for a payment key hash.
pub fn enterprise_address(network: u8, payment: &[u8; 28]) -> [u8; 29] {
    let mut a = [0u8; 29];
    a[0] = 0x60 | (network & 0x0f);
    a[1..].copy_from_slice(payment);
    a
}

/// Shelley base address (header type 0): payment key hash, stake key hash.
pub fn base_address(network: u8, payment: &[u8; 28], stake: &[u8; 28]) -> [u8; 57] {
    let mut a = [0u8; 57];
    a[0] = network & 0x0f;
    a[1..29].copy_from_slice(payment);
    a[29..].copy_from_slice(stake);
    a
}

/// Bech32 (BIP-173 checksum, no length limit, as CIP-5 uses it).
pub mod bech32 {
    use core::fmt::{self, Write};

    const CHARSET: &[u8; 32] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";

    fn polymod(values: impl Iterator<Item = u8>) -> u32 {
        const GEN: [u32; 5] = [0x3b6a57b2, 0x26508e6d, 0x1ea119fa, 0x3d4233dd, 0x2a1462b3];
        let mut chk: u32 = 1;
        for v in values {
            let b = chk >> 25;
            chk = ((chk & 0x1ff_ffff) << 5) ^ v as u32;
            for (i, g) in GEN.iter().enumerate() {
                if (b >> i) & 1 == 1 {
                    chk ^= g;
                }
            }
        }
        chk
    }

    fn five_bit(data: &[u8]) -> impl Iterator<Item = u8> + Clone + '_ {
        let groups = (data.len() * 8).div_ceil(5);
        (0..groups).map(move |g| {
            let bit = g * 5;
            let byte = bit / 8;
            let hi = data[byte] as u16;
            let lo = if byte + 1 < data.len() {
                data[byte + 1] as u16
            } else {
                0
            };
            let word = (hi << 8) | lo;
            ((word >> (11 - (bit % 8))) & 0x1f) as u8
        })
    }

    /// Write `hrp1<data><checksum>` into `out`.
    pub fn encode(hrp: &str, data: &[u8], out: &mut impl Write) -> fmt::Result {
        let words = five_bit(data);
        let hrp_hi = hrp.bytes().map(|c| c >> 5);
        let hrp_lo = hrp.bytes().map(|c| c & 0x1f);
        let pm = polymod(
            hrp_hi
                .chain(core::iter::once(0))
                .chain(hrp_lo)
                .chain(words.clone())
                .chain([0u8; 6]),
        ) ^ 1;
        out.write_str(hrp)?;
        out.write_char('1')?;
        for w in words {
            out.write_char(CHARSET[w as usize] as char)?;
        }
        for i in 0..6 {
            out.write_char(CHARSET[((pm >> (5 * (5 - i))) & 0x1f) as usize] as char)?;
        }
        Ok(())
    }
}

/// The public test vectors and the lines both the board and the host print.
pub mod vectors {
    use super::*;
    use core::fmt::{self, Write};

    /// CIP-3 Icarus test phrase (CIP-0003/Icarus.md, "Test vectors").
    pub const CIP3_PHRASE: &str =
        "eight country switch draw meat scout mystery blade tip drift useless good keep usage title";
    /// CIP-3 second vector passphrase.
    pub const CIP3_PASSPHRASE: &[u8] = b"foo";
    /// cardano-addresses golden test vector phrase
    /// (test/golden/addresses_test_walk_nut_penalty_hip_pave_soap_entry_language_right_filter_choice).
    pub const GOLDEN_PHRASE: &str =
        "test walk nut penalty hip pave soap entry language right filter choice";

    /// `1852'/1815'/0'`
    pub const ACCOUNT_0: [u32; 3] = [1852 | HARDENED, 1815 | HARDENED, HARDENED];
    /// Testnet network tag.
    pub const TESTNET: u8 = 0;

    fn hex(out: &mut impl Write, bytes: &[u8]) -> fmt::Result {
        for b in bytes {
            write!(out, "{b:02x}")?;
        }
        Ok(())
    }

    /// Print every key, address and signature line the known-answer
    /// comparison checks. `msg` is the 32-byte transaction id to sign.
    pub fn report(out: &mut impl Write, msg: &[u8]) -> fmt::Result {
        let mut e = [0u8; 32];

        let n = entropy_from_phrase(CIP3_PHRASE, &mut e).map_err(|_| fmt::Error)?;
        let m = master_from_entropy(&e[..n], b"");
        out.write_str("cip3.master=")?;
        hex(out, &m.to_bytes())?;
        out.write_str("\n")?;
        let m = master_from_entropy(&e[..n], CIP3_PASSPHRASE);
        out.write_str("cip3.master.passphrase-foo=")?;
        hex(out, &m.to_bytes())?;
        out.write_str("\n")?;

        let n = entropy_from_phrase(GOLDEN_PHRASE, &mut e).map_err(|_| fmt::Error)?;
        let root = master_from_entropy(&e[..n], b"");
        e.zeroize();
        line(out, "root_xsk", "root_xsk", &root.to_bytes())?;

        let acct0 = root.derive_path(&ACCOUNT_0);
        line(out, "acct_xsk.0", "acct_xsk", &acct0.to_bytes())?;
        let acct1 = root.derive_path(&[1852 | HARDENED, 1815 | HARDENED, 1 | HARDENED]);
        line(out, "acct_xsk.1", "acct_xsk", &acct1.to_bytes())?;
        line(out, "acct_xvk.0", "acct_xvk", &acct0.xpub())?;

        let stake = acct0.derive(2).derive(0);
        line(out, "stake_xvk.0", "stake_xvk", &stake.xpub())?;
        let stake_hash = key_hash(&stake.public_key());

        for ix in [0u32, 1, 1442] {
            let k = acct0.derive(0).derive(ix);
            write!(out, "addr_xsk.0.{ix}=")?;
            bech32::encode("addr_xsk", &k.to_bytes(), out)?;
            write!(out, "\naddr_xvk.0.{ix}=")?;
            bech32::encode("addr_xvk", &k.xpub(), out)?;
            let pay = key_hash(&k.public_key());
            write!(out, "\nenterprise.testnet.0.{ix}=")?;
            bech32::encode("addr_test", &enterprise_address(TESTNET, &pay), out)?;
            write!(out, "\nbase.testnet.0.{ix}.stake.0=")?;
            bech32::encode("addr_test", &base_address(TESTNET, &pay, &stake_hash), out)?;
            out.write_str("\n")?;
        }

        let k = acct0.derive(0).derive(0);
        let sig = k.sign(msg);
        out.write_str("witness.0.0.vkey=")?;
        hex(out, &k.public_key())?;
        out.write_str("\nwitness.0.0.signature=")?;
        hex(out, &sig)?;
        writeln!(
            out,
            "\nwitness.0.0.verifies={}",
            verify(&k.public_key(), msg, &sig)
        )
    }

    fn line(out: &mut impl Write, name: &str, hrp: &str, data: &[u8]) -> fmt::Result {
        write!(out, "{name}=")?;
        bech32::encode(hrp, data, out)?;
        out.write_str("\n")
    }
}

/// Published vectors only: each expected value is copied from the source
/// named next to it, never from this crate's output.
#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    fn bech(hrp: &str, data: &[u8]) -> String {
        let mut s = String::new();
        bech32::encode(hrp, data, &mut s).unwrap();
        s
    }

    fn golden_root() -> XPrv {
        let mut e = [0u8; 32];
        let n = entropy_from_phrase(vectors::GOLDEN_PHRASE, &mut e).unwrap();
        master_from_entropy(&e[..n], b"")
    }

    /// CIP-0003/Icarus.md, "Test vectors".
    #[test]
    fn cip3_master_keys() {
        let mut e = [0u8; 32];
        let n = entropy_from_phrase(vectors::CIP3_PHRASE, &mut e).unwrap();
        assert_eq!(
            hex(&master_from_entropy(&e[..n], b"").to_bytes()),
            "c065afd2832cd8b087c4d9ab7011f481ee1e0721e78ea5dd609f3ab3f156d245d176bd8fd4ec60b4731c3918a2a72a0226c0cd119ec35b47e4d55884667f552a23f7fdcd4a10c6cd2c7393ac61d877873e248f417634aa3d812af327ffe9d620"
        );
        assert_eq!(
            hex(&master_from_entropy(&e[..n], b"foo").to_bytes()),
            "70531039904019351e1afb361cd1b312a4d0565d4ff9f8062d38acf4b15cce41d7b5738d9c893feea55512a3004acb0d222c35d3e3d5cde943a15a9824cbac59443cf67e589614076ba01e354b1a432e0e6db3b59e37fc56b5fb0222970a010e"
        );
    }

    /// cardano-addresses test/golden/addresses_test_walk_nut_..._filter_choice/actual
    /// (root, account 0, address keys 0/0) and CIP-0019 "Test Vectors"
    /// (type-06 testnet address of the same payment key).
    #[test]
    fn golden_derivation_and_address() {
        let root = golden_root();
        assert_eq!(bech("root_xsk", &root.to_bytes()), "root_xsk1vzrzr76vqyqlavclduhawqvtae2pq8lk0424q7t8rzfjyhhp530zxv2fwq5a3pd4vdzqtu6s2zxdjhww8xg4qwcs7y5dqne5k7mz27p6rcaath83rl20nz0v9nwdaga9fkufjuucza8vmny8qpkzwstk5qh7s88m");
        let acct = root.derive_path(&vectors::ACCOUNT_0);
        assert_eq!(bech("acct_xsk", &acct.to_bytes()), "acct_xsk12phl7y4uv58mne08me5szrwly2gn6jasqmkvcrndq762q68p5302z24gdf365klhll2a5f357k7nc4kpaq7j6agr5m22jq4jwlfv6l505h7dg64an4rdfk9f028nge0zcn508jw6m8lkdq36zc0v4h9xqsm27syf");
        let k = acct.derive(0).derive(0);
        assert_eq!(bech("addr_xsk", &k.to_bytes()), "addr_xsk1hqf6v2lvhfn5mr3fe6g8ac6n8a3z6s0p24mg6kre8jadxulp530y07wjp2ml0zcz8gk0xc7zy96qp2xxtr0arjq9038k9dhkw3k3cswawhs4fkjp00kwc4wd6fynyaz5zw8ssggs9974apatyhs4ltg4puw0nn7y");
        assert_eq!(
            bech("addr_vk", &k.public_key()),
            "addr_vk1w0l2sr2zgfm26ztc6nl9xy8ghsk5sh6ldwemlpmp9xylzy4dtf7st80zhd"
        );
        let pay = key_hash(&k.public_key());
        assert_eq!(
            bech("addr_test", &enterprise_address(vectors::TESTNET, &pay)),
            "addr_test1vz2fxv2umyhttkxyxp8x0dlpdt3k6cwng5pxj3jhsydzerspjrlsz"
        );
    }

    /// Witness written by cardano-cli 11.7.0.0 (`transaction witness`) for
    /// the known-answer transaction, key 0/0 (known-answer/expected.sh).
    #[test]
    fn signature_matches_cardano_cli() {
        let k = golden_root()
            .derive_path(&vectors::ACCOUNT_0)
            .derive(0)
            .derive(0);
        let txid = [
            0x4f, 0x40, 0x29, 0x79, 0x1a, 0x9e, 0xe9, 0x3a, 0xa3, 0x38, 0xb5, 0xd8, 0x83, 0x2b,
            0x92, 0x05, 0x22, 0x30, 0x15, 0xdf, 0x34, 0x8c, 0x97, 0xb9, 0xc3, 0x75, 0xaa, 0xf2,
            0xd5, 0x84, 0x5c, 0x9c,
        ];
        assert_eq!(
            hex(&k.sign(&txid)),
            "59325e73d5618b376e025b4d08ae034bda06fada16165a27a623c3c48d38868f1800930a30785a009c192c43c1900770029c9fbc6a840b9b1b6fbb98e81cf10f"
        );
    }
}
